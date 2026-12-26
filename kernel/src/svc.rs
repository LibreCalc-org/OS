// SPDX-License-Identifier: GPL-3.0-only

use cortex_m::register::control::{self, Npriv};
use cortex_m_rt::ExceptionFrame;
use librecalc_abi::Error;
use n0120_hardware::{EXTERNAL_FLASH_END, EXTERNAL_FLASH_START, Rect};

use crate::{memory, process};

#[unsafe(naked)]
#[unsafe(export_name = "SVCall")]
unsafe extern "C" fn svc_entry() {
    core::arch::naked_asm!(
        "tst lr, #4",
        "bne 1f",
        "mrs r0, MSP",
        "mov r1, lr",
        "bl {kernel_call}",
        "bx r0",
        "1:",
        "mrs r0, PSP",
        "mov r1, lr",
        "push {{r0, lr}}",
        "bl {app_stack}",
        "pop {{r1, lr}}",
        "cbnz r0, 2f",
        "mov r0, r1",
        "tst lr, #0x10",
        "it eq",
        "vstmdbeq r0!, {{s16-s31}}",
        "stmdb r0!, {{r4-r11, lr}}",
        "msr PSP, r0",
        "bl {app_call}",
        "2:",
        "ldmia r0!, {{r4-r11, lr}}",
        "tst lr, #0x10",
        "it eq",
        "vldmiaeq r0!, {{s16-s31}}",
        "msr PSP, r0",
        "bx lr",
        kernel_call = sym kernel_call,
        app_call = sym app_call,
        app_stack = sym app_stack,
    );
}

extern "C" fn kernel_call(frame: &mut ExceptionFrame, exc_return: u32) -> u32 {
    let Some(stack_ptr) = call(frame, 0) else {
        return exc_return;
    };
    unsafe {
        cortex_m::register::psp::write(stack_ptr as u32 + 36);
        let mut control = control::read();
        control.set_npriv(Npriv::Unprivileged);
        control::write(control);
    }
    0xFFFF_FFFD
}

/// Returns 0 when the app owns the memory below `psp` that the entry pushes its registers to;
/// otherwise ends the app and returns the stack pointer of the next one.
extern "C" fn app_stack(psp: usize, exc_return: u32) -> usize {
    let length = if exc_return & 0x10 == 0 { 36 + 64 } else { 36 };
    let (owner, _) = process::current().expect("app SVC without a process");
    match psp.checked_sub(length) {
        Some(start) if memory::owns(owner, start, length) => 0,
        _ => process::exit(owner, Err(Error::EFAULT)),
    }
}

extern "C" fn app_call(stack_ptr: usize) -> usize {
    let frame = unsafe { &mut *process::frame(stack_ptr).cast::<ExceptionFrame>() };
    let (owner, process) = process::current().expect("app SVC without a process");
    // LibreCalc's own calls are `svc 0`; Epsilon's apps make numbered ones.
    if crate::epsilon::userland_of(process.app.address()).is_some() {
        let number = unsafe { ((frame.pc() - 2) as *const u8).read() };
        if number != 0 {
            crate::epsilon::system_call(frame);
            return stack_ptr;
        }
    }
    call(frame, owner).unwrap_or(stack_ptr)
}

fn call(frame: &mut ExceptionFrame, owner: u32) -> Option<usize> {
    let mut next = None;
    let result = librecalc_abi::syscall_definitions!(
        kernel_dispatch,
        owner,
        &mut next,
        |address, length, write| {
            let in_flash = address >= EXTERNAL_FLASH_START
                && address
                    .checked_add(length)
                    .is_some_and(|end| end <= EXTERNAL_FLASH_END);
            if owner == 0
                || memory::owns(owner, address as usize, length as usize)
                || !write && in_flash
            {
                Ok(())
            } else {
                Err(Error::EFAULT)
            }
        },
        frame.r12(),
        [frame.r0(), frame.r1(), frame.r2(), frame.r3()]
    );
    if next.is_some() {
        return next;
    }
    let (status, value) = match result {
        Ok(value) => (0, value),
        Err(error) => (error.code(), 0),
    };
    unsafe {
        frame.set_r0(status as u32);
        frame.set_r1(value as u32);
        frame.set_r2((value >> 32) as u32);
    }
    None
}

fn copy<'a>(text: &str, buffer: &'a mut [u8]) -> Result<&'a str, Error> {
    let target = buffer.get_mut(..text.len()).ok_or(Error::EMSGSIZE)?;
    target.copy_from_slice(text.as_bytes());
    core::str::from_utf8(target).map_err(|_| Error::EABI)
}
