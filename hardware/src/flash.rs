// SPDX-License-Identifier: GPL-3.0-only

#![allow(clippy::result_unit_err)]

use core::ptr::{read_volatile, write_volatile};
use stm32h7::stm32h725::FLASH;

use crate::mcu::{GPIOC, delay_us, set_field};
use crate::{INTERNAL_FLASH_END, INTERNAL_FLASH_START, METADATA_START, TRAMPOLINE_START};

#[repr(C)]
pub struct Trampoline {
    pub suspend: extern "C" fn(),
    pub erase_sector: extern "C" fn(u32),
    pub write_memory: extern "C" fn(*mut u8, *const u8, usize),
    pub memcmp: extern "C" fn(*const u8, *const u8, usize) -> i32,
    pub memcpy: extern "C" fn(*mut u8, *const u8, usize) -> *mut u8,
    pub memmove: extern "C" fn(*mut u8, *const u8, usize) -> *mut u8,
    pub memset: extern "C" fn(*mut u8, i32, usize) -> *mut u8,
    pub strchr: extern "C" fn(*const u8, i32) -> *const u8,
    pub strcmp: extern "C" fn(*const u8, *const u8) -> i32,
    pub strlcat: extern "C" fn(*mut u8, *const u8, usize) -> usize,
    pub strlcpy: extern "C" fn(*mut u8, *const u8, usize) -> usize,
    pub strlen: extern "C" fn(*const u8) -> usize,
    pub strncmp: extern "C" fn(*const u8, *const u8, usize) -> i32,
}

// Epsilon finds it right after the board metadata.
pub const TRAMPOLINE: *const Trampoline = TRAMPOLINE_START as *const Trampoline;

const SECTOR_SIZE: u32 = 128 * 1024;
const ERRORS: u32 = 0x07EE_0000;

pub fn erase_internal_flash(address: u32) -> Result<(), ()> {
    if !(INTERNAL_FLASH_START..INTERNAL_FLASH_END).contains(&address) {
        return Err(());
    }
    // DfuSe sends an address inside the sector, not necessarily its start.
    let address = address & !(SECTOR_SIZE - 1);
    let metadata = unsafe { read_volatile(METADATA_START as *const [u8; 512]) };
    erase_sector(address)?;
    if address == INTERNAL_FLASH_END - SECTOR_SIZE {
        program_words(METADATA_START, &metadata)?;
    }
    Ok(())
}

fn erase_sector(address: u32) -> Result<(), ()> {
    unlock()?;
    let flash = unsafe { &*FLASH::ptr() };
    flash.cr().modify(|_, w| unsafe {
        w.ser()
            .set_bit()
            .snb()
            .bits(((address - INTERNAL_FLASH_START) / SECTOR_SIZE) as u8)
            .start()
            .set_bit()
    });
    let result = wait_ready();
    flash
        .cr()
        .modify(|_, w| w.ser().clear_bit().lock().set_bit());
    result
}

pub fn program_internal_flash(address: u32, data: &[u8]) -> Result<(), ()> {
    let end = address.checked_add(data.len() as u32).ok_or(())?;
    if data.is_empty()
        || address < INTERNAL_FLASH_START
        || end > INTERNAL_FLASH_END
        || !address.is_multiple_of(32)
        || address < TRAMPOLINE_START && end > METADATA_START
    {
        return Err(());
    }
    program_words(address, data)
}

