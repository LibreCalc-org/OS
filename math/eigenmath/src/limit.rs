// SPDX-License-Identifier: GPL-3.0-only

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use librecalc_math::{AngleMode, MathErr};
use librecalc_numeric as numeric;

use crate::cas::run;
use crate::syntax::{Limit, Point, bound};

const MAX_ORDER: usize = 6;

#[derive(PartialEq)]
enum Estimate {
    Value(f64, f64),
    Infinite(&'static str),
    Diverges,
    Undefined,
    Unknown,
}

enum Outcome {
    Finite(String),
    Infinite(&'static str),
    Undefined,
}

pub fn evaluate(limit: &Limit, angle: AngleMode) -> Result<String, MathErr> {
    let estimate = estimate(limit, angle);
    let (f, x) = (&limit.function, bound(&limit.variable));
    let lhopital = match &limit.point {
        Point::Finite { eigenmath, .. } => {
            if let Some(value) = direct(f, &x, eigenmath) {
                // A step at the point: floor(x) at 1 is defined, but has no limit, and sign(x)^2
                // at 0 has another one than its value.
                let steps = [
                    "floor", "ceil", "sign", "sgn", "round", "frac", "mod", "abs",
                ];
                return match estimate {
                    Estimate::Diverges => Err(MathErr::DomainError),
                    Estimate::Value(near, error)
                        if steps.iter().any(|step| limit.calcul.contains(step))
                            && decimal("lclimv").is_some_and(|at| (near - at).abs() > 1e-6) =>
                    {
                        Ok(decimals(near, error))
                    }
                    _ => Ok(value),
                };
            }
            lhopital(f, &x, eigenmath, false)
        }
        Point::Infinity { negative } => {
            let sign = if *negative { "-" } else { "" };
            run(&format!("lclimg = eval(({f}),{x},{sign}1/lclimt)"))
                .ok()
                .and_then(|_| lhopital("lclimg", "lclimt", "0", true))
        }
    };
    let finite = matches!(limit.point, Point::Finite { .. });
    match (lhopital, estimate) {
        (Some(Outcome::Infinite(infinity)), _) => Ok(infinity.to_string()),
        (Some(Outcome::Undefined), _) => Err(MathErr::DomainError), // 1/x at 0
        (Some(Outcome::Finite(_)), Estimate::Diverges) if finite => {
            Err(MathErr::DomainError) // |x|/x at 0
        }
        (Some(Outcome::Finite(value)), _) => Ok(value),
        (None, Estimate::Value(value, error)) => Ok(decimals(value, error)),
        (None, Estimate::Infinite(infinity)) => Ok(infinity.to_string()),
        (None, _) => Err(MathErr::DomainError),
    }
}

fn direct(f: &str, x: &str, a: &str) -> Option<String> {
    run(&format!("lclimv = eval(({f}),{x},({a}))")).ok()?;
    if !defined("lclimv") {
        return None;
    }
    run("eval(lclimv)").ok() // a bare name prints "name = value"
}

fn decimal(expression: &str) -> Option<f64> {
    let text = run(&format!("float(eval({expression}))")).ok()?;
    numeric::parse_float(&text.replace(" 10^", "e").replace(['(', ')'], "")).ok()
}

/// Also for sin(1)^2 + cos(1)^2 - 1, which Eigenmath doesn't simplify.
fn is_zero(name: &str) -> Option<bool> {
    let value = run(&format!("eval({name})")).ok()?;
    let rational = value
        .bytes()
        .all(|c| c.is_ascii_digit() || c == b'/' || c == b'-');
    Some(value == "0" || !rational && decimal(name).is_some_and(|value| value.abs() < 1e-14))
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
        if m.is_none() && !is_zero("lclimp")? {
            m = Some(k);
            run("lclimm = lclimp").ok()?;
        }
        if n.is_none() && !is_zero("lclimq")? {
            n = Some(k);
        }
        match (m, n) {
            (None, Some(_)) => return Some(Outcome::Finite("0".to_string())),
            (Some(m), Some(n)) if m == n => {
                return run("lclimp/lclimq").ok().map(Outcome::Finite);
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
    let mut names = numeric::Names::variables(&variables);
    names.constant = Some(&decimal);
    let Ok(f) = numeric::parse(&limit.calcul, &names, angle) else {
        return Estimate::Unknown;
    };
    let f = |x: f64| f.eval(&[x]);
    let a = match &limit.point {
        Point::Infinity { negative } => {
            let sign = if *negative { -1.0 } else { 1.0 };
            // Near enough that √(x² + x) - x still has digits left.
            let near = approach(
                |step, spread| f(sign * libm::pow(10.0, step as f64 + 1.0) * spread),
                7,
            );
            if matches!(near, Estimate::Value(..)) {
                return near;
            }
            // 10, 10², 10⁴, ..., 10²⁵⁶: 1/ln(x) halves each time.
            return approach(
                |step, spread| f(sign * libm::pow(10.0, libm::scalbn(1.0, step as i32)) * spread),
                9,
            );
        }
        Point::Finite { eigenmath } => match decimal(eigenmath) {
            Some(a) => a,
            None => return Estimate::Unknown,
        },
    };
    let near = a.abs().max(1.0);
    let side = |sign: f64| {
        approach(
            |step, spread| f(a + sign * near * spread * libm::pow(10.0, -1.0 - step as f64)),
            6,
        )
    };
    match (side(-1.0), side(1.0)) {
        (Estimate::Value(left, a), Estimate::Value(right, b)) => {
            if (left - right).abs() <= 1e-5 * left.abs().max(1.0) {
                let value = (left + right) / 2.0;
                Estimate::Value(value, a.max(b).max((left - right).abs()))
            } else {
                Estimate::Diverges
            }
        }
        (Estimate::Infinite(left), Estimate::Infinite(right)) if left == right => {
            Estimate::Infinite(left)
        }
        (Estimate::Infinite(_), Estimate::Infinite(_) | Estimate::Value(..))
        | (Estimate::Value(..), Estimate::Infinite(_))
        | (Estimate::Diverges, _)
        | (_, Estimate::Diverges) => Estimate::Diverges,
        // Defined on one side only, like √x at 0.
        (Estimate::Undefined, side) | (side, Estimate::Undefined) => side,
        _ => Estimate::Unknown,
    }
}

/// What f tends to over `steps` steps towards a point or infinity. At each one it is taken at
/// four unrelated places, `spread` times as far, so that no oscillation goes unnoticed.
fn approach(f: impl Fn(usize, f64) -> f64, steps: usize) -> Estimate {
    let mut rows: Vec<[f64; 4]> = Vec::new();
    for step in 0..steps {
        let row =
            [1.0297186413, 1.3716958347, 1.7320508076, 2.2360679775].map(|spread| f(step, spread));
        if row.iter().any(|value| value.is_nan()) {
            if rows.is_empty() {
                continue;
            }
            break;
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return Estimate::Undefined;
    }
    let infinity = |positive| Estimate::Infinite(if positive { "∞" } else { "-∞" });
    for positive in [true, false] {
        let end = if positive {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        };
        if rows.iter().any(|row| *row == [end; 4]) {
            return infinity(positive);
        }
    }
    rows.retain(|row| row.iter().all(|value| value.is_finite()));
    if rows.len() < 4 {
        return Estimate::Unknown;
    }
    let last = &rows[rows.len() - 4..];
    let steps = [0, 1, 2].map(|step| last[step + 1][0] - last[step][0]);
    let grows = |sign: f64| {
        steps.iter().all(|step| step * sign > 0.0)
            && steps.windows(2).all(|pair| pair[1] / pair[0] > 0.9)
            && last[3][0] * sign > 0.0
            && last[3].iter().all(|value| value * sign > last[2][0] * sign)
    };
    for sign in [1.0, -1.0] {
        if grows(sign) {
            return infinity(sign > 0.0);
        }
    }
    let size = last[3]
        .iter()
        .fold(1.0f64, |size, value| size.max(value.abs()));
    let spreads = [0, 1, 2, 3].map(|step| {
        let row = &last[step];
        row.iter().fold(f64::MIN, |a, &b| a.max(b)) - row.iter().fold(f64::MAX, |a, &b| a.min(b))
    });
    if spreads.iter().all(|spread| *spread > 1e-3 * size) && spreads[3] > spreads[0] / 2.0 {
        return Estimate::Diverges;
    }
    let (value, error) = settled(rows.iter().map(|row| row[0]).collect());
    if error > 1e-7 * size || spreads[3] > spreads[1].max(1e-7 * size) {
        return Estimate::Unknown;
    }
    Estimate::Value(if value.abs() < 1e-7 { 0.0 } else { value }, error)
}

fn decimals(value: f64, error: f64) -> String {
    let digits = -libm::log10(error / value.abs()) - 1.0;
    numeric::format(value, digits.clamp(6.0, 10.0) as usize)
}

/// The limit of a sequence that nears it by steps with a steady ratio (Aitken's method, repeated),
/// and about how far off it may be.
fn settled(mut values: Vec<f64>) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    while let [.., before, last] = values[..] {
        let error = (last - before).abs();
        if error <= best.1 {
            best = (last, error);
        }
        values = values
            .windows(3)
            .map(|v| {
                let (first, second) = (v[1] - v[0], v[2] - v[1]);
                let bend = second - first;
                if bend.abs() <= 1e-13 * v[2].abs().max(1e-300) {
                    v[2]
                } else {
                    v[2] - second * second / bend
                }
            })
            .collect();
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_infinity(f: impl Fn(f64) -> f64) -> Estimate {
        approach(
            |step, spread| f(libm::pow(10.0, libm::scalbn(1.0, step as i32)) * spread),
            9,
        )
    }

    #[test]
    fn slow_and_oscillating_functions() {
        let value = |estimate| match estimate {
            Estimate::Value(value, _) => value,
            _ => f64::NAN,
        };
        assert!(value(at_infinity(|x| 1.0 / x.ln())).abs() < 1e-6);
        assert!((value(at_infinity(|x| x.ln() / (x.ln() + 1.0))) - 1.0).abs() < 1e-6);
        assert!(value(at_infinity(|x| x.cos() / x)).abs() < 1e-6);
        assert!(value(at_infinity(|x| (x + 1.0).sqrt() - x.sqrt())).abs() < 1e-6);
        assert!(at_infinity(|x| x.ln()) == Estimate::Infinite("∞"));
        assert!(at_infinity(|x| -x.ln().ln()) == Estimate::Infinite("-∞"));
        assert!(at_infinity(|x| (core::f64::consts::PI * x).sin()) == Estimate::Diverges);
    }
}
