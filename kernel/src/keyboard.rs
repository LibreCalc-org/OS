// SPDX-License-Identifier: GPL-3.0-only
use core::cell::{Cell, RefCell};
use cortex_m::interrupt::Mutex;
use librecalc_abi::Error;
use n0120_hardware::{
    Backlight,
    keyboard::{Key, wait_for_key_or_deadline},
    micros,
};

static STATE: Mutex<Cell<(u64, bool, u8, bool, bool)>> =
    Mutex::new(Cell::new((0, false, 0, false, false)));
static SCREEN: Mutex<RefCell<Option<Screen>>> = Mutex::new(RefCell::new(None));
/// (the keys, those that changed a moment ago, until when these stay as they are)
static CONTACTS: Mutex<Cell<(u64, u64, u64)>> = Mutex::new(Cell::new((0, 0, 0)));
static STOPPED_US: Mutex<Cell<u64>> = Mutex::new(Cell::new(0)); // The timer stops in standby.

const FORCE_CLOSE: u64 = 1 << Key::Shift as u8 | 1 << Key::Alpha as u8 | 1 << Key::Home as u8;
const DIM_AFTER: u64 = 30_000_000;
const DARK_AFTER: u64 = 60_000_000;
const DIM_LEVEL: u8 = 2;
const BOUNCE: u64 = 10_000;
const WORKING: u64 = 5_000_000;
const KEYS_EVERY: u64 = 50_000;

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Bright,
    Dim,
    Dark,
}

struct Screen {
    backlight: Backlight,
    level: u8,
    active: u64,
    awake: u64,
    waited: u64,
    shown: Shown,
}

pub fn set_brightness(level: u32) {
    let level = if level == 0 {
        8
    } else {
        level.min(Backlight::MAX_LEVEL.into()) as u8
    };
    cortex_m::interrupt::free(|cs| {
        let mut screen = SCREEN.borrow(cs).borrow_mut();
        match screen.as_mut() {
            Some(screen) => {
                screen.backlight.set_level(level);
                (screen.level, screen.active, screen.shown) = (level, micros(), Shown::Bright);
            }
            None => {
                *screen = Some(Screen {
                    backlight: Backlight::new(level),
                    level,
                    active: micros(),
                    awake: 0,
                    waited: 0,
                    shown: Shown::Bright,
                })
            }
        }
    });
}

fn with_screen<R>(change: impl FnOnce(&mut Screen) -> R) -> R {
    cortex_m::interrupt::free(|cs| change(SCREEN.borrow(cs).borrow_mut().as_mut().unwrap()))
}

pub fn light_up() {
    with_screen(|screen| screen.backlight.set_level(screen.level));
}

pub fn stay_awake() {
    with_screen(|screen| screen.awake = micros());
}

pub fn uptime() -> u64 {
    micros() + cortex_m::interrupt::free(|cs| STOPPED_US.borrow(cs).get())
}

fn auto_off() -> Option<u64> {
    let stored = crate::storage::get(librecalc_abi::setting::AUTO_OFF);
    let minutes = match stored.map_or(0, |value| value.try_into().map_or(0, u32::from_le_bytes)) {
        0 => 5,
        u32::MAX => return None,
        minutes => u64::from(minutes),
    };
    Some(minutes * 60_000_000)
}

/// Dims and darkens the screen when idle, and lights it up again when a key is down.
pub fn screen_deadline(key_held: bool) -> (u64, bool) {
    let now = micros();
    let powered = n0120_hardware::usb_powered();
    cortex_m::interrupt::free(|cs| {
        let mut screen = SCREEN.borrow(cs).borrow_mut();
        let screen = screen.as_mut().unwrap();
        let mut woke = false;
        if key_held || powered {
            woke = key_held && screen.shown == Shown::Dark;
            if screen.shown != Shown::Bright {
                screen.backlight.set_level(screen.level);
                screen.shown = Shown::Bright;
            }
            screen.active = now;
        }
        let idle = now.saturating_sub(screen.active);
        if idle >= DARK_AFTER && screen.shown != Shown::Dark {
            screen.backlight.turn_off();
            screen.shown = Shown::Dark;
        } else if idle >= DIM_AFTER && screen.shown == Shown::Bright {
            screen.backlight.set_level(screen.level.min(DIM_LEVEL));
            screen.shown = Shown::Dim;
        }
        let deadline = match screen.shown {
            Shown::Bright => screen.active + DIM_AFTER,
            Shown::Dim => screen.active + DARK_AFTER,
            Shown::Dark => u64::MAX,
        };
        (deadline, woke)
    })
}

