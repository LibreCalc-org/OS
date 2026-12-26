// SPDX-License-Identifier: GPL-3.0-only
//! Runs the external apps that an Epsilon in slot B installed, where it installed them. They are
//! linked for Epsilon's app RAM and call it with numbered SVCs, and draw text through a pointer
//! into its userland. Both are sent to the EADK runtime, which runs in the app (kernel/eadk).

use core::ops::Range;
use cortex_m_rt::ExceptionFrame;
use n0120_hardware::{AXI_SRAM, EXTERNAL_FLASH_END, NWA_SECTOR, SLOT_B_START};

use crate::memory;

const USERLAND: u32 = SLOT_B_START + 0x20000;
const USERLAND_MAGIC: u32 = 0xDEC0_EDFE;

pub struct Userland {
    pub version: [u8; 8],
    pub apps: Range<u32>,
    pub ram: Range<usize>,
    draw_string: u32,
}

/// `librecalc_epsilon_table` in kernel/eadk.
#[repr(C)]
struct Table {
    boot: u32,
    draw_string: u32,
    calls: [u32; 51],
}

unsafe extern "C" {
    static __epsilon_table: Table;
}

fn table() -> &'static Table {
    unsafe { &__epsilon_table }
}

pub fn userland() -> Option<Userland> {
    let words = unsafe { core::ptr::read_volatile(USERLAND as *const [u32; 15]) };
    if words[0] != USERLAND_MAGIC || words[11] != USERLAND_MAGIC {
        return None;
    }
    let mut version = [0; 8];
    version[..4].copy_from_slice(&words[1].to_le_bytes());
    version[4..].copy_from_slice(&words[2].to_le_bytes());
    let apps = words[5]..words[6];
    let ram = words[7] as usize & !(memory::PAGE_SIZE - 1)..words[8] as usize;
    let draw_string = words[14] & !1;
    let valid = USERLAND < apps.start
        && apps.start < apps.end
        && apps.end <= EXTERNAL_FLASH_END
        && apps.start.is_multiple_of(NWA_SECTOR)
        && memory::NWA_FS.end <= ram.start
        && ram.start < ram.end
        && ram.end <= AXI_SRAM.end as usize
        && ram.end.is_multiple_of(memory::PAGE_SIZE)
        && (USERLAND..apps.start).contains(&draw_string);
    valid.then_some(Userland {
        version,
        apps,
        ram,
        draw_string,
    })
}

/// The userland that installed the app at `address`, if one did.
pub fn userland_of(address: u32) -> Option<Userland> {
    userland().filter(|userland| userland.apps.contains(&address))
}

/// Where the app's calls into Epsilon's text drawing must fault, to be redirected.
pub fn trap(address: u32) -> Option<u32> {
    userland_of(address).map(|userland| userland.draw_string)
}

/// The registers a new process starts with: the PC, and in r12 where the runtime jumps to next.
pub fn start(entry: u32) -> (u32, u32) {
    (table().boot & !1, entry | 1)
}

/// Turns an Epsilon SVC into a jump to the runtime's function, with the same arguments.
pub fn system_call(frame: &mut ExceptionFrame) {
    let pc = frame.pc();
    let [number, opcode] = unsafe { core::ptr::read((pc - 2) as *const [u8; 2]) };
    let function = table().calls.get(usize::from(number)).copied();
    unsafe {
        match function {
            Some(function) if opcode == 0xDF && function != 0 => {
                frame.set_r12(pc | 1);
                frame.set_pc(function & !1);
            }
            _ => {
                frame.set_r0(0);
                frame.set_r1(0);
            }
        }
    }
}

/// Whether the fault was a call into Epsilon's text drawing, now redirected.
pub fn redirect(address: u32, frame: &mut ExceptionFrame) -> bool {
    let trapped = trap(address) == Some(frame.pc());
    if trapped {
        unsafe { frame.set_pc(table().draw_string & !1) };
    }
    trapped
}
