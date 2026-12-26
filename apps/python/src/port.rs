// SPDX-License-Identifier: GPL-3.0-only

use crate::console::Kind;
use crate::editor::Editor;
use crate::{canvas, console, keys, scripts};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use librecalc_numeric::{Float, parse_float};
use n0120_hardware::keyboard::Key;

unsafe extern "C" {
    fn lc_python_init(heap: *mut u8, heap_size: usize, stack: *mut u8, stack_size: usize);
    fn lc_python_exec(
        source: *const u8,
        length: usize,
        repl: i32,
        name: *const u8,
        name_length: usize,
    ) -> i32;
    fn lc_python_needs_more(source: *const u8) -> i32;
}

const HEAP_SIZE: usize = 112 * 1024;
const STACK_SIZE: usize = 32 * 1024;

// State the hooks share with the app. The app has one thread, so this is only unsound if
// `with` is called again on the same global inside `f`.
pub struct Global<T>(UnsafeCell<T>);

unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(unsafe { &mut *self.0.get() })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Error,
    Interrupted,
    Exit,
}

static RUNNING: Global<bool> = Global::new(false);

pub fn init() -> Result<(), librecalc_abi::Error> {
    let heap = librecalc_abi::alloc(HEAP_SIZE as u32)? as *mut u8;
    let stack = librecalc_abi::alloc(STACK_SIZE as u32)? as *mut u8;
    unsafe { lc_python_init(heap, HEAP_SIZE, stack, STACK_SIZE) };
    Ok(())
}

pub fn exec(source: &str, repl: bool, name: &str) -> Outcome {
    RUNNING.with(|running| *running = true);
    let status = unsafe {
        lc_python_exec(
            source.as_ptr(),
            source.len(),
            i32::from(repl),
            name.as_ptr(),
            name.len(),
        )
    };
    RUNNING.with(|running| *running = false);
    match status {
        0 => Outcome::Ok,
        2 => Outcome::Interrupted,
        3 => Outcome::Exit,
        _ => Outcome::Error,
    }
}

pub fn needs_more(source: &str) -> bool {
    let text: Vec<u8> = source.bytes().chain([0]).collect();
    unsafe { lc_python_needs_more(text.as_ptr()) != 0 }
}

fn keys_now() -> u64 {
    librecalc_abi::wait_event(0, 0).unwrap_or(0)
}

pub fn wait_release(mask: u64) {
    let mut keys = keys_now();
    while keys & mask != 0 {
        keys = librecalc_abi::wait_event(keys, 100_000).unwrap_or(0);
    }
}

pub fn wait_any_key() {
    const UNUSED: u64 = 1 << 7 | 1 << 9 | 1 << 10 | 1 << 11 | 1 << 35 | 1 << 41 | 1 << 47;
    const PHYSICAL: u64 = ((1 << 53) - 1) & !UNUSED;
    wait_release(PHYSICAL);
    let mut keys = 0;
    while keys & PHYSICAL == 0 {
        keys = librecalc_abi::wait_event(keys, 1_000_000).unwrap_or(0);
    }
    wait_release(PHYSICAL);
}

unsafe fn bytes<'a>(text: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(text, length) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_python_write(text: *const u8, length: usize, kind: i32) {
    let kind = match kind {
        1 => Kind::Error,
        2 => Kind::Note,
        _ => Kind::Output,
    };
    console::print(
        &String::from_utf8_lossy(unsafe { bytes(text, length) }),
        kind,
    );
    show_output();
}

