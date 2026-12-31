// SPDX-License-Identifier: GPL-3.0-only
//! For apps that Epsilon installed (kernel/src/epsilon.rs): the kernel enters these with the
//! app's arguments in place, and in r12 where to go back to.

use crate::{display, keyboard};

macro_rules! thunks {
    ($($thunk:ident => $function:path),*) => {$(
        #[unsafe(naked)]
        unsafe extern "C" fn $thunk() {
            core::arch::naked_asm!(
                "push {{r12, lr}}",
                "bl {function}",
                "pop {{r2, lr}}",
                "bx r2",
                function = sym $function,
            );
        }
    )*};
}

thunks! {
    brightness => crate::eadk_backlight_brightness,
    set_brightness => crate::eadk_backlight_set_brightness,
    pull_rect => display::eadk_display_pull_rect,
    push_rect => display::eadk_display_push_rect,
    push_rect_uniform => display::eadk_display_push_rect_uniform,
    wait_for_vblank => display::eadk_display_wait_for_vblank,
    event_get => keyboard::eadk_event_get,
    keyboard_scan => keyboard::eadk_keyboard_scan,
    random => crate::eadk_random,
    millis => crate::eadk_timing_millis,
    msleep => crate::eadk_timing_msleep,
    usleep => crate::eadk_timing_usleep
}

#[unsafe(naked)]
unsafe extern "C" fn boot() {
    core::arch::naked_asm!(
        "push {{r12, lr}}",
        "bl {init}",
        "pop {{r4, lr}}",
        "movs r0, #0",
        "movs r1, #0",
        "blx r4",
        "movs r0, #0",
        "bl {exit}",
        init = sym init,
        exit = sym exit,
    );
}

extern "C" fn init() {
    keyboard::init();
}

extern "C" fn exit(code: u32) -> ! {
    crate::exit(code)
}

type Function = Option<unsafe extern "C" fn()>;

#[repr(C)]
pub struct Table {
    boot: Function,
    draw_string: Function,
    calls: [Function; 51],
}

/// Indexed by Epsilon's SVC numbers.
const CALLS: [Function; 51] = {
    let mut calls: [Function; 51] = [None; 51];
    calls[1] = Some(brightness);
    calls[2] = Some(set_brightness);
    calls[18] = Some(pull_rect);
    calls[19] = Some(push_rect);
    calls[20] = Some(push_rect_uniform);
    calls[21] = Some(wait_for_vblank);
    calls[23] = Some(event_get);
    calls[34] = Some(keyboard_scan);
    calls[45] = Some(random);
    calls[48] = Some(millis);
    calls[49] = Some(msleep);
    calls[50] = Some(usleep);
    calls
};

#[unsafe(no_mangle)]
#[unsafe(link_section = ".epsilon_table")]
pub static librecalc_epsilon_table: Table = Table {
    boot: Some(boot),
    // Its arguments are a C function's, as Epsilon's is called directly.
    draw_string: Some(unsafe {
        core::mem::transmute::<*const (), unsafe extern "C" fn()>(
            display::eadk_display_draw_string as *const (),
        )
    }),
    calls: CALLS,
};
