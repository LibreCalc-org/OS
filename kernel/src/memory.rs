use core::{
    cell::{Cell, RefCell},
    ops::Range,
};
use cortex_m::{interrupt::Mutex, peripheral::MPU};
use librecalc_abi::Error;
use n0120_hardware::{
    AXI_SRAM, DTCM, EXTERNAL_FLASH_END, EXTERNAL_FLASH_START, ITCM, NWA_RAM, SRAM1_2,
};

struct Allocation {
    owner: u32,
    address: usize,
    capacity: usize,
    heap: bool,
}

pub const PAGE_SIZE: usize = n0120_hardware::APP_PAGE_SIZE as usize;
pub const PAGE_COUNT: usize = (n0120_hardware::AXI_SRAM_SIZE + n0120_hardware::DTCM_SIZE
    - n0120_hardware::KERNEL_DTCM_SIZE
    + n0120_hardware::SRAM1_2_SIZE
    + n0120_hardware::ITCM_SIZE / 2) as usize
    / PAGE_SIZE;
pub const APP_REGION_COUNT: usize = PAGE_COUNT / 8;

/// Below the RAM that Epsilon's apps are linked for (kernel/src/epsilon.rs).
pub const NWA_FS: Range<usize> = 0x2400_4000..0x2400_F000;
/// The RAM external apps are linked for: Epsilon's start as low as 0x240117b4.
pub const EXTERNAL_RAM: Range<usize> = 0x2401_1000..NWA_RAM.end as usize;

pub const APP_RAM: [Range<usize>; 4] = [
    AXI_SRAM.start as usize..AXI_SRAM.end as usize,
    DTCM.start as usize + n0120_hardware::KERNEL_DTCM_SIZE as usize..DTCM.end as usize,
    SRAM1_2.start as usize..SRAM1_2.end as usize,
    ITCM.start as usize + n0120_hardware::ITCM_SIZE as usize / 2..ITCM.end as usize,
];

struct Memory {
    allocations: [Option<Allocation>; PAGE_COUNT],
}

static MEMORY: Mutex<RefCell<Option<Memory>>> = Mutex::new(RefCell::new(None));
fn with_memory<R>(operation: impl FnOnce(&mut Memory) -> R) -> R {
    cortex_m::interrupt::free(|cs| {
        let mut memory = MEMORY.borrow(cs).borrow_mut();
        operation(memory.as_mut().expect("memory not initialized"))
    })
}

const XN: u32 = 1 << 28;
const READ_WRITE: u32 = 0b011 << 24;
const READ_ONLY: u32 = 0b110 << 24;
const WRITE_BACK: u32 = 0b001 << 19 | 1 << 17 | 1 << 16;
const WRITE_THROUGH: u32 = 1 << 17;
const fn size(bytes: u32) -> u32 {
    (bytes.trailing_zeros() - 1) << 1 | 1
}
const APP_REGION: u32 = READ_WRITE | XN | WRITE_BACK | (0xFF << 8) | size(32 * 1024);
const FLASH_REGION: u32 = 1;