/// `None` when an interrupted erase or write left data behind that the flash can't correct, which
/// otherwise stops the core with a bus fault.
fn read_metadata() -> Option<[u32; 8]> {
    const BUS_FAULTS: u32 = 0xFF00;
    const DOUBLE_ERROR: u32 = 1 << 26;
    let scb = unsafe { &*cortex_m::peripheral::SCB::PTR };
    let flash = unsafe { &*FLASH::ptr() };
    // With FAULTMASK set, BFHFNMIGN makes loads ignore bus faults.
    #[cfg(target_arch = "arm")]
    let (control, faultmask) = unsafe {
        const BFHFNMIGN: u32 = 1 << 8;
        let faultmask: u32;
        core::arch::asm!("mrs {}, FAULTMASK", "cpsid f", out(reg) faultmask);
        let control = scb.ccr.read();
        scb.ccr.write(control | BFHFNMIGN);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        (control, faultmask)
    };
    let words = unsafe { read_volatile(METADATA_START as *const [u32; 8]) };
    cortex_m::asm::dsb();
    let failed = scb.cfsr.read() & BUS_FAULTS != 0 || flash.sr().read().bits() & DOUBLE_ERROR != 0;
    unsafe {
        if failed {
            scb.cfsr.write(BUS_FAULTS);
            flash.ccr().write(|w| w.bits(DOUBLE_ERROR));
        }
        #[cfg(target_arch = "arm")]
        {
            scb.ccr.write(control);
            cortex_m::asm::dsb();
            core::arch::asm!("msr FAULTMASK, {}", "isb", in(reg) faultmask);
        }
    }
    (!failed).then_some(words)
}

/// Stored inverted, so a blank page reads as `None`.
pub fn pcb_revision() -> Option<u32> {
    let [word, ..] = read_metadata()?;
    (word != 0 && word != u32::MAX).then_some(!word)
}

pub(crate) fn detect_pcb_revision() -> Option<u32> {
    if let Some(revision) = pcb_revision() {
        return Some(revision);
    }
    let rcc = unsafe { &*stm32h7::stm32h725::RCC::ptr() };
    let syscfg = unsafe { &*stm32h7::stm32h725::SYSCFG::ptr() };
    rcc.apb4enr().modify(|_, w| w.syscfgen().enabled());
    let _ = rcc.apb4enr().read().bits();
    // Reconnect PC3_C while probing, then restore the ADC routing.
    let switch_open = syscfg.pmcr().read().pc3so().bit();
    syscfg.pmcr().modify(|_, w| w.pc3so().clear_bit());
    let straps = (sample_with_pull_down(3), sample_with_pull_down(11));
    syscfg.pmcr().modify(|_, w| w.pc3so().bit(switch_open));
    match straps {
        (true, false) => Some(415),
        (false, true) => Some(425),
        _ => None,
    }
}

pub fn restore_pcb_revision(scratch: &mut [u8]) -> Result<(), &'static str> {
    if pcb_revision().is_some() {
        return Ok(());
    }
    let metadata = read_metadata().ok_or("damaged PCB revision, flash the bootloader again")?;
    let revision = detect_pcb_revision().ok_or("blank PCB revision, unrecognized straps")?;
    let word = (!revision).to_le_bytes();
    if metadata == [u32::MAX; 8] {
        return program_words(METADATA_START, &word).map_err(|_| "could not write PCB revision");
    }

    let sector = INTERNAL_FLASH_END - SECTOR_SIZE;
    let scratch = scratch
        .get_mut(..SECTOR_SIZE as usize)
        .ok_or("PCB recovery needs 128 KiB scratch")?;
    cortex_m::interrupt::free(|_| {
        // A sector erase also removes the call table and any other contents, so preserve it all.
        unsafe {
            core::ptr::copy_nonoverlapping(
                sector as *const u8,
                scratch.as_mut_ptr(),
                scratch.len(),
            );
        }
        let offset = (METADATA_START - sector) as usize;
        scratch[offset..offset + word.len()].copy_from_slice(&word);
        erase_sector(sector).map_err(|_| "could not erase PCB revision sector")?;
        program_words(sector, scratch).map_err(|_| "could not restore PCB revision sector")
    })
}

fn sample_with_pull_down(pin: u32) -> bool {
    let read = |offset| unsafe { read_volatile((GPIOC + offset) as *const u32) };
    let mode = read(0x00) >> (pin * 2) & 3;
    let pull = read(0x0C) >> (pin * 2) & 3;
    set_field(GPIOC, 0x00, pin * 2, 2, 0);
    set_field(GPIOC, 0x0C, pin * 2, 2, 2);
    delay_us(1000);
    let high = read(0x10) & (1 << pin) != 0;
    set_field(GPIOC, 0x00, pin * 2, 2, mode);
    set_field(GPIOC, 0x0C, pin * 2, 2, pull);
    high
}