fn off_deadline() -> u64 {
    if n0120_hardware::usb_powered() || crate::usb::computer() {
        return u64::MAX;
    }
    let used = with_screen(|screen| screen.active.max(screen.awake));
    auto_off().map_or(u64::MAX, |after| used + after)
}

fn read_keys() -> (u64, u64) {
    let raw = n0120_hardware::read_keyboard();
    let now = micros();
    cortex_m::interrupt::free(|cs| {
        let contacts = CONTACTS.borrow(cs);
        let (mut keys, mut recent, mut until) = contacts.get();
        if now >= until {
            recent = 0;
        }
        let changed = (raw ^ keys) & !recent;
        if changed != 0 {
            keys ^= changed;
            recent |= changed;
            until = now + BOUNCE;
        }
        contacts.set((keys, recent, until));
        (keys, if raw == keys { u64::MAX } else { until })
    })
}

/// All keys count as released, also while the last one still bounces.
fn forget_keys() {
    let until = micros() + BOUNCE;
    cortex_m::interrupt::free(|cs| CONTACTS.borrow(cs).set((0, u64::MAX, until)));
}

fn wait_onoff_released() {
    while Key::OnOff.is_pressed(n0120_hardware::read_keyboard()) {}
    let end = micros() + 20_000;
    while micros() < end {}
}

fn standby() -> bool {
    crate::power::suspend_led();
    let computer = crate::usb::computer();
    if computer {
        crate::usb::disconnect();
    }
    let (calendar, timer) = (n0120_hardware::calendar_us(), micros());
    let on = n0120_hardware::standby();
    let passed = n0120_hardware::calendar_us().saturating_sub(calendar);
    let stopped = passed.saturating_sub(micros() - timer);
    cortex_m::interrupt::free(|cs| {
        let total = STOPPED_US.borrow(cs);
        total.set(total.get() + stopped);
    });
    if computer {
        crate::usb::connect();
    }
    n0120_hardware::restart_battery(true);
    crate::led::resume();
    on
}

/// Keeps the core running with the screen off, for as long as the LED has something to show:
/// standby stops the timer it blinks with. True when OnOff is pressed.
fn light_led() -> bool {
    loop {
        crate::power::check_battery();
        let lit = crate::exam::active()
            || crate::power::led_animation_active()
            || crate::power::data_led_active()
            || (crate::power::charging_led_enabled()
                && n0120_hardware::usb_powered()
                && (n0120_hardware::battery_is_charging() || n0120_hardware::battery_is_full()));
        if !lit {
            return false;
        }
        n0120_hardware::sleep_until(micros() + 20_000);
        if Key::OnOff.is_pressed(n0120_hardware::read_keyboard())
            || crate::exam::active() && crate::usb::computer()
        {
            return true;
        }
    }
}

fn sleep() {
    let level = with_screen(|screen| screen.level);
    wait_onoff_released();
    n0120_hardware::screen_off();
    while !light_led() && !standby() {}
    n0120_hardware::restart_battery(false);
    let backlight = n0120_hardware::screen_on(level);
    wait_onoff_released();
    forget_keys();
    with_screen(|screen| {
        (screen.backlight, screen.active, screen.shown) = (backlight, micros(), Shown::Bright);
    });
}

pub fn wait_event(owner: u32, next: &mut Option<usize>, previous: u64, timeout_us: u32) -> u64 {
    wait(owner, next, previous, timeout_us, true)
}

