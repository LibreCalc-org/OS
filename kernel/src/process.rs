// SPDX-License-Identifier: GPL-3.0-only
use core::cell::RefCell;
use cortex_m::{
    interrupt::Mutex,
    peripheral::{DCB, FPU, SCB, SYST},
};
use cortex_m_rt::ExceptionFrame;
use librecalc_abi::{AppHeader, Error, ExternalAppHeader, app::APP_MAGIC};
use n0120_hardware::NWA_RAM;

use crate::{
    epsilon_storage,
    memory::{self, PAGE_SIZE},
};

const STACK_SIZE: usize = 32 * 1024;
const MAX_PROCESSES: usize = 8;
pub const GLOBALS: usize = memory::APP_RAM[0].start;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Running,
    Paused,
}

#[derive(Clone, Copy)]
pub enum App {
    Native(&'static AppHeader),
    External(&'static ExternalAppHeader),
}

impl App {
    pub fn address(self) -> u32 {
        match self {
            App::Native(app) => app.address(),
            App::External(app) => app.address(),
        }
    }

    fn entry(self) -> u32 {
        match self {
            App::Native(app) => app.address() + app.entry,
            App::External(app) => app.address() + app.entry,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Process {
    pub app: App,
    pub state: State,
    pub stack_ptr: usize,
    pub parent: Option<u32>,
    pub globals: usize,
    pub files: usize,
}

type Processes = [Option<Process>; MAX_PROCESSES];

static PROCESSES: Mutex<RefCell<Processes>> = Mutex::new(RefCell::new([None; MAX_PROCESSES]));

/// Whether a running or paused process runs the app at `address`.
pub fn uses(address: u32) -> bool {
    cortex_m::interrupt::free(|cs| {
        let processes = PROCESSES.borrow(cs).borrow();
        processes
            .iter()
            .flatten()
            .any(|process| process.app.address() == address)
    })
}

/// Whether `owner` is the boot app (Home), which alone may install and delete external apps.
pub fn is_boot_app(owner: u32) -> bool {
    cortex_m::interrupt::free(|cs| {
        let processes = PROCESSES.borrow(cs).borrow();
        let process = owner
            .checked_sub(1)
            .and_then(|slot| processes.get(slot as usize)?.as_ref());
        process.is_some_and(|process| process.app.address() == &raw const __boot_app as u32)
    })
}

pub fn current() -> Option<(u32, Process)> {
    cortex_m::interrupt::free(|cs| {
        let processes = PROCESSES.borrow(cs).borrow();
        let mut entries = (1..).zip(processes.iter());
        entries.find_map(|(id, entry)| Some((id, entry.filter(|p| p.state == State::Running)?)))
    })
}

unsafe extern "C" {
    static __boot_app: u8;
    static __apps_start: u8;
    static __apps_end: u8;
}

/// Built-in apps sit on a 32-byte boundary, the Cortex-M7 instruction cache line.
const APP_ALIGN: u32 = 32;

fn app_flash() -> core::ops::Range<u32> {
    (&raw const __apps_start as u32)..(&raw const __apps_end as u32)
}

pub fn init() {
    unsafe {
        (*SCB::PTR).shcsr.modify(|value| value | 0b111 << 16);
        (*SCB::PTR).shpr[7].write(0xF0);
        (*FPU::PTR).fpccr.modify(|value| value & !(1 << 30));
        // SysTick, ten times a second on the CPU clock / 8, at SVCall's priority: see `tick_entry`.
        (*SCB::PTR).shpr[11].write(0xF0);
        (*SYST::PTR).rvr.write(n0120_hardware::FAST_CPU_MHZ * 1_000_000 / 8 / 10);
        (*SYST::PTR).cvr.write(0);
        (*SYST::PTR).csr.write(0b011);
        // MON_EN: without a debugger, BKPT goes to DebugMonitor (an app fault), not HardFault.
        (*DCB::PTR).demcr.modify(|value| value | 1 << 16);
    }
}
pub fn app_at(address: u32) -> Option<App> {
    native_at(address)
        .map(App::Native)
        .or_else(|| crate::external_apps::find(address).map(App::External))
}

fn native_at(address: u32) -> Option<&'static AppHeader> {
    let region = app_flash();
    let fits = region.contains(&address)
        && address.is_multiple_of(APP_ALIGN)
        && region.end - address >= core::mem::size_of::<AppHeader>() as u32;
    let app = fits.then(|| unsafe { &*(address as *const AppHeader) })?;
    let valid = app.magic == APP_MAGIC
        && app.magic_end == APP_MAGIC
        && app.schema == 2
        && app.size >= core::mem::size_of::<AppHeader>() as u32
        && app.entry < app.size
        && app.name < app.size;
    (valid && app.size <= region.end - address).then_some(app)
}

pub fn apps(headers: &mut [u32]) -> u32 {
    let mut count = 0;
    let region = app_flash();
    let mut address = region.start;
    while address < region.end {
        let Some(app) = native_at(address) else {
            break;
        };
        if let Some(header) = headers.get_mut(count) {
            *header = app.address();
        }
        count += 1;
        address = (address + app.size).next_multiple_of(APP_ALIGN);
    }
    count as u32
}

pub fn launch(owner: u32, app: App) -> Result<usize, Error> {
    cortex_m::interrupt::free(|cs| {
        let processes = &mut *PROCESSES.borrow(cs).borrow_mut();
        let paused = processes.iter().position(|entry| {
            entry.is_some_and(|p| p.state == State::Paused && p.app.address() == app.address())
        });
        if paused.is_some_and(|slot| descends_from(processes, owner, slot as u32 + 1)) {
            return Err(Error::EBUSY);
        }
        save(processes, owner)?;

        let (id, next) = match paused {
            Some(slot) => (slot as u32 + 1, Ok(())),
            None => match create(processes, app, Some(owner)) {
                Ok(stack_ptr) => return Ok(stack_ptr),
                Err(error) => (owner, Err(error)),
            },
        };
        let process = processes[id as usize - 1].as_mut().unwrap();
        if id != owner {
            process.parent = Some(owner);
        }
        let stack_ptr = restore(process, id, Ok(0));
        next.map(|_| stack_ptr)
    })
}

fn descends_from(processes: &Processes, mut id: u32, ancestor: u32) -> bool {
    for _ in 0..MAX_PROCESSES {
        match paused_parent(processes, id) {
            Some(parent) if parent == ancestor => return true,
            Some(parent) => id = parent,
            None => return false,
        }
    }
    true
}

/// The parent of `id`, if it still waits paused in its slot.
fn paused_parent(processes: &Processes, id: u32) -> Option<u32> {
    let parent = processes
        .get(id.checked_sub(1)? as usize)?
        .as_ref()?
        .parent?;
    let slot = processes.get(parent.checked_sub(1)? as usize)?.as_ref()?;
    (slot.state == State::Paused).then_some(parent)
}

pub fn save_files(owner: u32, forced: bool) -> Result<(), Error> {
    let files = cortex_m::interrupt::free(|cs| {
        let processes = PROCESSES.borrow(cs).borrow();
        owner
            .checked_sub(1)
            .and_then(|slot| processes[slot as usize])
            .map_or(0, |p| p.files)
    });
    match files {
        0 => Ok(()),
        files => crate::epsilon_storage::save(files, forced),
    }
}

pub fn exit(owner: u32, result: Result<u32, Error>) -> usize {
    let saved = save_files(owner, result.is_err());
    let result = result.and_then(|code| saved.map(|()| code));
    crate::power::app_closed();
    crate::led::set(0);
    cortex_m::interrupt::free(|cs| {
        let processes = &mut *PROCESSES.borrow(cs).borrow_mut();
        let mut parent = None;
        if let Some(slot) = owner.checked_sub(1) {
            crate::usb::release(owner);
            parent = paused_parent(processes, owner);
            processes[slot as usize] = None;
            memory::free_by_owner(owner);
        }
        let Some(id) = parent else {
            let boot = app_at(&raw const __boot_app as u32).expect("invalid boot app");
            return create(processes, boot, None).expect("app RAM unavailable");
        };

        let process = processes[id as usize - 1].as_mut().unwrap();
        restore(process, id, result)
    })
}

pub fn pause(owner: u32) -> Result<usize, Error> {
    cortex_m::interrupt::free(|cs| {
        let processes = &mut *PROCESSES.borrow(cs).borrow_mut();
        let Some(id) = paused_parent(processes, owner) else {
            return Err(Error::ENOENT);
        };

        save(processes, owner)?;

        let process = processes[id as usize - 1].as_mut().unwrap();
        Ok(restore(process, id, Ok(0)))
    })
}

fn save(processes: &mut Processes, owner: u32) -> Result<(), Error> {
    let globals = memory::alloc(owner, PAGE_SIZE, true)?;
    unsafe { core::ptr::copy_nonoverlapping(GLOBALS as *const u8, globals as *mut u8, PAGE_SIZE) };
    memory::free(owner, GLOBALS)?;
    let stack_ptr = cortex_m::register::psp::read() as usize;
    let me = processes[owner as usize - 1].as_mut().unwrap();
    *me = Process {
        state: State::Paused,
        stack_ptr,
        globals,
        ..*me
    };
    crate::usb::release(owner);
    Ok(())
}

fn restore(process: &mut Process, id: u32, result: Result<u32, Error>) -> usize {
    take_globals(id).expect("no room to restore");
    let globals = process.globals as *const u8;
    unsafe { core::ptr::copy_nonoverlapping(globals, GLOBALS as *mut u8, PAGE_SIZE) };
    let _ = memory::free(id, process.globals);
    (process.state, process.globals) = (State::Running, 0);
    memory::set_trap(crate::epsilon::trap(process.app.address()));
    memory::map_pages(id);
    let (status, value) = match result {
        Ok(code) => (0, code),
        Err(error) => (error.code() as u32, 0),
    };
    let registers = frame(process.stack_ptr);
    unsafe {
        registers.write(status);
        registers.add(1).write(value);
        registers.add(2).write(0);
    }
    process.stack_ptr
}

fn create(processes: &mut Processes, app: App, parent: Option<u32>) -> Result<usize, Error> {
    let slot = processes
        .iter()
        .position(Option::is_none)
        .ok_or(Error::EBUSY)?;
    let id = slot as u32 + 1;
    if let App::Native(native) = app
        && native.ram_size as usize > PAGE_SIZE
    {
        return Err(Error::ENOMEM);
    }
    take_globals(id)?;
    let (stack, files) = match app {
        App::Native(_) => {
            let external = memory::EXTERNAL_RAM;
            let stack = memory::alloc_stack(id, STACK_SIZE, external)
                .or_else(|_| memory::alloc_stack(id, STACK_SIZE, 0..0));
            (stack, Ok(0))
        }
        App::External(external) => {
            let ram = crate::epsilon::userland_of(external.address())
                .map_or(NWA_RAM.start as usize..NWA_RAM.end as usize, |userland| {
                    userland.ram
                });
            let files = memory::alloc_at(id, ram.clone()).and_then(|_| {
                epsilon_storage::prepare(id, crate::external_apps::region(external), ram)
            });
            let excluded = epsilon_storage::N0110_RAM;
            (memory::alloc_stack(id, STACK_SIZE, excluded), files)
        }
    };
    let (stack, files) = stack
        .and_then(|stack| Ok((stack, files?)))
        .inspect_err(|_| memory::free_by_owner(id))?;
    let stack_ptr = stack + STACK_SIZE - 32 - 36;
    let registers = stack_ptr as *mut u32;
    unsafe {
        registers.add(8).write(0xFFFF_FFFD); // EXC_RETURN: thread mode, its own stack
        let (pc, r12) = match crate::epsilon::userland_of(app.address()) {
            Some(_) => crate::epsilon::start(app.entry()),
            None => (app.entry() & !1, 0),
        };
        registers.add(9 + 4).write(r12);
        registers.add(9 + 6).write(pc);
        registers.add(9 + 7).write(1 << 24); // xPSR: Thumb
    }
    processes[slot] = Some(Process {
        app,
        state: State::Running,
        stack_ptr,
        parent,
        globals: 0,
        files,
    });
    memory::set_trap(crate::epsilon::trap(app.address()));
    memory::map_pages(id);
    Ok(stack_ptr)
}

fn take_globals(id: u32) -> Result<(), Error> {
    let page = memory::alloc(id, PAGE_SIZE, true)?;
    assert_eq!(page, GLOBALS, "globals page was not free");
    Ok(())
}

pub fn frame(stack_ptr: usize) -> *mut u32 {
    let registers = stack_ptr as *mut u32;
    let fp = unsafe { registers.add(8).read() } & 0x10 == 0;
    unsafe { registers.add(if fp { 25 } else { 9 }) }
}

#[unsafe(naked)]
#[unsafe(export_name = "MemoryManagement")]
unsafe extern "C" fn fault_entry() {
    core::arch::naked_asm!(
        "and r0, lr, #0xC",
        "cmp r0, #0xC",
        "bne {kernel}",
        "push {{r0, lr}}",
        "bl {fault}",
        "pop {{r1, lr}}",
        "cbz r0, 1f",
        // Continue the app that gets the screen, like svc.rs after a switch.
        "ldmia r0!, {{r4-r11, lr}}",
        "tst lr, #0x10",
        "it eq",
        "vldmiaeq r0!, {{s16-s31}}",
        "msr PSP, r0",
        "1:",
        "bx lr",
        ".global BusFault",
        ".thumb_set BusFault, MemoryManagement",
        ".global UsageFault",
        ".thumb_set UsageFault, MemoryManagement",
        ".global DebugMonitor",
        ".thumb_set DebugMonitor, MemoryManagement",
        kernel = sym HardFault,
        fault = sym fault,
    );
}

unsafe extern "C" {
    fn HardFault();
}

/// Closes the running app when SHIFT, ALPHA and HOME are pressed, even one that never waits for
/// keys. It never interrupts the kernel, which runs at the same priority.
#[unsafe(naked)]
#[unsafe(export_name = "SysTick")]
unsafe extern "C" fn tick_entry() {
    core::arch::naked_asm!(
        "and r0, lr, #0xC",
        "cmp r0, #0xC",
        "it ne",
        "bxne lr",
        "push {{r0, lr}}",
        "bl {tick}",
        "pop {{r1, lr}}",
        "cbz r0, 1f",
        // Continue the app that gets the screen, like `fault_entry`.
        "ldmia r0!, {{r4-r11, lr}}",
        "tst lr, #0x10",
        "it eq",
        "vldmiaeq r0!, {{s16-s31}}",
        "msr PSP, r0",
        "1:",
        "bx lr",
        tick = sym tick,
    );
}

extern "C" fn tick() -> usize {
    // An app that doesn't wait for keys never gets to the check there.
    crate::power::check_battery();
    crate::power::close_in_time(current().map_or(0, |(id, _)| id));
    match crate::keyboard::force_close_pressed() {
        true => current().map_or(0, |(id, _)| exit(id, Err(Error::EINTR))),
        false => 0,
    }
}

/// Returns 0 to go on with the app, and otherwise the stack pointer of the next one.
extern "C" fn fault() -> usize {
    let scb = unsafe { &*SCB::PTR };
    let cfsr = scb.cfsr.read();
    unsafe { scb.cfsr.write(cfsr) };
    let (id, process) = current().expect("app fault without a process");
    if draws_text(id, process.app.address(), cfsr) {
        return 0;
    }
    // An SVC whose registers didn't fit on the stack must not run for the next app.
    unsafe { scb.shcsr.modify(|bits| bits & !(1 << 15)) };
    // DFSR, which a BKPT sets.
    unsafe { (0xE000_ED30 as *mut u32).write_volatile(u32::MAX) };
    exit(id, Err(Error::EFAULT))
}

/// Whether the fault was an Epsilon app's call to draw text (kernel/src/epsilon.rs).
fn draws_text(owner: u32, app: u32, cfsr: u32) -> bool {
    const INSTRUCTION_ACCESS: u32 = 1;
    let psp = cortex_m::register::psp::read() as usize;
    cfsr == INSTRUCTION_ACCESS
        && memory::owns(owner, psp, size_of::<ExceptionFrame>())
        && crate::epsilon::redirect(app, unsafe { &mut *(psp as *mut ExceptionFrame) })
}
