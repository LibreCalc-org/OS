// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![allow(non_upper_case_globals)]

mod display;
mod epsilon;
mod keyboard;

use core::{
    cell::Cell,
    ffi::{c_char, c_int, c_void},
};
use librecalc_abi::setting;
use n0120_hardware::Backlight;

/// A global of the app, which runs on a single thread.
pub(crate) struct Global<T>(Cell<T>);

unsafe impl<T> Sync for Global<T> {}

impl<T: Copy> Global<T> {
    pub const fn new(value: T) -> Self {
        Self(Cell::new(value))
    }

    pub fn get(&self) -> T {
        self.0.get()
    }

    pub fn set(&self, value: T) {
        self.0.set(value)
    }
}

unsafe extern "C" {
    static _data_section_start_flash: u8;
    static mut _data_section_start_ram: u8;
    static _data_section_end_ram: u8;
    static mut _bss_section_start_ram: u8;
    static _bss_section_end_ram: u8;
    static _heap_start: u8;
    static _heap_end: u8;
    static _eadk_external_data_start: u8;
    static _eadk_external_data_size: u8;
    fn main(argc: c_int, argv: *const *const c_char) -> c_int;
}

#[unsafe(no_mangle)]
extern "C" fn _start() -> ! {
    unsafe {
        let data =
            &raw const _data_section_end_ram as usize - &raw const _data_section_start_ram as usize;
        core::ptr::copy_nonoverlapping(
            &raw const _data_section_start_flash,
            &raw mut _data_section_start_ram,
            data,
        );
        let bss =
            &raw const _bss_section_end_ram as usize - &raw const _bss_section_start_ram as usize;
        core::ptr::write_bytes(&raw mut _bss_section_start_ram, 0, bss);
    }
    keyboard::init();
    unsafe { main(0, core::ptr::null()) };
    exit(0)
}

pub(crate) fn exit(code: u32) -> ! {
    let _ = librecalc_abi::exit(code);
    librecalc_abi::app::crash()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    librecalc_abi::app::crash()
}

/// Only linked when the app uses external data: then lcnwa.py must be given some.
#[repr(transparent)]
pub struct Address(*const u8);

unsafe impl Sync for Address {}

#[unsafe(no_mangle)]
static eadk_external_data: Address = Address(&raw const _eadk_external_data_start);
#[unsafe(no_mangle)]
static eadk_external_data_size: Address = Address(&raw const _eadk_external_data_size);

static HEAP_END: Global<usize> = Global::new(0);

#[unsafe(no_mangle)]
extern "C" fn _sbrk(increment: isize) -> *mut c_void {
    let (start, end) = (
        &raw const _heap_start as usize,
        &raw const _heap_end as usize,
    );
    let previous = match HEAP_END.get() {
        0 => start,
        current => current,
    };
    let next = previous.wrapping_add_signed(increment);
    if !(start..=end).contains(&next) {
        return usize::MAX as *mut c_void;
    }
    HEAP_END.set(next);
    previous as *mut c_void
}

/// Whatever is printed shows at the top left.
#[unsafe(no_mangle)]
extern "C" fn _write(_file: c_int, data: *const u8, length: c_int) -> c_int {
    if !data.is_null() && length > 0 {
        let text = unsafe { core::slice::from_raw_parts(data, length as usize) };
        display::draw_text(text, 0, 0, false, 0x0000, 0xFFFF);
    }
    length
}

#[unsafe(no_mangle)]
extern "C" fn _read(_file: c_int, _data: *mut u8, _length: c_int) -> c_int {
    0
}

#[unsafe(no_mangle)]
extern "C" fn _open(_name: *const c_char, _flags: c_int, _mode: c_int) -> c_int {
    -1
}

#[unsafe(no_mangle)]
extern "C" fn _close(_file: c_int) -> c_int {
    -1
}

#[unsafe(no_mangle)]
extern "C" fn _lseek(_file: c_int, _offset: c_int, _whence: c_int) -> c_int {
    0
}

#[unsafe(no_mangle)]
extern "C" fn _fstat(_file: c_int, _stat: *mut c_void) -> c_int {
    0
}

#[unsafe(no_mangle)]
extern "C" fn _isatty(_file: c_int) -> c_int {
    1
}

#[unsafe(no_mangle)]
extern "C" fn _exit(code: c_int) -> ! {
    exit(code as u32)
}

#[unsafe(no_mangle)]
extern "C" fn _kill(_pid: c_int, _signal: c_int) -> c_int {
    -1
}

#[unsafe(no_mangle)]
extern "C" fn _getpid() -> c_int {
    1
}

// Backlight, battery, timing and the rest.

/// Changing the brightness would mean saving the setting, so apps only read it.
#[unsafe(no_mangle)]
extern "C" fn eadk_backlight_set_brightness(_brightness: u8) {}

#[unsafe(no_mangle)]
extern "C" fn eadk_backlight_brightness() -> u8 {
    let max = u32::from(Backlight::MAX_LEVEL);
    let level = match librecalc_abi::setting(setting::BRIGHTNESS).unwrap_or(0) {
        0 => 8,
        level => level.min(max),
    };
    (level * 255 / max) as u8
}

#[unsafe(no_mangle)]
extern "C" fn eadk_battery_is_charging() -> bool {
    librecalc_abi::battery().is_ok_and(|status| status >> 8 & 1 != 0)
}

/// Epsilon's levels, from 0 (empty) to 4 (full).
#[unsafe(no_mangle)]
extern "C" fn eadk_battery_level() -> u8 {
    let percent = librecalc_abi::battery().map_or(0, |status| status & 0xFF);
    ((percent + 12) / 25).min(4) as u8
}

#[unsafe(no_mangle)]
extern "C" fn eadk_battery_voltage() -> f32 {
    librecalc_abi::battery_millivolts().map_or(0.0, |millivolts| millivolts as f32 / 1000.0)
}

#[unsafe(no_mangle)]
extern "C" fn eadk_timing_usleep(microseconds: u32) {
    let _ = librecalc_abi::sleep_us(microseconds);
}

#[unsafe(no_mangle)]
extern "C" fn eadk_timing_msleep(milliseconds: u32) {
    let mut left = u64::from(milliseconds) * 1000;
    while left > 0 {
        let step = left.min(u64::from(u32::MAX));
        let _ = librecalc_abi::sleep_us(step as u32);
        left -= step;
    }
}

#[unsafe(no_mangle)]
extern "C" fn eadk_timing_millis() -> u64 {
    millis()
}

pub(crate) fn millis() -> u64 {
    librecalc_abi::uptime().unwrap_or(0) / 1000
}

static RANDOM: Global<u32> = Global::new(0);

#[unsafe(no_mangle)]
extern "C" fn eadk_random() -> u32 {
    let mut x = match RANDOM.get() {
        0 => librecalc_abi::uptime().unwrap_or(0) as u32 | 1,
        x => x,
    };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    RANDOM.set(x);
    x
}

// LibreCalc's additions (include/librecalc.h).

/// What the additions offer; see librecalc.h for each level.
#[unsafe(no_mangle)]
extern "C" fn lc_api_level() -> u32 {
    1
}

#[unsafe(no_mangle)]
extern "C" fn lc_led_set(color: u16) {
    let _ = librecalc_abi::led_set(color.into());
}
