// SPDX-License-Identifier: GPL-3.0-only
use core::ops::Range;

pub const INTERNAL_FLASH_START: u32 = 0x0800_0000;
pub const INTERNAL_FLASH_SIZE: u32 = 512 * 1024;
pub const INTERNAL_FLASH_END: u32 = INTERNAL_FLASH_START + INTERNAL_FLASH_SIZE;
pub const METADATA_START: u32 = 0x0807_FA00;
pub const TRAMPOLINE_START: u32 = 0x0807_FC00;

pub const EXTERNAL_FLASH_START: u32 = 0x9000_0000;
pub const EXTERNAL_FLASH_SIZE: u32 = 8 * 1024 * 1024;
pub const EXTERNAL_FLASH_END: u32 = EXTERNAL_FLASH_START + EXTERNAL_FLASH_SIZE;

pub const FIRMWARE_SLOT_SIZE: u32 = EXTERNAL_FLASH_SIZE / 2;
/// Epsilon keeps its persisting bytes in a slot's last 64 KiB, so its images end before them.
pub const SLOT_CAPACITY: u32 = FIRMWARE_SLOT_SIZE - 64 * 1024;
/// LibreCalc's key-value store, at the end of slot A (kernel/src/storage.rs).
pub const STORAGE_SIZE: u32 = 256 * 1024;
pub const STORAGE_START: u32 = EXTERNAL_FLASH_START + FIRMWARE_SLOT_SIZE - STORAGE_SIZE;
pub const EXAM_KEY: &[u8] = b"\x02exam";
pub const FIRMWARE_CAPACITY: u32 = STORAGE_START - EXTERNAL_FLASH_START;
pub const SLOT_B_START: u32 = EXTERNAL_FLASH_START + FIRMWARE_SLOT_SIZE;
/// External (NWA) apps start on 64 KiB flash sectors with this magic, in the space between the
/// firmware and storage, and in slot B when it holds no firmware.
pub const NWA_MAGIC: u32 = 0xDEC0_BEBA;
pub const NWA_SECTOR: u32 = 64 * 1024;
/// The RAM a running external app is linked for (tools/lcnwa.py), at the end of AXI SRAM, away
/// from the first-fit allocations of the apps under it.
pub const NWA_RAM: Range<u32> = AXI_SRAM_START + 128 * 1024..AXI_SRAM_START + AXI_SRAM_SIZE;
pub const FIRMWARE_HEADER_SIZE: u32 = 1024;
pub const VECTOR_TABLE_SIZE: u32 = 1024;

pub const ITCM_START: u32 = 0x0000_0000;
pub const ITCM_SIZE: u32 = 64 * 1024;
pub const ITCM: Range<u32> = ITCM_START..ITCM_START + ITCM_SIZE;
pub const DTCM_START: u32 = 0x2000_0000;
pub const DTCM_SIZE: u32 = 128 * 1024;
pub const DTCM: Range<u32> = DTCM_START..DTCM_START + DTCM_SIZE;
pub const AXI_SRAM_START: u32 = 0x2400_0000;
pub const AXI_SRAM_SIZE: u32 = 320 * 1024;
pub const AXI_SRAM: Range<u32> = AXI_SRAM_START..AXI_SRAM_START + AXI_SRAM_SIZE;
pub const SRAM1_2_START: u32 = 0x3000_0000;
pub const SRAM1_2_SIZE: u32 = 32 * 1024;
pub const SRAM1_2: Range<u32> = SRAM1_2_START..SRAM1_2_START + SRAM1_2_SIZE;
pub const KERNEL_DTCM_SIZE: u32 = 64 * 1024;
pub const APP_PAGE_SIZE: u32 = 4 * 1024;
pub const HWID: u32 = 0x1FF1_E800;
