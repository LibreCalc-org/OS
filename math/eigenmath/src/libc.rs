// SPDX-License-Identifier: GPL-3.0-only
//! The parts of the C library that Eigenmath needs and that neither port.c nor Rust's
//! compiler_builtins (memcpy, memset, strlen and most of math.h) provide.

use alloc::alloc::{alloc, dealloc};
use alloc::string::String;
use core::alloc::Layout;
use core::ffi::{CStr, c_char};
use core::fmt::Write;
use core::ptr::null_mut;
use librecalc_numeric::{Float, parse_float};

/// malloc() keeps the size in front of each block, because dealloc() needs the layout. The word
/// after the size is unused, except by port.c for its list of bignums.
const HEADER: usize = 8;

fn layout(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(HEADER)?, 8).ok()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn malloc(size: usize) -> *mut u8 {
    let Some(layout) = layout(size) else {
        return null_mut();
    };
    unsafe {
        let block = alloc(layout);
        if block.is_null() {
            return block;
        }
        block.cast::<usize>().write(size);
        block.add(HEADER)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn free(pointer: *mut u8) {
    if pointer.is_null() {
        return;
    }
    unsafe {
        let block = pointer.sub(HEADER);
        let size = block.cast::<usize>().read();
        dealloc(block, layout(size).unwrap());
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn realloc(pointer: *mut u8, size: usize) -> *mut u8 {
    unsafe {
        let new = malloc(size);
        if !pointer.is_null() && !new.is_null() {
            let old = pointer.sub(HEADER).cast::<usize>().read();
            core::ptr::copy_nonoverlapping(pointer, new, old.min(size));
            free(pointer);
        }
        new
    }
}

#[unsafe(no_mangle)]
extern "C" fn atanh(x: f64) -> f64 {
    libm::atanh(x)
}

#[unsafe(no_mangle)]
extern "C" fn lgamma(x: f64) -> f64 {
    libm::lgamma(x)
}

#[unsafe(no_mangle)]
extern "C" fn scalbn(x: f64, n: i32) -> f64 {
    libm::scalbn(x, n)
}

/// Parses the longest decimal number at the start of `s`, like C's atof().
#[unsafe(no_mangle)]
unsafe extern "C" fn atof(s: *const c_char) -> f64 {
    let bytes = unsafe { CStr::from_ptr(s) }.to_bytes();
    let digits = |from: usize| {
        from + bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let start = bytes.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let mut end = digits(start + usize::from(matches!(bytes.get(start), Some(b'+' | b'-'))));
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        if exponent > end + 1 + sign {
            end = exponent;
        }
    }
    core::str::from_utf8(&bytes[start..end])
        .ok()
        .and_then(|number| parse_float(number).ok())
        .unwrap_or(0.0)
}

/// printf("%g"): 6 significant digits, trailing zeros removed, exponent when it is
/// below -4 or at least 6.
pub fn format_g(value: f64, out: &mut String) {
    if value.is_nan() {
        out.push_str("nan");
        return;
    }
    if value.is_infinite() {
        out.push_str(if value < 0.0 { "-inf" } else { "inf" });
        return;
    }
    let mut scientific = String::new();
    let _ = write!(scientific, "{:.5e}", Float(value));
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let start = out.len();
    if (-4..6).contains(&exponent) {
        let _ = write!(out, "{:.*}", (5 - exponent) as usize, Float(value));
        trim_fraction(out, start);
    } else {
        out.push_str(mantissa);
        trim_fraction(out, start);
        let _ = write!(
            out,
            "e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    }
}

fn trim_fraction(out: &mut String, start: usize) {
    if out[start..].contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn port_format_g(value: f64, out: *mut u8, size: usize) -> usize {
    let mut text = String::new();
    format_g(value, &mut text);
    let length = text.len().min(size - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), out, length);
        out.add(length).write(0);
    }
    length
}