fn show_output() {
    if RUNNING.with(|running| *running) && !canvas::active() {
        console::draw_live_throttled();
    }
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_back_pressed() -> i32 {
    show_output();
    let _ = librecalc_abi::stay_awake();
    let back = 1 << Key::Back as u8;
    if keys_now() & back == 0 {
        return 0;
    }
    wait_release(back);
    1
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_fatal() -> ! {
    librecalc_abi::app::crash()
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_uptime_us() -> u64 {
    librecalc_abi::uptime().unwrap_or(0)
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_sleep_us(microseconds: u32) {
    show_output();
    let _ = librecalc_abi::sleep_us(microseconds);
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_keys() -> u64 {
    show_output();
    keys_now()
}

fn script_name(name: *const u8, length: usize) -> String {
    let path = String::from_utf8_lossy(unsafe { bytes(name, length) }).into_owned();
    path.trim_start_matches("./").trim_start_matches('/').into()
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_script_size(name: *const u8, length: usize) -> usize {
    scripts::size(&script_name(name, length)).unwrap_or(usize::MAX)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_python_script_read(
    name: *const u8,
    length: usize,
    buffer: *mut u8,
    size: usize,
) {
    let source = scripts::load(&script_name(name, length)).unwrap_or_default();
    let length = source.len().min(size);
    unsafe { core::ptr::copy_nonoverlapping(source.as_ptr(), buffer, length) };
}

static INPUT: Global<String> = Global::new(String::new());

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_python_input(text: *mut *const u8, length: *mut usize) -> i32 {
    let Some(line) = read_line() else {
        return 3;
    };
    console::print(&format!("{line}\n"), Kind::Output);
    INPUT.with(|input| {
        *input = line;
        unsafe {
            text.write(input.as_ptr());
            length.write(input.len());
        }
    });
    0
}

fn read_line() -> Option<String> {
    canvas::stop();
    let mut line = Editor::default();
    let (mut keys, mut repeat) = (keys_now(), (0, 0));
    loop {
        console::draw_live(Some((&line.text(), line.cursor())));
        let pressed = graphite_ui::next_keys(&mut keys, &mut repeat, false, u64::MAX);
        let is = |key: Key| key.is_pressed(pressed);
        if is(Key::Back) {
            wait_release(1 << Key::Back as u8);
            return None;
        }
        if is(Key::EXE) || is(Key::OK) {
            wait_release(1 << Key::EXE as u8 | 1 << Key::OK as u8);
            return Some(line.text());
        }
        if is(Key::Backspace) {
            match Key::ShiftOn.is_pressed(keys) {
                true => line.clear_line(),
                false => line.backspace(),
            }
        } else if is(Key::Left) {
            line.left();
        } else if is(Key::Right) {
            line.right();
        } else if let Some(text) = keys::typed_raw(pressed, keys) {
            line.insert(text);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lc_kd_fill_rect(x: i32, y: i32, width: i32, height: i32, color: u16) {
    canvas::fill_rect(x, y, width, height, color);
}

#[unsafe(no_mangle)]
extern "C" fn lc_kd_get_pixel(x: i32, y: i32) -> u16 {
    canvas::get_pixel(x, y)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_kd_draw_string(
    text: *const u8,
    length: usize,
    x: i32,
    y: i32,
    color: u16,
    background: u16,
) {
    let text = String::from_utf8_lossy(unsafe { bytes(text, length) });
    canvas::draw_string(&text, x, y, color, background);
}

/// The shortest decimal digits that give back `value`, which is finite and positive: the first
/// one is the units of `* 10^exponent`.
#[unsafe(no_mangle)]
unsafe extern "C" fn lc_python_shortest(value: f64, digits: *mut i32, exponent: *mut i32) -> u64 {
    let text = format!("{:e}", Float(value));
    let (mantissa, power) = text.split_once('e').unwrap_or((&text, "0"));
    let mantissa = mantissa.replace('.', "");
    unsafe {
        digits.write(mantissa.len() as i32);
        exponent.write(power.parse().unwrap_or(0));
    }
    mantissa.parse().unwrap_or(0)
}

#[unsafe(no_mangle)]
extern "C" fn lc_python_decimal(mantissa: u64, exponent: i32) -> f64 {
    parse_float(&format!("{mantissa}e{exponent}")).unwrap_or(0.0)
}

// The maths functions compiler_builtins lacks.
#[unsafe(no_mangle)]
extern "C" fn atanh(x: f64) -> f64 {
    libm::atanh(x)
}

#[unsafe(no_mangle)]
extern "C" fn lgamma(x: f64) -> f64 {
    libm::lgamma(x)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn frexp(x: f64, exponent: *mut i32) -> f64 {
    let (significand, power) = libm::frexp(x);
    unsafe { exponent.write(power) };
    significand
}

#[unsafe(no_mangle)]
unsafe extern "C" fn modf(x: f64, integral: *mut f64) -> f64 {
    let (fraction, whole) = libm::modf(x);
    unsafe { integral.write(whole) };
    fraction
}