fn wait(
    owner: u32,
    next: &mut Option<usize>,
    previous: u64,
    timeout_us: u32,
    auto_off: bool,
) -> u64 {
    let start = micros();
    let end = start + u64::from(timeout_us);
    let mut dark = with_screen(|screen| {
        // The result of a long calculation is still to be seen.
        if screen.shown == Shown::Bright && start.saturating_sub(screen.waited) >= WORKING {
            screen.active = start;
        }
        screen.shown == Shown::Dark
    });
    let keys = loop {
        let (mut raw, mut settled) = read_keys();
        let off = if auto_off { off_deadline() } else { u64::MAX };
        if Key::OnOff.is_pressed(raw) && !dark || raw == 0 && micros() >= off {
            sleep();
            (raw, settled) = read_keys();
        }
        crate::power::check_battery();
        let (screen_deadline, woke) = screen_deadline(raw != 0);
        if woke {
            // The key that lit the screen up isn't typed.
            while n0120_hardware::read_keyboard() != 0 {}
            forget_keys();
            raw = 0;
        }
        dark = with_screen(|screen| screen.shown == Shown::Dark);
        raw |= crate::power::leave(owner);
        let keys = update_keys(raw, owner, next);
        if keys != previous || next.is_some() || micros() >= end {
            break keys;
        }
        cortex_m::interrupt::free(|_| {
            if crate::usb::computer() == Key::Computer.is_pressed(keys) {
                wait_for_key_or_deadline(
                    end.min(screen_deadline)
                        .min(off)
                        .min(settled)
                        .min(crate::power::next_check()),
                    raw != 0,
                );
            }
        });
    };
    with_screen(|screen| screen.waited = micros());
    keys
}

/// Waits until `end` like `wait_event`, so that OnOff and force-close still work. An app that
/// sleeps is busy: the calculator doesn't turn off.
pub fn sleep_until(owner: u32, next: &mut Option<usize>, end: u64) {
    let mut keys = u64::MAX;
    while next.is_none() {
        let now = micros();
        let left = end.saturating_sub(now);
        if left == 0 {
            break;
        }
        // Reading all keys takes longer than a short sleep.
        if left < 2_000 && now < with_screen(|screen| screen.waited) + KEYS_EVERY {
            n0120_hardware::sleep_until(end);
        } else {
            keys = wait(owner, next, keys, left.min(u32::MAX.into()) as u32, false);
        }
    }
}

/// Whether SHIFT, ALPHA and HOME were just pressed together, read straight from the keys for an
/// app that isn't waiting for them. They then count as seen, so the next app isn't closed too.
pub fn force_close_pressed() -> bool {
    let keys = n0120_hardware::read_keyboard();
    cortex_m::interrupt::free(|cs| {
        let state = STATE.borrow(cs);
        let pressed = keys & !state.get().0;
        let close = keys & FORCE_CLOSE == FORCE_CLOSE && pressed & FORCE_CLOSE != 0;
        if close {
            state.set((keys, false, 0, false, false));
        }
        close
    })
}

fn update_keys(keys: u64, owner: u32, next: &mut Option<usize>) -> u64 {
    let (keys, force_close) = cortex_m::interrupt::free(|cs| {
        let state = STATE.borrow(cs);
        let (previous, mut shift, mut alpha, mut shift_used, mut alpha_used) = state.get();
        let pressed = keys & !previous;
        let shift_down = Key::Shift.is_pressed(keys);
        let alpha_down = Key::Alpha.is_pressed(keys);
        if Key::Shift.is_pressed(pressed) {
            shift = !shift;
        }
        if Key::Alpha.is_pressed(pressed) {
            alpha = (alpha + 1) % 3;
        }
        let shown = keys
            | u64::from(crate::usb::computer()) << Key::Computer as u8
            | u64::from(shift) << Key::ShiftOn as u8
            | u64::from(alpha) << Key::AlphaOn as u8;
        if pressed & !(1 << Key::Shift as u8 | 1 << Key::Alpha as u8) != 0 {
            // A modifier held through another key stays active until released;
            // a toggled one is consumed after a single key.
            if shift_down {
                shift_used = true;
            } else {
                shift = false;
                shift_used = false;
            }
            if alpha_down {
                alpha_used = true;
            } else {
                if alpha != 2 {
                    alpha = 0;
                }
                alpha_used = false;
            }
        }
        if !shift_down && shift_used {
            shift = false;
            shift_used = false;
        }
        if !alpha_down && alpha_used {
            if alpha != 2 {
                alpha = 0;
            }
            alpha_used = false;
        }
        let force_close = keys & FORCE_CLOSE == FORCE_CLOSE && pressed & FORCE_CLOSE != 0;
        if force_close {
            (shift, alpha, shift_used, alpha_used) = (false, 0, false, false);
        }
        state.set((keys, shift, alpha, shift_used, alpha_used));
        (shown, force_close)
    });
    if force_close {
        *next = Some(crate::process::exit(owner, Err(Error::EINTR)));
    }
    keys
}
