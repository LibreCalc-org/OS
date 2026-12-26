// SPDX-License-Identifier: GPL-3.0-only

use core::ptr::read_volatile;
#[cfg(target_arch = "arm")]
use core::{arch::asm, ptr::write_volatile};
use n0120_hardware::{
    AXI_SRAM, DTCM, EPSILON_MAGIC, EXAM_KEY, EXTERNAL_FLASH_START, FIRMWARE_HEADER_SIZE,
    FIRMWARE_SLOT_SIZE, NWA_MAGIC, SLOT_CAPACITY, STORAGE_SIZE, STORAGE_START, firmware_at,
    initialize_spi,
};
#[cfg(target_arch = "arm")]
use n0120_hardware::{
    EPSILON_CPU_MHZ, FAST_CPU_MHZ, initialize_battery, initialize_system, initialize_usb_hardware,
    restore_pcb_revision,
};

pub const SLOT_STARTS: [u32; 2] = [
    EXTERNAL_FLASH_START,
    EXTERNAL_FLASH_START + FIRMWARE_SLOT_SIZE,
];

/// A slot that holds external apps instead of a firmware (kernel/src/external_apps.rs).
pub const APPS: &str = "LC Apps";

pub fn get_slot(slot: usize) -> Option<(&'static str, [u8; 8])> {
    let base = *SLOT_STARTS.get(slot)?;
    initialize_spi().ok()?;
    if unsafe { read_volatile(base as *const u32) } == NWA_MAGIC {
        return Some((APPS, [0; 8]));
    }
    firmware_at(base)
}

pub fn epsilon_exam_mode(slot: usize) -> bool {
    let Some(("Epsilon", _)) = get_slot(slot) else {
        return false;
    };
    let start = SLOT_STARTS[slot];
    let value = (start + SLOT_CAPACITY + 0x400..start + FIRMWARE_SLOT_SIZE)
        .step_by(2)
        .rev()
        .map(|address| unsafe { read_volatile(address as *const u16) })
        .find(|value| *value != u16::MAX)
        .unwrap_or(0);
    value & 0x8000 == 0 && (value & 1 == 1 || (1..=11).contains(&(value >> 1)))
}

pub fn librecalc_exam_mode() -> bool {
    let Some(("LibreCalc", _)) = get_slot(0) else {
        return false;
    };
    const HALF: usize = STORAGE_SIZE as usize / 2;
    let halves = [0, HALF].map(|offset| unsafe {
        core::slice::from_raw_parts((STORAGE_START as usize + offset) as *const u8, HALF)
    });
    let newest = halves
        .into_iter()
        .filter(|half| half.starts_with(b"LCST"))
        .max_by_key(|half| u32::from_le_bytes([half[4], half[5], half[6], half[7]]));
    let mut records = newest.and_then(|half| half.get(8..)).unwrap_or(&[]);
    let mut active = false;
    while let Some((header, rest)) = records.split_first_chunk::<8>() {
        let key = usize::from(header[0]);
        let value = usize::from(u16::from_le_bytes([header[2], header[3]]));
        if *header == [0xFF; 8] || key + value > rest.len() {
            break;
        }
        if &rest[..key] == EXAM_KEY {
            active = header[1] == 0;
        }
        records = &rest[key + value..];
    }
    active
}

#[cfg(target_arch = "arm")]
pub fn boot_slot(base: u32) -> Result<(), &'static str> {
    initialize_spi()?;
    let stack = unsafe { read_volatile((base + 0x20) as *const u32) };
    let reset = unsafe { read_volatile((base + 0x24) as *const u32) };
    let epsilon = unsafe { read_volatile((base + 8) as *const u32) } == EPSILON_MAGIC;
    let stack_valid = stack & 7 == 0
        && [DTCM, AXI_SRAM]
            .iter()
            .any(|ram| (ram.start..=ram.end).contains(&stack));
    if !stack_valid {
        return Err("invalid initial stack pointer");
    }
    if reset & 1 == 0
        || !(base + FIRMWARE_HEADER_SIZE..base + SLOT_CAPACITY).contains(&(reset & !1))
    {
        return Err("invalid reset address for this slot");
    }
    if epsilon {
        initialize_system(EPSILON_CPU_MHZ);
        // The bootloader runs in DTCM; AXI SRAM is free until the firmware starts.
        let scratch = unsafe {
            core::slice::from_raw_parts_mut(
                AXI_SRAM.start as *mut u8,
                (AXI_SRAM.end - AXI_SRAM.start) as usize,
            )
        };
        restore_pcb_revision(scratch)?;
        initialize_battery()?;
        initialize_usb_hardware();
        let otg = unsafe { &*stm32h7::stm32h725::OTG1_HS_GLOBAL::ptr() };
        let device = unsafe { &*stm32h7::stm32h725::OTG1_HS_DEVICE::ptr() };
        let power = unsafe { &*stm32h7::stm32h725::OTG1_HS_PWRCLK::ptr() };
        power.pcgcr().write(|w| w.stppclk().clear_bit());
        if !(0..5_000_000).any(|_| otg.grstctl().read().ahbidl().bit_is_set()) {
            return Err("USB bus idle timeout");
        }
        otg.gusbcfg()
            .write(|w| w.physel().set_bit().fdmod().set_bit());
        cortex_m::asm::delay(1000);
        if !(0..5_000_000).any(|_| otg.grstctl().read().ahbidl().bit_is_set()) {
            return Err("USB PHY bus idle timeout");
        }
        otg.grstctl().write(|w| w.csrst().set_bit());
        if !(0..5_000_000).any(|_| otg.grstctl().read().csrst().bit_is_clear()) {
            return Err("USB controller reset timeout");
        }
        otg.gccfg()
            .write(|w| w.pwrdwn().set_bit().vbden().set_bit());
        otg.gusbcfg().modify(|_, w| unsafe { w.trdt().bits(6) });
        device.dcfg().write(|w| unsafe { w.dspd().bits(3) });
        otg.grxfsiz().write(|w| unsafe { w.rxfd().bits(128) });
        otg.gahbcfg().write(|w| w.gintmsk().set_bit());
        otg.gintmsk().write(|w| {
            w.enumdnem()
                .set_bit()
                .rxflvlm()
                .set_bit()
                .iepint()
                .set_bit()
        });
        device.daintmsk().write(|w| unsafe { w.iepm().bits(1) });
        device.diepmsk().write(|w| w.xfrcm().set_bit());
    } else {
        initialize_system(FAST_CPU_MHZ);
    }

    unsafe { jump(stack, reset, None) }
}

