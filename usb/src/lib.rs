// SPDX-License-Identifier: GPL-3.0-only
// Numbers are little-endian. A request is a magic, a command byte, the name's length (one byte),
// the data's length (four bytes), an id the computer chose (four bytes), the CRC-32 of all the
// others (four bytes), the name and the data. The reply is the magic, a status byte, the payload's
// length (four bytes), the request's id and the payload. The computer drops replies with another
// id: they answer a request it gave up on.
#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use librecalc_abi::{Error, USB_BLOCK_SIZE};

const HEADER: usize = 18;
const OLD_HEADER: usize = 10;
const BLOCKS_PER_READ: usize = 16;
/// A request that stops arriving for this long is dropped, so the next one is read on its own.
const STALE_US: u64 = 2_000_000;
/// What waits after this long without `receive` may come from a tool that gave up.
const AWAY_US: u64 = 1_000_000;

#[derive(Debug, PartialEq)]
pub struct Request {
    pub command: u8,
    pub name: Vec<u8>,
    pub data: Vec<u8>,
}

/// The magic of each protocol, that of its version without ids, and what to tell that version.
pub struct Protocol {
    pub magic: &'static [u8; 4],
    pub old: &'static [u8; 4],
    pub update: &'static str,
    pub max_data: usize,
    pub busy: u8,
}

enum Frame {
    Request(u32, Request),
    Refused(u32),
    Old,
}

struct Frames {
    received: Vec<u8>,
    skip: usize,
}

pub struct Link {
    protocol: &'static Protocol,
    frames: Frames,
    reply: Vec<u8>,
    sent: usize,
    id: u32,
    heard: u64,
    checked: u64,
    late: bool,
}

impl Link {
    pub const fn new(protocol: &'static Protocol) -> Self {
        Link {
            protocol,
            frames: Frames {
                received: Vec::new(),
                skip: 0,
            },
            reply: Vec::new(),
            sent: 0,
            id: 0,
            heard: 0,
            checked: 0,
            late: false,
        }
    }

    pub fn receiving(&self) -> bool {
        !self.frames.received.is_empty() || self.frames.skip > 0
    }

    pub fn receive(&mut self) -> Result<bool, Error> {
        let now = librecalc_abi::uptime().unwrap_or(0);
        self.late |= now.saturating_sub(self.checked) > AWAY_US;
        self.checked = now;
        let received = &mut self.frames.received;
        let mut heard = false;
        for _ in 0..BLOCKS_PER_READ {
            let length = received.len();
            received.resize(length + USB_BLOCK_SIZE, 0);
            let result = librecalc_abi::usb_read(&mut received[length..]);
            let read = *result.as_ref().unwrap_or(&0) as usize;
            received.truncate(length + read);
            heard |= read > 0;
            match result {
                Ok(_) if read == USB_BLOCK_SIZE => {}
                Err(Error::EPIPE) => {
                    self.frames.clear();
                    return Err(Error::EPIPE);
                }
                _ => break,
            }
        }
        if heard {
            self.heard = now;
        } else if now.saturating_sub(self.heard) >= STALE_US {
            self.frames.clear();
        }
        self.late &= heard || self.receiving();
        Ok(heard)
    }

    /// The next request, to be answered with `answer`. While `busy`, and for requests that waited
    /// while nothing was read, the computer is told so instead.
    pub fn request(&mut self, busy: bool) -> Option<Request> {
        match self.frames.next(self.protocol, busy || self.late)? {
            Frame::Request(id, request) => {
                self.id = id;
                return Some(request);
            }
            Frame::Refused(id) => {
                self.id = id;
                self.answer(self.protocol.busy, &[]);
            }
            Frame::Old => {
                let update = self.protocol.update.as_bytes();
                let length = (update.len() as u32).to_le_bytes();
                self.reply = [self.protocol.old, [1].as_slice(), &length, update].concat();
                self.sent = 0;
                self.send();
            }
        }
        None
    }

    pub fn answer(&mut self, status: u8, payload: &[u8]) {
        // However long the user took to decide, what the computer sends next is not late.
        self.checked = librecalc_abi::uptime().unwrap_or(0);
        self.reply = [
            self.protocol.magic.as_slice(),
            &[status],
            &(payload.len() as u32).to_le_bytes(),
            &self.id.to_le_bytes(),
            payload,
        ]
        .concat();
        self.sent = 0;
        self.send();
    }

    pub fn send(&mut self) -> bool {
        while self.sent < self.reply.len() {
            match librecalc_abi::usb_write(&self.reply[self.sent..]) {
                Ok(written) => self.sent += written as usize,
                Err(Error::EAGAIN) => return false,
                Err(_) => self.sent = self.reply.len(),
            }
        }
        self.reply = Vec::new();
        self.sent = 0;
        true
    }
}

impl Frames {
    fn clear(&mut self) {
        self.received.clear();
        self.skip = 0;
    }

    fn drop(&mut self, count: usize) {
        let here = count.min(self.received.len());
        self.received.drain(..here);
        self.skip = count - here;
    }

