// SPDX-License-Identifier: GPL-3.0-only

use crate::port::Global;
use crate::scripts;
use alloc::borrow::Cow;
use alloc::string::String;
use librecalc_usb::{Link, Protocol};

const OK: u8 = 0;
const BAD_REQUEST: u8 = 1;
const INVALID_NAME: u8 = 2;
const NOT_FOUND: u8 = 3;
const STORAGE_FULL: u8 = 4;
const BUSY: u8 = 6;

pub enum Action {
    None,
    Changed,
    Run(String),
}

static LINK: Global<Link> = Global::new(Link::new(&Protocol {
    magic: b"LCP2",
    old: b"LCPY",
    update: "this lcpy.py is too old for the calculator",
    max_data: scripts::MAX_SIZE,
    busy: BUSY,
}));

/// Answers the computer, and returns when to look again (ms). While `busy`, requests are refused
/// at once, so that none runs later than the tool that sent it.
pub fn poll(busy: bool) -> (Action, u64) {
    LINK.with(|link| {
        if !link.send() {
            return (Action::None, 10);
        }
        if link.receive().is_err() {
            return (Action::None, 500);
        }
        let mut action = Action::None;
        if let Some(request) = link.request(busy) {
            let (status, payload, next) = handle(request.command, &request.name, &request.data);
            link.answer(status, &payload);
            action = next;
        }
        (action, if busy && !link.receiving() { 250 } else { 20 })
    })
}

fn handle(command: u8, name: &[u8], data: &[u8]) -> (u8, Cow<'static, [u8]>, Action) {
    if command == b'L' {
        return (
            OK,
            scripts::list().join("\n").into_bytes().into(),
            Action::None,
        );
    }
    let Some(file) = core::str::from_utf8(name).ok().and_then(scripts::file_name) else {
        let status = if matches!(command, b'P' | b'G' | b'D' | b'R') {
            INVALID_NAME
        } else {
            BAD_REQUEST
        };
        return (status, Cow::default(), Action::None);
    };
    let exists = scripts::size(&file).is_some();
    match command {
        b'P' => match core::str::from_utf8(data) {
            Ok(source) => match scripts::save(&file, source) {
                Ok(()) => (OK, Cow::default(), Action::Changed),
                Err(_) => (STORAGE_FULL, Cow::default(), Action::None),
            },
            Err(_) => (BAD_REQUEST, b"scripts are UTF-8 text".into(), Action::None),
        },
        _ if !exists => (NOT_FOUND, Cow::default(), Action::None),
        b'G' => (
            OK,
            scripts::load(&file).unwrap_or_default().as_bytes().into(),
            Action::None,
        ),
        b'D' => {
            scripts::delete(&file);
            (OK, Cow::default(), Action::Changed)
        }
        b'R' => (OK, Cow::default(), Action::Run(file)),
        _ => (BAD_REQUEST, Cow::default(), Action::None),
    }
}