#[cfg(target_arch = "arm")]
pub unsafe fn jump(stack: u32, reset: u32, vectors: Option<u32>) -> ! {
    unsafe {
        asm!("cpsid i", options(nomem, nostack, preserves_flags));
        write_volatile(0xE000_E010 as *mut u32, 0); // SysTick CTRL
        write_volatile(0xE000_E014 as *mut u32, 0); // SysTick LOAD
        write_volatile(0xE000_E018 as *mut u32, 0); // SysTick VAL
        write_volatile(0xE000_ED04 as *mut u32, (1 << 25) | (1 << 27));
        for bank in 0..8 {
            write_volatile((0xE000_E180usize + bank * 4) as *mut u32, u32::MAX);
            write_volatile((0xE000_E280usize + bank * 4) as *mut u32, u32::MAX);
        }
        write_volatile(0xE000_ED94 as *mut u32, 0); // MPU CTRL
        if let Some(vectors) = vectors {
            write_volatile(0xE000_ED08 as *mut u32, vectors); // VTOR
        }
        asm!("dsb sy", "isb sy", options(nomem, nostack));
        asm!(
            "msr BASEPRI, r2",
            "msr FAULTMASK, r2",
            "msr CONTROL, r2",
            "isb sy",
            "msr MSP, {stack}",
            "cpsie i",
            "bx {reset}",
            stack = in(reg) stack,
            reset = in(reg) reset,
            in("r2") 0u32,
            options(noreturn),
        );
    }
}

#[cfg(target_arch = "arm")]
pub fn claim_boot_address() -> Result<(), ()> {
    use stm32h7::stm32h725::FLASH;

    const LIBRECALC: u16 = 0x0800;
    const ROM_DFU: u16 = 0x1FF0;
    const BOOT_PRG_VALUE: u32 = (ROM_DFU as u32) << 16 | LIBRECALC as u32;
    const BOOT_PRG: *mut u32 = 0x5200_2044 as *mut u32;

    let flash = unsafe { &*FLASH::ptr() };

    let boot = flash.boot_cur().read();
    if boot.boot_cm_add0().bits() == LIBRECALC && boot.boot_cm_add1().bits() == ROM_DFU {
        return Ok(());
    }

    if flash.sr().read().bits() & ((1 << 0) | (1 << 2) | (1 << 3)) != 0
        || flash.optsr_cur().read().opt_busy().bit_is_set()
    {
        return Err(());
    }

    cortex_m::interrupt::free(|_| {
        flash.ccr().write(|w| unsafe { w.bits(0x0FFE_0000) });
        flash.optccr().write(|w| w.clr_optchangeerr().set_bit());
        cortex_m::asm::dsb();

        if flash.cr().read().lock().bit_is_set() {
            flash.keyr().write(|w| unsafe { w.bits(0x4567_0123) });
            flash.keyr().write(|w| unsafe { w.bits(0xCDEF_89AB) });
        }
        if flash.optcr().read().optlock().bit_is_set() {
            flash.optkeyr().write(|w| unsafe { w.bits(0x0819_2A3B) });
            flash.optkeyr().write(|w| unsafe { w.bits(0x4C5D_6E7F) });
        }
        if flash.cr().read().lock().bit_is_set() || flash.optcr().read().optlock().bit_is_set() {
            flash.optcr().modify(|_, w| w.optlock().set_bit());
            flash.cr().modify(|_, w| w.lock().set_bit());
            return Err(());
        }

        unsafe { write_volatile(BOOT_PRG, BOOT_PRG_VALUE) };
        cortex_m::asm::dsb();
        flash.optcr().modify(|_, w| w.optstart().set_bit());

        let mut done = false;
        for _ in 0..5_000_000 {
            if flash.optsr_cur().read().opt_busy().bit_is_clear()
                && flash.optcr().read().optstart().bit_is_clear()
            {
                done = true;
                break;
            }
        }

        flash.optcr().modify(|_, w| w.optlock().set_bit());
        flash.cr().modify(|_, w| w.lock().set_bit());

        let boot = flash.boot_cur().read();
        if done
            && flash.optsr_cur().read().optchangeerr().bit_is_clear()
            && boot.boot_cm_add0().bits() == LIBRECALC
            && boot.boot_cm_add1().bits() == ROM_DFU
        {
            Ok(())
        } else {
            Err(())
        }
    })
}
