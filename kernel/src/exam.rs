// SPDX-License-Identifier: GPL-3.0-only
use core::sync::atomic::{AtomicU32, Ordering};
use librecalc_abi::Error;
use n0120_hardware::EXAM_KEY;

use crate::{process::App, storage};

const BLOCKED: [&str; 3] = ["apps.browser", "apps.elements", "apps.redox"];
const ORANGE: u16 = 0xFA00;
const BLINK: u64 = 1_500_000;
const BLINK_ON: u64 = 500_000;

static STARTED: AtomicU32 = AtomicU32::new(0);
static BOOTED: AtomicU32 = AtomicU32::new(0);

pub fn init() {
    sync_clock();
    let started = storage::raw_get(EXAM_KEY)
        .map_or(0, |value| value.try_into().map_or(1, u32::from_le_bytes));
    STARTED.store(started, Ordering::Relaxed);
}

pub fn active() -> bool {
    STARTED.load(Ordering::Relaxed) != 0
}

pub fn status() -> u64 {
    match STARTED.load(Ordering::Relaxed) {
        0 => 0,
        started => {
            let now = BOOTED.load(Ordering::Relaxed).wrapping_add(uptime());
            u64::from(now.saturating_sub(started)) << 32 | u64::from(started)
        }
    }
}

fn uptime() -> u32 {
    (crate::keyboard::uptime() / 1_000_000) as u32
}

fn sync_clock() -> u32 {
    let now = (n0120_hardware::calendar_us() / 1_000_000) as u32;
    BOOTED.store(now.wrapping_sub(uptime()), Ordering::Relaxed);
    now.max(1)
}

pub fn allows(app: App) -> bool {
    !active() || matches!(app, App::Native(app) if !BLOCKED.contains(&app.name()))
}

pub fn start() -> Result<(), Error> {
    if n0120_hardware::usb_powered() || crate::usb::computer() {
        return Err(Error::EBUSY);
    }
    storage::forget_session()?;
    crate::process::save_all();
    let now = sync_clock();
    storage::raw_set(EXAM_KEY, &now.to_le_bytes())?;
    let _ = crate::clipboard::write(&[]);
    STARTED.store(now, Ordering::Relaxed);
    Ok(())
}

pub fn leave() -> bool {
    let left = active()
        && crate::usb::computer()
        && storage::forget_session().is_ok()
        && storage::raw_del(EXAM_KEY).is_ok();
    if left {
        let _ = crate::clipboard::write(&[]);
        STARTED.store(0, Ordering::Relaxed);
        crate::led::set(0);
    }
    left
}

pub fn next_blink(now: u64) -> u64 {
    if !active() {
        return u64::MAX;
    }
    let phase = now % BLINK;
    now - phase + if phase < BLINK_ON { BLINK_ON } else { BLINK }
}

pub fn update(now: u64) {
    if active() {
        crate::led::show(if now % BLINK < BLINK_ON { ORANGE } else { 0 });
    }
}
