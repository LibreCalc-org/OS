// SPDX-License-Identifier: GPL-3.0-only
//! The part of Epsilon that external apps read to save files, through the community helper
//! from framagit.org/Yaya.Cout/numworks-extapp-storage: an N0120 slot info at the start of AXI
//! SRAM points to a userland header, which points to Epsilon's file system in RAM. While an app
//! runs, that file system holds the store's `nwa/` keys; they go back to the store when it exits.

use core::ops::Range;
use librecalc_abi::Error;
use n0120_hardware::{EXTERNAL_FLASH_END, NWA_RAM};

use crate::{memory, process::GLOBALS, storage};

const SIZE: usize = 42 * 1024;
const PREFIX: &[u8] = b"nwa/";
/// Where the part of a file past the store's largest value goes.
const REST: &[u8] = b"nwx/";
const MAGIC: [u8; 4] = 0xBADD_0BEE_u32.to_be_bytes();
const SLOT_INFO_MAGIC: u32 = 0xEFEE_DBBA;
const USERLAND_MAGIC: u32 = 0xDEC0_EDFE;
const USERLAND_HEADER: usize = GLOBALS + 16;
const KERNEL_TO_USERLAND: usize = 0x20000 - 8;
pub const N0110_RAM: Range<usize> = 0x2000_0000..0x2004_0000;

static DEVICE_NAME: &[u8] = b"LibreCalc\0";

unsafe extern "C" {
    static __apps_end: u8;
}

#[repr(C)]
struct UserlandHeader {
    magic: u32,
    version: [u8; 8],
    storage: *const u8,
    storage_size: usize,
    apps_start: *const u8,
    apps_end: *const u8,
    ram_start: *const u8,
    ram_end: *const u8,
    name_start: *const u8,
    name_end: *const u8,
    magic_end: u32,
}

unsafe impl Sync for UserlandHeader {}

#[used]
#[unsafe(link_section = ".eps_userland")]
static FLASH_USERLAND_HEADER: UserlandHeader = UserlandHeader {
    magic: USERLAND_MAGIC,
    version: [0; 8],
    storage: memory::NWA_FS.start as *const u8,
    storage_size: SIZE,
    apps_start: &raw const __apps_end,
    apps_end: EXTERNAL_FLASH_END as *const u8,
    ram_start: NWA_RAM.start as *const u8,
    ram_end: NWA_RAM.end as *const u8,
    name_start: DEVICE_NAME.as_ptr(),
    name_end: DEVICE_NAME.as_ptr().wrapping_add(DEVICE_NAME.len()),
    magic_end: USERLAND_MAGIC,
};

const _: () = assert!(SIZE + 24 <= memory::NWA_FS.end - memory::NWA_FS.start);

pub fn prepare(owner: u32, flash: Range<u32>, ram: Range<usize>) -> Result<usize, Error> {
    let files = memory::alloc_fs(owner)?;
    fill(unsafe { core::slice::from_raw_parts_mut(files as *mut u8, SIZE + 8) });
    unsafe { ((files + SIZE + 20) as *mut u32).write_volatile(SIZE as u32) };
    let name = DEVICE_NAME.as_ptr_range();
    let slot_info = [
        SLOT_INFO_MAGIC,
        USERLAND_HEADER.wrapping_sub(KERNEL_TO_USERLAND) as u32,
        USERLAND_HEADER as u32,
        SLOT_INFO_MAGIC,
    ];
    let userland_header = [
        USERLAND_MAGIC,
        0, // expected software version: 8 bytes
        0,
        files as u32,
        SIZE as u32,
        flash.start,
        flash.end,
        ram.start as u32,
        ram.end as u32,
        name.start as u32,
        name.end as u32,
        USERLAND_MAGIC,
    ];
    unsafe {
        core::ptr::copy_nonoverlapping(slot_info.as_ptr(), GLOBALS as *mut u32, slot_info.len());
        core::ptr::copy_nonoverlapping(
            userland_header.as_ptr(),
            USERLAND_HEADER as *mut u32,
            userland_header.len(),
        );
    }
    Ok(files)
}

