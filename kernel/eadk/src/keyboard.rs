// SPDX-License-Identifier: GPL-3.0-only
//! Keys and Epsilon's events. An event is a key plus 54 per modifier page: plain, shift, alpha,
//! then shift and alpha. A combination Epsilon has no event for falls back to alpha, then plain.

use crate::{Global, millis};
use n0120_hardware::Key;

/// The keys the calculator has: indices 7, 9 to 11, 35, 41 and 47 are unused.
const KEYS: u64 = (1 << 53) - 1 & !(1 << 7 | 0b111 << 9 | 1 << 35 | 1 << 41 | 1 << 47);
const PAGE: u16 = 54;
const NONE: u16 = 4 * PAGE;
const BACKSPACE: u16 = 17;
const PERCENT: u16 = 2 * PAGE + BACKSPACE;
const DELAY_BEFORE_REPEAT: u64 = 299;
const DELAY_BETWEEN_REPEATS: u64 = 50;

/// The keys last seen by `eadk_event_get`, with the modifier bits.
static SEEN: Global<u64> = Global::new(0);
/// The held key whose event repeats, and when.
static REPEAT: Global<Option<(u16, u16, u64)>> = Global::new(None);

/// Keys held when the app starts aren't events.
pub fn init() {
    SEEN.set(scan());
}

/// HOME leaves the app.
fn scan_after(previous: u64, timeout_us: u32) -> u64 {
    let keys = librecalc_abi::wait_event(previous, timeout_us).unwrap_or(previous);
    if Key::Home.is_pressed(keys) {
        crate::exit(0);
    }
    keys
}

fn scan() -> u64 {
    scan_after(0, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_keyboard_scan() -> u64 {
    scan() & KEYS
}

#[unsafe(no_mangle)]
extern "C" fn eadk_usb_is_plugged() -> bool {
    let computer = Key::Computer.is_pressed(scan());
    computer || librecalc_abi::battery().is_ok_and(|status| status >> 9 & 1 != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_event_get(timeout: *mut i32) -> u16 {
    let timeout = unsafe { timeout.as_mut() };
    let deadline = timeout
        .as_ref()
        .map_or(u64::MAX, |&&mut ms| millis() + ms.max(0) as u64);
    let event = loop {
        let (now, held) = (millis(), SEEN.get());
        let repeat = REPEAT.get().filter(|&(key, _, _)| held >> key & 1 != 0);
        let until = deadline.min(repeat.map_or(u64::MAX, |(_, _, due)| due));
        // Scans even when the time is up: polling with no timeout must still see keys, and
        // HOME, force-close and OnOff only work while the kernel waits for keys.
        let keys = scan_after(
            held,
            until
                .saturating_sub(now)
                .saturating_mul(1000)
                .min(u32::MAX.into()) as u32,
        );
        SEEN.set(keys);
        let pressed = keys & !held & KEYS;
        if pressed != 0 {
            let key = pressed.trailing_zeros() as u16;
            let event = event(key, keys);
            REPEAT.set(repeats(event).then(|| (key, event, millis() + DELAY_BEFORE_REPEAT)));
            break event;
        }
        // Only now: in a slow app, the key may have been released since the last event.
        if let Some((key, event, due)) = repeat
            && keys >> key & 1 != 0
            && millis() >= due
        {
            REPEAT.set(Some((key, event, millis() + DELAY_BETWEEN_REPEATS)));
            break event;
        }
        if millis() >= deadline {
            break NONE;
        }
    };
    if let Some(timeout) = timeout {
        *timeout = deadline.saturating_sub(millis()).min(i32::MAX as u64) as i32;
    }
    event
}

/// `keys` holds the modifiers in effect when `key` was pressed (kernel/src/keyboard.rs).
fn event(key: u16, keys: u64) -> u16 {
    if key == Key::Shift as u16 || key == Key::Alpha as u16 {
        return key;
    }
    let shift = Key::ShiftOn.is_pressed(keys);
    let lock = Key::AlphaLock.is_pressed(keys);
    let alpha = lock || Key::AlphaOn.is_pressed(keys);
    let pages: &[u16] = match (shift, alpha) {
        (false, false) => &[0],
        (true, false) => &[1, 0],
        (false, true) => &[2, 0],
        (true, true) => &[3, 2, 0],
    };
    let event = pages
        .iter()
        .map(|page| page * PAGE + key)
        .find(|&event| defined(event))
        .unwrap_or(key);
    if event == PERCENT && lock {
        BACKSPACE
    } else {
        event
    }
}

/// The events in Epsilon's eadk.h.
fn defined(event: u16) -> bool {
    let key = event % PAGE;
    match event / PAGE {
        0 => true,
        1 => matches!(key, 0..=3 | 13..=29),
        2 => matches!(key, 14..=34 | 36..=40 | 42..=46 | 48..=49),
        3 => matches!(key, 18..=34 | 36..=40 | 42..=45),
        _ => false,
    }
}

/// Arrows, with or without shift, BACK and backspace.
fn repeats(event: u16) -> bool {
    matches!(event, 0..=3 | 5 | BACKSPACE) || (PAGE..PAGE + 4).contains(&event)
}
