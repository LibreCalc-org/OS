// SPDX-License-Identifier: GPL-3.0-only
//! The entry points behind lib.rs's `library!`: Calcul's syntax in, Eigenmath, Calcul's
//! notation out.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use librecalc_math::{AngleMode, MathErr};

use crate::syntax::from_eigenmath;
use crate::{factor, limit, syntax};

#[cfg(target_os = "none")]
unsafe extern "C" {
    /// vendor/eigenmath/port.c
    fn eigenmath_eval(
        input: *mut u8,
        out: *mut u8,
        out_size: usize,
        stack: *mut u8,
        stack_size: usize,
        out_length: *mut usize,
    ) -> i32;
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

static ANGLE: AtomicU8 = AtomicU8::new(AngleMode::Rad as u8);

/// Sets how `eval` reads trigonometric functions. Eigenmath itself only knows radians.
pub fn set_angle_mode(angle: AngleMode) {
    ANGLE.store(angle as u8, Ordering::Relaxed);
}

#[cfg(target_os = "none")]
const PORT_OK: i32 = 0;
#[cfg(target_os = "none")]
const PORT_OUT_OF_MEMORY: i32 = 2;
#[cfg(target_os = "none")]
const PORT_TOO_LONG: i32 = 3;
#[cfg(target_os = "none")]
const PORT_INTERRUPTED: i32 = 4;

/// Eigenmath recurses deeply, so it runs on its own stack instead of the app's 32 KiB.
#[cfg(target_os = "none")]
const STACK_SIZE: usize = 40 * 1024;
#[cfg(target_os = "none")]
static STACK: core::sync::atomic::AtomicPtr<u8> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

#[cfg(target_os = "none")]
/// Runs Eigenmath code, returning what it printed.
pub(crate) fn run(code: &str) -> Result<String, MathErr> {
    if INTERRUPTED.load(Ordering::Relaxed) {
        return Err(MathErr::Interrupted);
    }
    let mut stack = STACK.load(Ordering::Relaxed);
    if stack.is_null() {
        stack =
            librecalc_abi::alloc(STACK_SIZE as u32).map_err(|_| MathErr::OutOfMemory)? as *mut u8;
        STACK.store(stack, Ordering::Relaxed);
    }
    let mut input: alloc::vec::Vec<u8> = code.bytes().chain([0]).collect();
    let mut out = alloc::vec![0u8; 2048];
    let mut length = 0;
    let status = unsafe {
        eigenmath_eval(
            input.as_mut_ptr(),
            out.as_mut_ptr(),
            out.len(),
            stack,
            STACK_SIZE,
            &mut length,
        )
    };
    let text = String::from_utf8_lossy(&out[..length]).into_owned();
    match status {
        PORT_OK => Ok(text),
        PORT_OUT_OF_MEMORY => Err(MathErr::OutOfMemory),
        PORT_TOO_LONG => Err(MathErr::Overflow),
        PORT_INTERRUPTED => {
            INTERRUPTED.store(true, Ordering::Relaxed);
            Err(MathErr::Interrupted)
        }
        _ => Err(error_kind(&text)),
    }
}

/// On the host, Eigenmath's C isn't built (port.c is ARM-only): every evaluation fails, so
/// that host tests stick to the Rust parts.
#[cfg(not(target_os = "none"))]
pub(crate) fn run(_code: &str) -> Result<String, MathErr> {
    Err(MathErr::DomainError)
}

/// Eigenmath stops with a message: keep its gist.
#[cfg(target_os = "none")]
fn error_kind(message: &str) -> MathErr {
    let has = |words: &[&str]| words.iter().any(|word| message.contains(word));
    if has(&["memory", "symbol table full"]) {
        MathErr::OutOfMemory
    } else if has(&["depth", "overflow"]) {
        MathErr::Overflow
    } else if has(&["matrix", "dimension", "tensor", "rank", "index"]) {
        MathErr::DimensionMismatch
    } else if has(&["arguments"]) {
        MathErr::InvalidArgCount
    } else if has(&["syntax", "expected", "symbol error"]) {
        MathErr::Syntax
    } else {
        MathErr::DomainError
    }
}

fn angle() -> AngleMode {
    match ANGLE.load(Ordering::Relaxed) {
        1 => AngleMode::Deg,
        2 => AngleMode::Grad,
        _ => AngleMode::Rad,
    }
}

/// Evaluates `input`, written in Calcul's syntax, and writes the exact result in Calcul's
/// notation to `out`.
pub fn eval(input: &str, out: &mut [u8]) -> Result<usize, MathErr> {
    INTERRUPTED.store(false, Ordering::Relaxed);
    let angle = angle();
    let result = if let Some(factors) = syntax::factor_integer(input) {
        factors
    } else if let Some((polynomial, x)) = syntax::factor_call(input)? {
        factor_polynomial(&polynomial, &x)?
    } else if let Some(limit) = syntax::limit_call(input, angle)? {
        limit::evaluate(&limit, angle)?
    } else {
        let request = syntax::to_eigenmath(input, angle)?;
        let mut result = Err(MathErr::DomainError); // nothing to show: solve() found no root
        for attempt in core::iter::once(request.expression).chain(request.fallbacks) {
            match run(&attempt) {
                Ok(text) if text.is_empty() => {}
                Ok(text) => {
                    result = Ok(text);
                    break;
                }
                Err(err) => result = Err(err),
            }
        }
        let mut result = result?;
        // Eigenmath answers in radians: `sin(1/18 pi)` is shown, and read again, as sin(10).
        let per_turn = match angle {
            AngleMode::Rad => None,
            AngleMode::Deg => Some(180),
            AngleMode::Grad => Some(200),
        };
        if let Some(text) = per_turn.and_then(|per_turn| syntax::in_angle_unit(&result, per_turn))
            && let Ok(text) = run(&text)
        {
            result = text;
        }
        if !request.unknowns.is_empty() {
            syntax::from_eigenmath_system(&result, &request.unknowns)?
        } else if request.list {
            syntax::from_eigenmath_list(&result)
        } else {
            from_eigenmath(&result)
        }
    };
    let bytes = result.as_bytes();
    if bytes.len() > out.len() {
        return Err(MathErr::Overflow);
    }
    out[..bytes.len()].copy_from_slice(bytes);
    Ok(bytes.len())
}

/// factor(p, x) for a polynomial `p` (Eigenmath's syntax) with rational coefficients.
fn factor_polynomial(polynomial: &str, x: &str) -> Result<String, MathErr> {
    let coefficients = run(&factor::coefficients_script(polynomial, x))?;
    let mut coefficients = factor::parse_ratios(&coefficients).ok_or(MathErr::DomainError)?; // not rational
    // The last one is the derivative of order MAX_DEGREE + 1: not 0 if the degree is higher,
    // or p isn't a polynomial.
    if coefficients.pop() != Some((0, 1)) {
        return Err(MathErr::DomainError);
    }
    let roots = factor::parse_ratios(&run(&alloc::format!("roots(lcfactor,{x})"))?)
        .ok_or(MathErr::DomainError)?;
    factor::factor(&coefficients, &roots, x).ok_or(MathErr::Overflow)
}

/// Stores `value` (Calcul's syntax, a result of `eval` for example) in the variable `name`,
/// for later evaluations.
pub fn assign(name: &str, value: &str) -> Result<(), MathErr> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(MathErr::Syntax);
    }
    // Results are written in the angle unit: sin(10) in degrees.
    let value = syntax::to_eigenmath(value, angle())?.expression;
    run(&alloc::format!("{name} = ({value})")).map(drop)
}
