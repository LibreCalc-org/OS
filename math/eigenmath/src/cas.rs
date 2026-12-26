// SPDX-License-Identifier: GPL-3.0-only
//! The entry points behind lib.rs's `library!`: Calcul's syntax in, Eigenmath, Calcul's
//! notation out.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use librecalc_math::{AngleMode, MathErr};
use librecalc_numeric::{Names, parse, solve};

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
    #[cfg(target_os = "none")]
    let result = if librecalc_abi::exam_mode().is_ok_and(|exam| exam != 0) {
        evaluate_in_exam(input)
    } else {
        evaluate(input, angle())
    };
    #[cfg(not(target_os = "none"))]
    let result = evaluate(input, angle());
    if INTERRUPTED.swap(false, Ordering::Relaxed) {
        return Err(MathErr::Interrupted);
    }
    let result = result?;
    let bytes = result.as_bytes();
    if bytes.len() > out.len() {
        return Err(MathErr::Overflow);
    }
    out[..bytes.len()].copy_from_slice(bytes);
    Ok(bytes.len())
}

#[cfg(target_os = "none")]
fn evaluate_in_exam(input: &str) -> Result<String, MathErr> {
    let assigned = |name: &str| run(name).is_ok_and(|value| value != name);
    let result = match syntax::numeric_only(input, &assigned) {
        Some(true) => evaluate(&alloc::format!("float({input})"), angle())?,
        Some(false) => evaluate(input, angle())?,
        None => return Err(MathErr::ExamMode),
    };
    if syntax::has_variables(&result) {
        return Err(MathErr::ExamMode);
    }
    Ok(result)
}

fn evaluate(input: &str, angle: AngleMode) -> Result<String, MathErr> {
    if let Some(factors) = syntax::factor_integer(input) {
        return Ok(factors);
    }
    if let Some((polynomial, x)) = syntax::factor_call(input, angle)? {
        return factor_polynomial(&polynomial, &x);
    }
    if let Some(limit) = syntax::limit_call(input, angle)? {
        let result = limit::evaluate(&limit, angle)?;
        return Ok(from_eigenmath(&finished(
            result,
            limit.base_10,
            false,
            angle,
        )?));
    }
    if diverges(input, angle) {
        return Err(MathErr::DomainError);
    }
    let request = syntax::to_eigenmath(input, angle)?;
    let result = match &request.root {
        Some(unknown) => match crate::solve::roots(&request.expression, unknown)?.as_slice() {
            [root] => root.clone(),
            roots => alloc::format!("({})", roots.join(",")),
        },
        None => run(&request.expression)?,
    };
    // Eigenmath shows a bare name as `name = value`.
    let result = match result.split_once(" = ") {
        Some((_, value)) => value.into(),
        None => result,
    };
    let result = finished(result, request.base_10, request.converted, angle)?;
    Ok(if !request.unknowns.is_empty() {
        syntax::from_eigenmath_system(&result, &request.unknowns)?
    } else if request.list {
        syntax::from_eigenmath_list(&result)
    } else {
        from_eigenmath(&result)
    })
}

/// Whether `input` is int(f, x, a, b) with a pole from a to b, such as 1/x from -1 to 1. Eigenmath
/// only subtracts the values of the antiderivative.
fn diverges(input: &str, angle: AngleMode) -> bool {
    let inside = ["int(", "integral("]
        .iter()
        .find_map(|name| input.trim().strip_prefix(name)?.strip_suffix(')'));
    let Some([f, x, a, b]) = inside
        .map(syntax::split_top_level)
        .as_deref()
        .map(|p| match *p {
            [f, x, a, b] => [f, x.trim(), a, b],
            _ => [""; 4],
        })
    else {
        return false;
    };
    let angle = librecalc_numeric::Angle::from_setting(angle as u32);
    let bound = |text: &str| librecalc_numeric::value_of(text, angle);
    let variables = [x];
    let names = Names {
        variables: &variables,
        ..Names::default()
    };
    let (Ok(f), Some(a), Some(b)) = (parse(f, &names, angle), bound(a), bound(b)) else {
        return false;
    };
    let usual = (0..16)
        .map(|i| libm::fabs(f.eval(&[a + (b - a) * (f64::from(i) + 0.37) / 16.0])))
        .fold(0.0, f64::max);
    let mut largest: f64 = 0.0;
    let value = solve::integral(
        &mut |x| {
            let y = f.eval(&[x]);
            largest = largest.max(libm::fabs(y));
            y
        },
        a,
        b,
    );
    value.is_nan() && usual.is_finite() && largest > 1e6 * usual
}

