// SPDX-License-Identifier: GPL-3.0-only

#![no_main]
#![no_std]

mod boot;
mod dfu;
mod epsilon_compat;

use core::{fmt::Write, ptr::read_volatile};
use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
use embedded_graphics::{
    mono_font::{MonoTextStyle, ascii::FONT_9X18},
    pixelcolor::{Rgb565, raw::RawU16},
    prelude::{DrawTarget, Drawable, Point, RgbColor, Size},
    primitives::Rectangle,
    text::Text,
};
use embedded_sprites_macro::include_png_as_rgb565;
use n0120_hardware::{
    Backlight, Console, Display, EXTERNAL_FLASH_END, EXTERNAL_FLASH_START, Key, Led, STOCK_CPU_MHZ,
    battery_is_charging, battery_percentage, battery_voltage, initialize_battery,
    initialize_keyboard, initialize_system, pcb_revision, power_off, read_keyboard,
    restart_battery,
};
use stm32h7::stm32h725::{DBGMCU, FLASH};

static LOGO: [u16; 48 * 48] = include_png_as_rgb565!("assets/logo.png");
static TEXT: [u16; 211 * 32] = include_png_as_rgb565!("assets/text.png");

const DIM_AFTER: u64 = 60 * STOCK_CPU_MHZ as u64 * 1_000_000;
const OFF_AFTER: u64 = 5 * DIM_AFTER;
const DIM_LEVEL: u8 = 2;

struct Idle {
    backlight: Backlight,
    cycles: u64,
    last: u32,
    dim: bool,
}

impl Idle {
    fn new(backlight: Backlight) -> Self {
        let mut core = unsafe { cortex_m::Peripherals::steal() };
        core.DCB.enable_trace();
        DWT::unlock();
        core.DWT.enable_cycle_counter();
        Self {
            backlight,
            cycles: 0,
            last: DWT::cycle_count(),
            dim: false,
        }
    }

    fn read_keys(&mut self) -> u64 {
        let keys = read_keyboard();
        let now = DWT::cycle_count();
        self.cycles += u64::from(now.wrapping_sub(self.last));
        self.last = now;
        if keys != 0 {
            self.cycles = 0;
            if self.dim {
                self.backlight.set_level(Backlight::MAX_LEVEL);
                self.dim = false;
                while read_keyboard() != 0 {}
                self.last = DWT::cycle_count();
                return 0;
            }
        } else if self.cycles >= OFF_AFTER {
            power_off();
        } else if self.cycles >= DIM_AFTER && !self.dim {
            self.backlight.set_level(DIM_LEVEL);
            self.dim = true;
        }
        keys
    }
}

// DO NOT REMOVE!!!!!!!! it WILL brick your calculator (from experience)
#[unsafe(no_mangle)]
#[unsafe(naked)]
#[unsafe(link_section = ".Reset")]
unsafe extern "C" fn __pre_init() {
    core::arch::naked_asm!(
        "ldr r0, =0x5802480C", // PWR_CR3: leave Run* without changing voltage scaling
        "ldr r1, [r0]",
        "bic r1, r1, #0x3F",
        "orr r1, r1, #4",
        "str r1, [r0]",
        "sub r0, r0, #8", // PWR_CSR1: wait for ACTVOSRDY
        "1:",
        "ldr r1, [r0]",
        "tst r1, #0x2000",
        "beq 1b",
        "bx lr",
    );
}

