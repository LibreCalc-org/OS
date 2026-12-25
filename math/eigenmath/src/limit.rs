// SPDX-License-Identifier: GPL-3.0-only

use alloc::format;
use alloc::string::{String, ToString};
use librecalc_math::{AngleMode, MathErr};
use librecalc_numeric as numeric;

use crate::cas::run;
use crate::syntax::{Limit, Point, from_eigenmath};

const MAX_ORDER: usize = 6;

#[derive(PartialEq)]
enum Estimate {
    Value(f64),
    Infinite(&'static str),
    Diverges,
    Unknown,
}

enum Outcome {
    Finite(String),
    Infinite(&'static str),
    Undefined,
}

pub fn evaluate(limit: &Limit, angle: AngleMode) -> Result<String, MathErr> {
    let estimate = estimate(limit, angle);
    let lhopital = match &limit.point {
        Point::Finite { eigenmath, .. } => {
            if let Some(value) = direct(&limit.function, &limit.variable, eigenmath) {
                // floor(x) at 1 is defined, but has no limit.
                return if estimate == Estimate::Diverges {
                    Err(MathErr::DomainError)
                } else {
                    Ok(value)
                };
            }
            lhopital(&limit.function, &limit.variable, eigenmath, false)
        }
        Point::Infinity { negative } => {
            let sign = if *negative { "-" } else { "" };
            let (f, x) = (&limit.function, &limit.variable);
            run(&format!("lclimg = eval(({f}),{x},{sign}1/lclimt)"))
                .ok()
                .and_then(|_| lhopital("lclimg", "lclimt", "0", true))
        }
    };
    match (lhopital, estimate) {
        (Some(Outcome::Infinite(infinity)), _) => Ok(infinity.to_string()),
        (Some(Outcome::Undefined), _) | (Some(Outcome::Finite(_)), Estimate::Diverges) => {
            Err(MathErr::DomainError) // |x|/x at 0
        }
        (Some(Outcome::Finite(value)), _) => Ok(value),
        (None, Estimate::Value(value)) => Ok(numeric::format(value, 6)),
        (None, Estimate::Infinite(infinity)) => Ok(infinity.to_string()),
        (None, _) => Err(MathErr::DomainError),
    }
}

fn direct(f: &str, x: &str, a: &str) -> Option<String> {
    run(&format!("lclimv = eval(({f}),{x},({a}))")).ok()?;
    if !defined("lclimv") {
        return None;
    }
    run("eval(lclimv)").ok().map(|value| from_eigenmath(&value)) // a bare name prints "name = value"
}

fn defined(name: &str) -> bool {
    // float() evaluates every function of a number: a call left in its result, like log(0), is
    // a singularity.
    let Ok(value) = run(&format!("float({name})")) else {
        return false;
    };
    let mut previous = ' ';
    for c in value.chars() {
        if c == '(' && previous.is_ascii_alphabetic() {
            return false;
        }
        previous = c;
    }
    !value.contains("inf") && !value.contains("nan")
}

fn lhopital(f: &str, x: &str, a: &str, one_sided: bool) -> Option<Outcome> {
    // m and n: the orders of the first derivatives of N and D that aren't 0 at a. The limit is
    // 0 if m > n, N⁽ᵐ⁾(a)/D⁽ᵐ⁾(a) if m = n, and ±∞ if m < n.
    run(&format!(
        "lclimf = rationalize(({f}))\nlclimn = numerator(lclimf)\nlclimd = denominator(lclimf)"
    ))
    .ok()?;
    let (mut m, mut n) = (None, None);
    for k in 0..=MAX_ORDER {
        if k > 0 {
            run(&format!("lclimn = d(lclimn,{x})\nlclimd = d(lclimd,{x})")).ok()?;
        }
        run(&format!(
            "lclimp = eval(lclimn,{x},({a}))\nlclimq = eval(lclimd,{x},({a}))"
        ))
        .ok()?;
        if !defined("lclimp") || !defined("lclimq") {
            return None;
        }
        if m.is_none() && run("eval(lclimp)").ok()? != "0" {
            m = Some(k);
            run("lclimm = lclimp").ok()?;
        }
        if n.is_none() && run("eval(lclimq)").ok()? != "0" {
            n = Some(k);
        }
        match (m, n) {
            (None, Some(_)) => return Some(Outcome::Finite("0".to_string())),
            (Some(m), Some(n)) if m == n => {
                return run("lclimp/lclimq")
                    .ok()
                    .map(|value| Outcome::Finite(from_eigenmath(&value)));
            }
            (Some(m), Some(n)) => {
                // Near a, f behaves like c (x - a)^(m - n): its sides have opposite signs when
                // n - m is odd. With t → 0+, there is only one side.
                if !one_sided && (n - m) % 2 == 1 {
                    return Some(Outcome::Undefined);
                }
                let sign = run("float(lclimm/lclimq)").ok()?;
                let real = sign
                    .chars()
                    .all(|c| c.is_ascii_digit() || " .-+^()".contains(c));
                if !real {
                    return None;
                }
                let negative = sign.starts_with('-');
                return Some(Outcome::Infinite(if negative { "-∞" } else { "∞" }));
            }
            _ => {}
        }
    }
    None
}

fn estimate(limit: &Limit, angle: AngleMode) -> Estimate {
    let angle = match angle {
        AngleMode::Rad => numeric::Angle::Rad,
        AngleMode::Deg => numeric::Angle::Deg,
        AngleMode::Grad => numeric::Angle::Grad,
    };
    let variables = [limit.variable.as_str()];
    let names = numeric::Names::variables(&variables);
    let Ok(f) = numeric::parse(&limit.calcul, &names, angle) else {
        return Estimate::Unknown;
    };
    let f = |x: f64| f.eval(&[x]);
    if let Point::Infinity { negative } = limit.point {
        if let Some(infinity) = unbounded(|x| f(if negative { -x } else { x })) {
            return Estimate::Infinite(infinity);
        }
    }
    let sample = |h: f64| -> Option<(f64, f64)> {
        let (value, gap) = match &limit.point {
            Point::Finite { calcul, .. } => {
                let a = numeric::value_of(calcul, numeric::Angle::from_setting(angle as u32))?;
                let (left, right) = (f(a - h), f(a + h));
                ((left + right) / 2.0, (right - left).abs())
            }
            Point::Infinity { negative } => {
                let x = if *negative { -1.0 / h } else { 1.0 / h };
                (2.0 * f(2.0 * x) - f(x), 0.0) // Richardson extrapolation
            }
        };
        (value.is_finite() && gap.is_finite()).then_some((value, gap))
    };
    let (Some((coarse, coarse_gap)), Some((fine, fine_gap))) = (sample(1e-3), sample(1e-5)) else {
        return Estimate::Unknown;
    };
    let scale = fine.abs().max(1.0);
    // The gap of a continuous f shrinks with h; a jump's doesn't.
    let jump = fine_gap > 1e-3 * scale && fine_gap > coarse_gap / 10.0;
    // A large value isn't a blow-up by itself: 1/x² at 0 is 10⁶ at h = 10⁻³ but 10¹⁰ at 10⁻⁵.
    if jump || (fine - coarse).abs() > 1e-2 * scale {
        return Estimate::Diverges;
    }
    Estimate::Value(if fine.abs() < 1e-5 { 0.0 } else { fine })
}

fn unbounded(f: impl Fn(f64) -> f64) -> Option<&'static str> {
    // f at 10², 10⁴, ..., 10³² must keep growing by steps that don't shrink, as ln(x) does and
    // arctan(x) doesn't, or overflow like exp(x).
    let mut values = [0.0f64; 5];
    let (mut count, mut x) = (0, 10.0);
    while count < values.len() && !values[count.max(1) - 1].is_infinite() {
        x *= x;
        values[count] = f(x);
        count += 1;
    }
    let values = &values[..count];
    let last = values[count - 1];
    let rising = if count == 1 {
        last > 0.0
    } else {
        last > values[0]
    };
    let toward = |a: f64, b: f64| if rising { b > a } else { b < a };
    if values.iter().any(|v| v.is_nan()) || !values.windows(2).all(|w| toward(w[0], w[1])) {
        return None;
    }
    let steady = || {
        let step = |i: usize| (values[i + 1] - values[i]).abs();
        step(3) >= step(2) / 2.0
    };
    (last.is_infinite() || (count == 5 && steady())).then_some(if rising { "∞" } else { "-∞" })
}