fn program_words(address: u32, data: &[u8]) -> Result<(), ()> {
    let flash = unsafe { &*FLASH::ptr() };
    for offset in (0..data.len()).step_by(32) {
        if unsafe { read_volatile((address + offset as u32) as *const [u8; 32]) } != [0xFF; 32] {
            return Err(());
        }
    }
    unlock()?;
    let result = cortex_m::interrupt::free(|_| {
        for (index, chunk) in data.chunks(32).enumerate() {
            let address = address + (index * 32) as u32;
            let mut word = [0xFFu8; 32];
            word[..chunk.len()].copy_from_slice(chunk);
            if word == [0xFF; 32] {
                continue;
            }
            flash.cr().modify(|_, w| w.pg().set_bit());
            cortex_m::asm::dsb();
            for (offset, bytes) in word.as_chunks::<4>().0.iter().enumerate() {
                unsafe {
                    write_volatile(
                        (address + (offset * 4) as u32) as *mut u32,
                        u32::from_le_bytes(*bytes),
                    );
                }
            }
            cortex_m::asm::dsb();
            wait_ready()?;
            flash.cr().modify(|_, w| w.pg().clear_bit());
            if unsafe { read_volatile(address as *const [u8; 32]) } != word {
                return Err(());
            }
        }
        Ok(())
    });
    flash
        .cr()
        .modify(|_, w| w.pg().clear_bit().lock().set_bit());
    result
}

fn unlock() -> Result<(), ()> {
    wait_ready()?;
    let flash = unsafe { &*FLASH::ptr() };
    if flash.wpsn_cur().read().wrpsn().bits() != 0xFF {
        if flash.optcr().read().optlock().bit_is_set() {
            flash.optkeyr().write(|w| unsafe { w.bits(0x0819_2A3B) });
            flash.optkeyr().write(|w| unsafe { w.bits(0x4C5D_6E7F) });
        }
        flash
            .wpsn_prg()
            .modify(|_, w| unsafe { w.wrpsn().bits(0xFF) });
        flash.optcr().modify(|_, w| w.optstart().set_bit());
        while flash.optsr_cur().read().opt_busy().bit_is_set() {}
        flash.optcr().modify(|_, w| w.optlock().set_bit());
        if flash.wpsn_cur().read().wrpsn().bits() != 0xFF {
            return Err(());
        }
    }
    if flash.cr().read().lock().bit_is_set() {
        flash.keyr().write(|w| unsafe { w.bits(0x4567_0123) });
        flash.keyr().write(|w| unsafe { w.bits(0xCDEF_89AB) });
    }
    let unlocked = flash.cr().read().lock().bit_is_clear();
    unlocked.then_some(()).ok_or(())
}

fn wait_ready() -> Result<(), ()> {
    let flash = unsafe { &*FLASH::ptr() };
    for _ in 0..100_000 {
        let status = flash.sr().read().bits();
        if status & 7 == 0 {
            flash
                .ccr()
                .write(|w| unsafe { w.bits(status & (ERRORS | 1 << 16)) });
            return (status & ERRORS == 0).then_some(()).ok_or(());
        }
        delay_us(100);
    }
    Err(())
}

const LIBRECALC_MAGIC: u32 = u32::from_le_bytes(*b"LCAL");
pub const EPSILON_MAGIC: u32 = 0xDEC0_0DF0;

/// The name and version of the firmware whose header is at `base`, which must be readable.
pub fn firmware_at(base: u32) -> Option<(&'static str, [u8; 8])> {
    let header = unsafe { read_volatile(base as *const [u8; 32]) };
    let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let (schema, image_length, magic) = (word(0), word(4), word(8));
    if magic != word(28) || !(0x28..=crate::SLOT_CAPACITY).contains(&image_length) {
        return None;
    }
    let name = match (schema, magic) {
        (1, LIBRECALC_MAGIC) => "LibreCalc",
        (0 | 2, EPSILON_MAGIC) => "Epsilon", // 0 up to 24.3.0
        _ => return None,
    };
    let mut version: [u8; 8] = header[12..20].try_into().unwrap();
    let length = version.iter().position(|byte| *byte == 0).unwrap_or(8);
    if length == 0 || !version[..length].iter().all(u8::is_ascii_graphic) {
        return None;
    }
    version[length..].fill(0);
    Some((name, version))
}