fn fill(files: &mut [u8]) {
    files[..4].copy_from_slice(&MAGIC);
    files[SIZE + 4..SIZE + 8].copy_from_slice(&MAGIC);
    let mut at = 4;
    let mut index = 0;
    while let Ok(key) = storage::keys(PREFIX, index) {
        index += 1;
        let name = &key[PREFIX.len()..];
        let Ok(content) = storage::get(key) else {
            continue;
        };
        let rest = storage::get(&key_for(REST, name)).unwrap_or(&[]);
        let size = 2 + name.len() + 1 + content.len() + rest.len();
        // Two zero bytes must stay after the last file.
        if name.is_empty()
            || name.contains(&0)
            || size > u16::MAX.into()
            || at + size + 2 > SIZE + 4
        {
            continue;
        }
        let record = &mut files[at..at + size];
        record[..2].copy_from_slice(&(size as u16).to_le_bytes());
        record[2..2 + name.len()].copy_from_slice(name);
        record[2 + name.len()] = 0;
        let (first, second) = record[3 + name.len()..].split_at_mut(content.len());
        first.copy_from_slice(content);
        second.copy_from_slice(rest);
        at += size;
    }
}

/// Puts the app's files back in the store: all of them, or none when there is no room for them.
/// An app that was closed by force may have been replacing a file, so then nothing is deleted.
pub fn save(files: usize, forced: bool) -> Result<(), Error> {
    let files = unsafe { core::slice::from_raw_parts(files as *const u8, SIZE + 4) };
    let (mut size, mut count, mut long) = (0, 0, false);
    let valid = parse(files, |name, content| {
        if PREFIX.len() + name.len() > KEY {
            long = true;
            return;
        }
        let records = 1 + usize::from(content.len() > storage::MAX_VALUE);
        count += records;
        size += records * (RECORD + PREFIX.len() + name.len()) + content.len();
    });
    if !valid {
        return Ok(());
    }
    let gone = |stored: &[u8]| {
        let mut kept = false;
        parse(files, |name, _| kept |= name == &stored[PREFIX.len()..]);
        !kept
    };
    let (used, capacity) = storage::stats();
    let mut used = used as usize;
    let mut keys = 0;
    while let Ok(key) = storage::keys(&[], keys as u32) {
        keys += 1;
        count += 1;
        if (key.starts_with(PREFIX) || key.starts_with(REST)) && !(forced && gone(key)) {
            used -= RECORD + key.len() + storage::get(key).map_or(0, <[u8]>::len);
            count -= 1;
        }
    }
    if used + size > capacity as usize || count > librecalc_abi::STORE_KEYS {
        return Err(Error::ENOSPC);
    }

    let mut result = write(files);
    if !forced {
        for prefix in [PREFIX, REST] {
            let mut index = 0;
            while let Ok(stored) = storage::keys(prefix, index) {
                if !gone(stored) || storage::del(&key_for(stored, &[])).is_err() {
                    index += 1;
                }
            }
        }
        // The files that are gone may have been in the way.
        if result.is_err() {
            result = write(files);
        }
    }
    result?;
    if long { Err(Error::EMSGSIZE) } else { Ok(()) }
}

fn write(files: &[u8]) -> Result<(), Error> {
    let mut result = Ok(());
    parse(files, |name, content| {
        if PREFIX.len() + name.len() > KEY {
            return;
        }
        let (first, rest) = content.split_at(content.len().min(storage::MAX_VALUE));
        let rest_key = key_for(REST, name);
        let saved = storage::set(&key_for(PREFIX, name), first).and_then(|()| {
            if rest.is_empty() {
                let _ = storage::del(&rest_key);
                Ok(())
            } else {
                storage::set(&rest_key, rest)
            }
        });
        result = result.and(saved);
    });
    result
}

const RECORD: usize = 8;
const KEY: usize = 64;

struct Key([u8; KEY], usize);

impl core::ops::Deref for Key {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0[..self.1]
    }
}

/// `prefix` then `name`, which must fit in `KEY` bytes together.
fn key_for(prefix: &[u8], name: &[u8]) -> Key {
    let mut key = [0; KEY];
    let length = prefix.len() + name.len();
    key[..prefix.len()].copy_from_slice(prefix);
    key[prefix.len()..length].copy_from_slice(name);
    Key(key, length)
}

fn parse(files: &[u8], mut file: impl FnMut(&[u8], &[u8])) -> bool {
    if files[..4] != MAGIC {
        return false;
    }
    let mut at = 4;
    while let Some(size) = files.get(at..at + 2) {
        let size = u16::from_le_bytes([size[0], size[1]]) as usize;
        if size == 0 {
            return true;
        }
        let Some(record) = files.get(at + 2..at + size) else {
            return false;
        };
        let Some(end) = record.iter().position(|&byte| byte == 0) else {
            return false;
        };
        if end > 0 {
            file(&record[..end], &record[end + 1..]);
        }
        at += size;
    }
    true
}
