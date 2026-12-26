// SPDX-License-Identifier: GPL-3.0-only
//   L                    lists the apps: one `address size name` line each, address in hex
//   I name, header+slot  asks where to install the app with this 32-byte header (slot: 0 any,
//                        1 A, 2 B); replies with its address once the user chose and it's erased
//   W data               writes the next part of the app, from byte 32, at most 4 KiB a request
//   F                    finishes the install: the app appears
//   D address            asks to delete the app at this address (four bytes, little-endian)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use librecalc_abi::{Error, ExternalAppHeader};
use librecalc_usb::{Link, Protocol};

pub const APP_HEADER: usize = size_of::<ExternalAppHeader>();
const MAX_DATA: usize = 4096 + APP_HEADER;
const BUSY_US: u64 = 30_000;
const IDLE_US: u64 = 5_000;

pub const OK: u8 = 0;
pub const BAD_REQUEST: u8 = 1;
pub const NOT_FOUND: u8 = 2;
pub const CANCELLED: u8 = 3;
pub const NO_SPACE: u8 = 4;
pub const FAILED: u8 = 6;
pub const BUSY: u8 = 7;

const PROTOCOL: Protocol = Protocol {
    magic: b"LCA2",
    old: b"LCAP",
    update: "this lcnwa.py is too old for the calculator",
    max_data: MAX_DATA,
    busy: BUSY,
};

pub enum Request {
    Install {
        name: String,
        header: [u8; APP_HEADER],
        slot: u8,
    },
    Delete {
        address: u32,
    },
    Installed {
        address: u32,
    },
    Changed,
}

pub struct Progress {
    pub name: String,
    pub written: u32,
    pub size: u32,
}

pub struct Channel {
    link: Link,
    pub progress: Option<Progress>,
}

impl Channel {
    pub fn new() -> Self {
        Channel {
            link: Link::new(&PROTOCOL),
            progress: None,
        }
    }

    pub fn poll(&mut self) -> (Option<Request>, u64) {
        let start = librecalc_abi::uptime().unwrap_or(0);
        let mut active = start;
        loop {
            if !self.link.send() {
                return (None, 1);
            }
            match self.link.receive() {
                Ok(true) => active = librecalc_abi::uptime().unwrap_or(0),
                Ok(false) => {}
                Err(_) => {
                    self.progress = None;
                    return (None, 500);
                }
            }
            if let Some(request) = self.link.request(false) {
                if let Some(request) = self.handle(request.command, request.name, &request.data) {
                    return (Some(request), 1);
                }
                active = librecalc_abi::uptime().unwrap_or(0);
                continue;
            }
            let now = librecalc_abi::uptime().unwrap_or(0);
            let streaming = self.progress.is_some() || self.link.receiving();
            if !streaming || now - start >= BUSY_US || now - active >= IDLE_US {
                break;
            }
        }
        (None, if self.progress.is_some() { 1 } else { 20 })
    }

    pub fn connected(&mut self) -> bool {
        self.link.receive().is_ok()
    }

    pub fn answer(&mut self, status: u8, payload: &[u8]) {
        self.link.answer(status, payload);
    }

    fn handle(&mut self, command: u8, name: Vec<u8>, data: &[u8]) -> Option<Request> {
        match command {
            b'L' => {
                let mut list = String::new();
                for app in graphite_ui::external_apps() {
                    list += &format!("{:08x} {} {}\n", app.address(), app.size, app.name());
                }
                self.answer(OK, list.as_bytes());
            }
            b'I' if data.len() == APP_HEADER + 1 => {
                let header = data[..APP_HEADER].try_into().unwrap();
                let name = String::from_utf8_lossy(&name).into_owned();
                return Some(Request::Install {
                    name,
                    header,
                    slot: data[APP_HEADER],
                });
            }
            b'W' | b'F' if self.progress.is_none() => self.answer(CANCELLED, &[]),
            b'W' => match librecalc_abi::external_app_write(data) {
                Ok(()) => {
                    if let Some(progress) = &mut self.progress {
                        progress.written += data.len() as u32;
                    }
                    self.answer(OK, &[]);
                }
                Err(error) => self.fail(error),
            },
            b'F' => {
                self.progress = None;
                match librecalc_abi::external_app_finish() {
                    Ok(address) => {
                        self.answer(OK, &address.to_le_bytes());
                        return Some(Request::Installed { address });
                    }
                    Err(error) => self.fail(error),
                }
                return Some(Request::Changed);
            }
            b'D' if data.len() == 4 => {
                return Some(Request::Delete {
                    address: u32::from_le_bytes(data.try_into().unwrap()),
                });
            }
            _ => self.answer(BAD_REQUEST, &[]),
        }
        None
    }

    fn fail(&mut self, error: Error) {
        self.progress = None;
        self.answer(FAILED, format!("{error:?}").as_bytes());
    }
}