    fn next(&mut self, protocol: &Protocol, refuse: bool) -> Option<Frame> {
        self.drop(self.skip);
        while self.skip == 0 {
            let found = self
                .received
                .windows(4)
                .position(|window| window == protocol.magic || window == protocol.old);
            let Some(start) = found else {
                let keep = self.received.len().min(3);
                self.received.drain(..self.received.len() - keep);
                return None;
            };
            self.received.drain(..start);
            let old = self.received.starts_with(protocol.old);
            let header = if old { OLD_HEADER } else { HEADER };
            if self.received.len() < header {
                return None;
            }
            let word =
                |at: usize| u32::from_le_bytes(self.received[at..at + 4].try_into().unwrap());
            let (command, name_length) = (self.received[4], usize::from(self.received[5]));
            let data_length = word(6) as usize;
            if data_length > protocol.max_data {
                self.received.drain(..4);
                continue;
            }
            let end = header + name_length + data_length;
            if old {
                self.drop(end);
                return Some(Frame::Old);
            }
            let (id, sum) = (word(10), word(14));
            if refuse {
                self.drop(end);
                return Some(Frame::Refused(id));
            }
            if self.received.len() < end {
                let room = end + USB_BLOCK_SIZE;
                self.received.reserve_exact(room - self.received.len());
                return None;
            }
            if !crc(crc(!0, &self.received[..14]), &self.received[HEADER..end]) != sum {
                // The computer stopped halfway: the next request may start inside this one.
                self.received.drain(..4);
                continue;
            }
            let rest = self.received.split_off(end);
            let mut data = core::mem::replace(&mut self.received, rest);
            let name = data[HEADER..HEADER + name_length].to_vec();
            data.drain(..HEADER + name_length);
            return Some(Frame::Request(
                id,
                Request {
                    command,
                    name,
                    data,
                },
            ));
        }
        None
    }
}

fn crc(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = crc >> 1 ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const PROTOCOL: Protocol = Protocol {
        magic: b"TST2",
        old: b"TEST",
        update: "update",
        max_data: 100,
        busy: 9,
    };

    fn frame(id: u32, name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut out = [
            b"TST2P".as_slice(),
            &[name.len() as u8],
            &(data.len() as u32).to_le_bytes(),
            &id.to_le_bytes(),
        ]
        .concat();
        let sum = !crc(crc(crc(!0, &out), name), data);
        out.extend_from_slice(&sum.to_le_bytes());
        [&out, name, data].concat()
    }

    fn read(bytes: &[u8], refuse: bool) -> Vec<(u32, Option<Vec<u8>>)> {
        let mut frames = Frames {
            received: Vec::new(),
            skip: 0,
        };
        let mut out = vec![];
        for piece in bytes.chunks(7) {
            frames.received.extend_from_slice(piece);
            while let Some(frame) = frames.next(&PROTOCOL, refuse) {
                out.push(match frame {
                    Frame::Request(id, request) => (id, Some(request.data)),
                    Frame::Refused(id) => (id, None),
                    Frame::Old => (0, None),
                });
            }
        }
        out
    }

    #[test]
    fn crc_is_zlibs() {
        assert_eq!(!crc(!0, b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn reads_requests_in_pieces() {
        let bytes = [frame(1, b"a.py", b"x = 1"), frame(2, b"", b"")].concat();
        let expected = vec![(1, Some(b"x = 1".to_vec())), (2, Some(vec![]))];
        assert_eq!(read(&bytes, false), expected);
        assert_eq!(read(&bytes, true), vec![(1, None), (2, None)]);
    }

    #[test]
    fn the_buffer_does_not_grow_after_the_header() {
        let mut frames = Frames {
            received: frame(1, b"a.py", &[b'a'; 100])[..HEADER].to_vec(),
            skip: 0,
        };
        assert!(frames.next(&PROTOCOL, false).is_none());
        assert!(frames.received.capacity() >= HEADER + 4 + 100 + USB_BLOCK_SIZE);
    }

    #[test]
    fn a_request_cut_short_does_not_swallow_the_next() {
        let first = frame(1, b"a.py", &[b'a'; 90]);
        let second = frame(2, b"a.py", &[b'b'; 90]);
        let bytes = [&first[..60], &second].concat();
        assert_eq!(read(&bytes, false), vec![(2, Some(vec![b'b'; 90]))]);
    }

    #[test]
    fn data_with_the_magic_in_it_is_data() {
        let bytes = [frame(1, b"a", b"TST2 TEST"), frame(2, b"a", b"")].concat();
        let ids: Vec<u32> = read(&bytes, false).iter().map(|entry| entry.0).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(read(&bytes, true).len(), 2);
    }

    #[test]
    fn answers_a_tool_without_ids_once() {
        let old = [b"TESTP\x01\x04\0\0\0a".as_slice(), b"TEST"].concat();
        assert_eq!(read(&old, false), vec![(0, None)]);
        assert_eq!(read(&[old, frame(3, b"a", b"")].concat(), false).len(), 2);
    }
}