fn finished(
    mut result: String,
    base_10: bool,
    converted: bool,
    angle: AngleMode,
) -> Result<String, MathErr> {
    if syntax::mentions(&result, "inf") {
        return Err(MathErr::Overflow);
    }
    if result.is_empty() || syntax::mentions(&result, "nil") || syntax::undefined(&result) {
        return Err(MathErr::DomainError);
    }
    if base_10 || result.contains("log(2)") && result.contains("log(5)") {
        // log(1000) is a sum of logarithms of primes over log(2) + log(5), which this makes 3.
        let script = alloc::format!("eval({result},log(5),lcten - log(2))");
        if let Ok(text) = run(&script) {
            let text = text.replace("lcten", "log(10)");
            // A root of a negative number may have turned into another one.
            let same = || {
                run(&alloc::format!("float(mag(({text}) - ({result})))"))
                    .ok()
                    .and_then(|off| {
                        librecalc_numeric::parse_float(&off.replace(" 10^(", "e").replace(')', ""))
                            .ok()
                    })
                    .is_none_or(|off| off < 1e-9)
            };
            if text.len() < result.len() && (base_10 || !text.contains("log(2)")) && same() {
                result = text;
            }
        }
    }
    result = syntax::arctan_of_quotient(&result, &run);
    // Eigenmath answers in radians: `sin(1/18 pi)` is shown, and read again, as sin(10).
    let per_turn = match angle {
        AngleMode::Rad => return Ok(result),
        AngleMode::Deg => 180,
        AngleMode::Grad => 200,
    };
    if let Some(text) = syntax::in_angle_unit(&result, per_turn)
        && let Ok(text) = run(&text)
    {
        result = text;
    }
    if converted && syntax::has_decimal(&result) && !syntax::has_variables(&from_eigenmath(&result))
    {
        result = run(&alloc::format!("float({result})"))?;
    }
    Ok(result)
}

/// factor(p, x) for a polynomial `p` (Eigenmath's syntax) with rational coefficients.
fn factor_polynomial(polynomial: &str, x: &str) -> Result<String, MathErr> {
    let coefficients = factor::coefficients(polynomial, x)?.ok_or(MathErr::DomainError)?;
    factor::factor(&coefficients, &from_eigenmath(x)).ok_or(MathErr::Overflow)
}

/// Stores `value` (Calcul's syntax, a result of `eval` for example) in the variable `name`,
/// for later evaluations.
pub fn assign(name: &str, value: &str) -> Result<(), MathErr> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(MathErr::Syntax);
    }
    // Results are written in the angle unit: sin(10) in degrees.
    let value = syntax::to_eigenmath(value, angle())?.expression;
    if syntax::mentions(&value, name) {
        return Err(MathErr::Syntax); // it would never end
    }
    run(&alloc::format!("{name} = ({value})")).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrals_across_poles() {
        for input in [
            "int(1/x,x,-1,1)",
            "int(1/x^2,x,-1,1)",
            "int(tan(x),x,0,π)",
            "int(1/x,x,0,1)",
            "int(1/(x-1.3),x,0,2)",
        ] {
            assert!(diverges(input, AngleMode::Rad), "{input}");
        }
        for input in [
            "int(1/x,x,1,2)",
            "int(1/√(x),x,0,1)",
            "int(ln(x),x,0,1)",
            "int(sin(1000x),x,0,100)",
            "int(x^2,x)",
            "int(e^x,x,0,50)",
            "1/x",
            "int(0,x,0,1)",
            "int(1/√(1-x^2),x,-1,1)",
            "int(1/(1+x^2),x,-1E9,1E9)",
        ] {
            assert!(!diverges(input, AngleMode::Rad), "{input}");
        }
    }
}