#[entry]
fn main() -> ! {
    unsafe extern "C" {
        static __vector_table: u32;
        static mut __ram_vectors: u32;
    }
    unsafe {
        let vectors = &raw mut __ram_vectors;
        core::ptr::copy_nonoverlapping(
            &raw const __vector_table,
            vectors,
            n0120_hardware::VECTOR_TABLE_SIZE as usize / 4,
        );
        core::ptr::write_volatile(0xE000_ED08 as *mut u32, vectors as u32); // VTOR
        core::arch::asm!("dsb sy", "isb sy", options(nostack));
    }

    let rcc = unsafe { &*stm32h7::stm32h725::RCC::ptr() };
    rcc.ahb4enr()
        .modify(|_, w| w.gpioaen().enabled().gpiocen().enabled());
    let _ = rcc.ahb4enr().read().bits();

    initialize_keyboard();
    if Key::Six.is_pressed(read_keyboard()) {
        const ROM: u32 = 0x1FF0_9800;
        let stack = unsafe { read_volatile(ROM as *const u32) };
        let reset = unsafe { read_volatile((ROM + 4) as *const u32) };
        unsafe { boot::jump(stack, reset, Some(ROM)) };
    }

    initialize_system(STOCK_CPU_MHZ);
    let mut backlight = Backlight::new(0);
    let mut display = Display::new();
    let mut led = Led::new();
    backlight.set_level(Backlight::MAX_LEVEL);
    led.set_color(Rgb565::BLACK);

    let _ = boot::claim_boot_address();

    if let Some(slot) = (0..boot::SLOT_STARTS.len()).find(|&slot| boot::epsilon_exam_mode(slot)) {
        let _ = boot::boot_slot(boot::SLOT_STARTS[slot]);
    }

    if boot::librecalc_exam_mode() {
        let _ = boot::boot_slot(boot::SLOT_STARTS[0]);
    }

    let mut style = MonoTextStyle::new(&FONT_9X18, Rgb565::WHITE);
    style.background_color = Some(Rgb565::BLACK);
    let slots = [boot::get_slot(0), boot::get_slot(1)];
    let items = ["Boot slot A", "Boot slot B", "DFU", "Power off", "Info"];
    let mut selected = 0usize;
    let mut idle = Idle::new(backlight);
    let mut previous_keys = read_keyboard();
    loop {
        display.clear(Rgb565::BLACK).unwrap();
        display
            .fill_contiguous(
                &Rectangle::new(Point::new(25, 24), Size::new(48, 48)),
                LOGO.iter().map(|&p| Rgb565::from(RawU16::new(p))),
            )
            .unwrap();
        display
            .fill_contiguous(
                &Rectangle::new(Point::new(83, 32), Size::new(211, 32)),
                TEXT.iter().map(|&p| Rgb565::from(RawU16::new(p))),
            )
            .unwrap();
        for (row, label) in items.into_iter().enumerate() {
            let mut position = Text::new(label, Point::new(34, 114 + row as i32 * 24), style)
                .draw(&mut display)
                .unwrap();
            if let Some(slot) = slots.get(row) {
                let parts: &[&str] = match slot {
                    Some((boot::APPS, _)) => &[" (", boot::APPS, ")"],
                    Some((name, version)) => &[
                        " (",
                        name,
                        " ",
                        core::str::from_utf8(version)
                            .unwrap()
                            .trim_end_matches('\0'),
                        ")",
                    ],
                    None => &[" (Unknown)"],
                };
                for part in parts {
                    position = Text::new(part, position, style).draw(&mut display).unwrap();
                }
            }
        }
        Text::new(">", Point::new(16, 114 + selected as i32 * 24), style)
            .draw(&mut display)
            .unwrap();

        loop {
            let keys = idle.read_keys();
            let old_selected = selected;
            if Key::Up.is_pressed(keys) && !Key::Up.is_pressed(previous_keys) {
                selected = selected.saturating_sub(1);
            } else if Key::Down.is_pressed(keys) && !Key::Down.is_pressed(previous_keys) {
                selected = (selected + 1).min(items.len() - 1);
            }
            let confirmed = Key::OK.is_pressed(keys) && !Key::OK.is_pressed(previous_keys);
            previous_keys = keys;

            if selected != old_selected {
                for (row, marker) in [(old_selected, " "), (selected, ">")] {
                    Text::new(marker, Point::new(16, 114 + row as i32 * 24), style)
                        .draw(&mut display)
                        .unwrap();
                }
            }
            if confirmed && selected == old_selected && selected == 2 {
                dfu::run(&mut display);
            }
            if confirmed && selected == old_selected && selected == 3 {
                power_off();
            }
            // Boot slot A, boot slot B or info: DFU and power off never return.
            if confirmed && selected == old_selected {
                display.clear(Rgb565::BLACK).unwrap();
                let mut log = Console::new(
                    &mut display,
                    Rectangle::new(Point::zero(), Size::new(320, 240)),
                    Rgb565::WHITE,
                    Rgb565::BLACK,
                );
                if selected == 4 {
                    let id = unsafe { &*DBGMCU::ptr() }.idc().read();
                    let (dev, rev) = (id.dev_id().bits(), id.rev_id().bits());
                    let [a, b, c] =
                        unsafe { read_volatile(n0120_hardware::HWID as *const [u32; 3]) };
                    let flash_kb = unsafe { read_volatile(0x1FF1_E880 as *const u16) };
                    let external_mb = (EXTERNAL_FLASH_END - EXTERNAL_FLASH_START) >> 20;
                    let version = env!("CARGO_PKG_VERSION");
                    writeln!(log, "LibreCalc bootloader {version}").unwrap();
                    writeln!(log, "Chip       STM32 {dev:#05x} rev {rev:#06x}").unwrap();
                    writeln!(log, "CPU        {STOCK_CPU_MHZ} MHz").unwrap();
                    writeln!(log, "Flash      {flash_kb} KB + {external_mb} MB external").unwrap();
                    match pcb_revision() {
                        Some(pcb) => writeln!(log, "PCB        {}.{:02}", pcb / 100, pcb % 100),
                        None => writeln!(log, "PCB        blank"),
                    }
                    .unwrap();
                    writeln!(log, "Unique ID  {a:08X}{b:08X}{c:08X}").unwrap();
                    restart_battery(false);
                    let battery = initialize_battery()
                        .and_then(|()| Ok((battery_voltage()?, battery_percentage()?)));
                    match battery {
                        Ok((volts, percent)) => writeln!(
                            log,
                            "Battery    {} mV, {percent}%{}",
                            (volts * 1000.0) as u32,
                            ["", ", charging"][battery_is_charging() as usize]
                        ),
                        Err(error) => writeln!(log, "Battery    {error}"),
                    }
                    .unwrap();

                    let flash = unsafe { &*FLASH::ptr() };
                    let (options, options2) = (flash.optsr_cur().read(), flash.optsr2_cur().read());
                    let rdp = match options.rdp().bits() {
                        0xAA => 0,
                        0xCC => 2,
                        _ => 1,
                    };
                    let locked = !flash.wpsn_cur().read().wrpsn().bits();
                    let boot = flash.boot_cur().read();
                    let boot = [boot.boot_cm_add0().bits(), boot.boot_cm_add1().bits()]
                        .map(|address| u32::from(address) << 16);
                    let bor = options.bor_lev().bits();
                    let watchdog = ["hardware", "software"][options.iwdg1_sw().bit() as usize];
                    let itcm = [64, 128, 192, 256][options2.tcm_axi_shared().bits() as usize];
                    let boost = ["off", "on"][options2.cpufreq_boost().bit() as usize];
                    writeln!(log, "\nRead protection  level {rdp}").unwrap();
                    writeln!(log, "Locked sectors   {locked:08b}").unwrap();
                    writeln!(log, "Boot address     {:#010x}", boot[0]).unwrap();
                    writeln!(log, "With BOOT0       {:#010x}", boot[1]).unwrap();
                    writeln!(log, "Brown-out level  {bor}").unwrap();
                    writeln!(log, "Watchdog         {watchdog}").unwrap();
                    writeln!(log, "ITCM             {itcm} KB").unwrap();
                    writeln!(log, "CPU boost        {boost}").unwrap();
                } else {
                    writeln!(log, "Boot slot {}", if selected == 0 { "A" } else { "B" }).unwrap();
                    if let Some((boot::APPS, _)) = slots[selected] {
                        writeln!(log, "ERROR: this slot holds apps, not a firmware").unwrap();
                    } else {
                        writeln!(log, "Preparing external flash...").unwrap();
                        writeln!(log, "Checking entry at +0x20...").unwrap();
                        let error = boot::boot_slot(boot::SLOT_STARTS[selected]).unwrap_err();
                        writeln!(log, "ERROR: {error}").unwrap();
                    }
                }
                writeln!(log, "Press BACK to go back").unwrap();
                let mut back_was_pressed = Key::Back.is_pressed(keys);
                loop {
                    let current = idle.read_keys();
                    let back_pressed = Key::Back.is_pressed(current);
                    if back_pressed && !back_was_pressed {
                        previous_keys = current;
                        break;
                    }
                    back_was_pressed = back_pressed;
                }
                break;
            }
        }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    n0120_hardware::panic(info)
}