pub fn init() {
    assert_eq!(
        APP_RAM.iter().map(|region| region.len()).sum::<usize>(),
        PAGE_SIZE * PAGE_COUNT,
        "memory regions must be exactly {} bytes",
        PAGE_SIZE * PAGE_COUNT
    );
    assert_eq!(app_regions().count(), APP_REGION_COUNT);

    for region in &APP_RAM {
        for address in region.clone().step_by(4) {
            unsafe { (address as *mut u32).write_volatile(address as u32) };
        }
        for address in region.clone().step_by(4) {
            let word = unsafe { (address as *const u32).read_volatile() };
            assert_eq!(word, address as u32, "RAM test failed at {address:#010x}");
        }
    }

    cortex_m::interrupt::free(|cs| {
        let mut memory = MEMORY.borrow(cs).borrow_mut();
        assert!(memory.is_none(), "memory already initialized");
        *memory = Some(Memory {
            allocations: core::array::from_fn(|_| None),
        });
    });

    let mpu = unsafe { &*MPU::PTR };
    assert_eq!(mpu._type.read() >> 8 & 0xFF, 16, "expected 16 MPU regions");
    cortex_m::asm::dsb();
    unsafe {
        mpu.ctrl.write(0);
        for number in 1..16 {
            mpu.rnr.write(number);
            mpu.rasr.write(0);
        }
        // Below the app regions, so that one of them can override it with a trap.
        mpu.rnr.write(FLASH_REGION);
        mpu.rbar.write(EXTERNAL_FLASH_START);
        mpu.rasr
            .write(READ_ONLY | WRITE_THROUGH | size(EXTERNAL_FLASH_END - EXTERNAL_FLASH_START));
        for (number, start) in (FLASH_REGION + 1..).zip(app_regions()) {
            mpu.rnr.write(number);
            mpu.rbar.write(start as u32);
            mpu.rasr.write(APP_REGION);
        }
        mpu.ctrl.write(5);
    }
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

pub fn app_regions() -> impl Iterator<Item = usize> {
    APP_RAM
        .iter()
        .flat_map(|region| region.clone().step_by(8 * PAGE_SIZE))
}

/// An address that must fault when the running app jumps to it.
static TRAP: Mutex<Cell<Option<u32>>> = Mutex::new(Cell::new(None));

pub fn set_trap(address: Option<u32>) {
    cortex_m::interrupt::free(|cs| TRAP.borrow(cs).set(address));
}

/// Gives the MPU `owner`'s pages, and sets the trap in a region the owner has no pages in.
pub fn map_pages(owner: u32) {
    let mut trap = cortex_m::interrupt::free(|cs| TRAP.borrow(cs).get());
    let mpu = unsafe { &*MPU::PTR };
    cortex_m::asm::dsb();
    with_memory(|memory| unsafe {
        mpu.ctrl.write(0);
        for (number, start) in (FLASH_REGION + 1..).zip(app_regions()) {
            let hidden = (0..8)
                .filter(|page| !owned(memory, owner, start + page * PAGE_SIZE))
                .fold(0, |mask, page| mask | 1 << page);
            mpu.rnr.write(number);
            match trap.filter(|_| hidden == 0xFF) {
                Some(address) => {
                    mpu.rbar.write(address & !31);
                    mpu.rasr.write(XN | size(32));
                    trap = None;
                }
                None => {
                    mpu.rbar.write(start as u32);
                    mpu.rasr.write(APP_REGION & !(0xFF << 8) | hidden << 8);
                }
            }
        }
        mpu.ctrl.write(5);
    });
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

pub fn owns(owner: u32, address: usize, length: usize) -> bool {
    let Some(end) = address.checked_add(length) else {
        return false;
    };
    with_memory(|memory| {
        (address & !(PAGE_SIZE - 1)..end)
            .step_by(PAGE_SIZE)
            .all(|page| owned(memory, owner, page))
    })
}

fn owned(memory: &Memory, owner: u32, page: usize) -> bool {
    memory.allocations.iter().flatten().any(|allocation| {
        allocation.owner == owner
            && (allocation.address..allocation.address + allocation.capacity).contains(&page)
    })
}

pub fn alloc_fs(owner: u32) -> Result<usize, Error> {
    alloc_at(owner, NWA_FS.clone())
}

pub fn alloc(owner: u32, size: usize, heap: bool) -> Result<usize, Error> {
    // Keeps the external apps' fixed RAM free while there is room elsewhere.
    alloc_outside(owner, size, heap, EXTERNAL_RAM)
        .or_else(|_| alloc_outside(owner, size, heap, 0..0))
}

fn alloc_outside(
    owner: u32,
    size: usize,
    heap: bool,
    excluded: Range<usize>,
) -> Result<usize, Error> {
    with_memory(|memory| {
        let capacity = capacity(size)?;
        let address = find(memory, capacity, &excluded)?;
        place(memory, owner, address..address + capacity, heap)
    })
}

/// Allocates a stack with memory below it that the owner cannot access, so an overflow faults
/// instead of overwriting the owner's other memory: the start of a region, which apps never
/// reach below, or else a guard page.
pub fn alloc_stack(owner: u32, size: usize, excluded: Range<usize>) -> Result<usize, Error> {
    with_memory(|memory| {
        let capacity = capacity(size)?;
        let at_start = APP_RAM
            .iter()
            .filter(|region| region.len() >= capacity)
            .map(|region| region.start)
            .find(|&start| {
                !(start < excluded.end && excluded.start < start + capacity)
                    && !overlaps(memory, start..start + capacity)
            });
        if let Some(start) = at_start {
            return place(memory, owner, start..start + capacity, false);
        }
        let guard = find(memory, PAGE_SIZE + capacity, &excluded)?;
        let stack = guard + PAGE_SIZE;
        place(memory, owner | GUARD, guard..stack, false)?;
        place(memory, owner, stack..stack + capacity, false)
            .inspect_err(|_| free_owned_by(memory, owner | GUARD))
    })
}

/// Marks the owner of a stack guard page.
const GUARD: u32 = 1 << 31;

fn capacity(size: usize) -> Result<usize, Error> {
    if size == 0 {
        return Err(Error::EINVAL);
    }
    let pages = size.div_ceil(PAGE_SIZE);
    if pages > PAGE_COUNT {
        return Err(Error::ENOMEM);
    }
    Ok(pages * PAGE_SIZE)
}

fn find(memory: &Memory, capacity: usize, excluded: &Range<usize>) -> Result<usize, Error> {
    // Keeps the external apps' file system free while there is room elsewhere.
    find_outside(memory, capacity, &[excluded, &NWA_FS])
        .or_else(|_| find_outside(memory, capacity, &[excluded]))
}

fn find_outside(
    memory: &Memory,
    capacity: usize,
    excluded: &[&Range<usize>],
) -> Result<usize, Error> {
    APP_RAM
        .iter()
        .filter(|region| region.len() >= capacity)
        .flat_map(|region| (region.start..=region.end - capacity).step_by(PAGE_SIZE))
        .filter(|&address| {
            excluded
                .iter()
                .all(|range| !(address < range.end && range.start < address + capacity))
        })
        .find(|&address| !overlaps(memory, address..address + capacity))
        .ok_or(Error::ENOMEM)
}

/// Allocates exactly `range`, which apps cannot free; `ENOMEM` when any of it is taken.
pub fn alloc_at(owner: u32, range: Range<usize>) -> Result<usize, Error> {
    with_memory(|memory| {
        let inside = APP_RAM
            .iter()
            .any(|region| region.start <= range.start && range.end <= region.end);
        if !inside || !range.start.is_multiple_of(PAGE_SIZE) || !range.end.is_multiple_of(PAGE_SIZE)
        {
            return Err(Error::EINVAL);
        }
        if overlaps(memory, range.clone()) {
            return Err(Error::ENOMEM);
        }
        place(memory, owner, range, false)
    })
}

fn overlaps(memory: &Memory, range: Range<usize>) -> bool {
    memory.allocations.iter().flatten().any(|allocation| {
        range.start < allocation.address + allocation.capacity && allocation.address < range.end
    })
}

fn place(memory: &mut Memory, owner: u32, range: Range<usize>, heap: bool) -> Result<usize, Error> {
    let slot = memory
        .allocations
        .iter()
        .position(|entry| entry.is_none())
        .ok_or(Error::ENOMEM)?;
    unsafe { core::ptr::write_bytes(range.start as *mut u8, 0, range.len()) };
    memory.allocations[slot] = Some(Allocation {
        owner,
        address: range.start,
        capacity: range.len(),
        heap,
    });
    Ok(range.start)
}

pub fn free(owner: u32, address: usize) -> Result<(), Error> {
    with_memory(|memory| {
        if address == 0 {
            return Err(Error::EINVAL);
        }

        let slot = memory
            .allocations
            .iter_mut()
            .find(|entry| {
                entry
                    .as_ref()
                    .is_some_and(|allocation| allocation.address == address)
            })
            .ok_or(Error::EINVAL)?;

        match slot {
            Some(allocation) if allocation.owner == owner && allocation.heap => {
                *slot = None;
                Ok(())
            }
            _ => Err(Error::EACCES),
        }
    })
}

pub fn free_by_owner(owner: u32) {
    with_memory(|memory| {
        free_owned_by(memory, owner);
        free_owned_by(memory, owner | GUARD);
    })
}

fn free_owned_by(memory: &mut Memory, owner: u32) {
    for slot in &mut memory.allocations {
        if slot
            .as_ref()
            .is_some_and(|allocation| allocation.owner == owner)
        {
            *slot = None;
        }
    }
}
