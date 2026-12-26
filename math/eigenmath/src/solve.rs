// SPDX-License-Identifier: GPL-3.0-only
//! solve(p, x): every root of a polynomial, exact where Eigenmath can write it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use librecalc_math::MathErr;

use crate::cas::run;
use crate::factor;
use crate::syntax::split_top_level;

/// The roots of `p` (Eigenmath's syntax) in `x`, without repeats, the real ones first and in
/// order.
pub fn roots(p: &str, x: &str) -> Result<Vec<String>, MathErr> {
    let coefficients = match factor::coefficients(p, x) {
        Ok(coefficients) => coefficients,
        Err(MathErr::OutOfMemory) => return Err(MathErr::OutOfMemory),
        Err(_) => None,
    };
    let roots = match coefficients {
        Some(coefficients) => rational(&coefficients, x)?,
        None => symbolic(p, x)?,
    };
    if roots.is_empty() {
        return Err(MathErr::DomainError);
    }
    Ok(roots)
}

fn values(text: &str) -> Vec<String> {
    let inner = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .filter(|inner| split_top_level(inner).len() > 1);
    let mut values: Vec<String> = Vec::new();
    for value in split_top_level(inner.unwrap_or(text)) {
        if !value.is_empty() && !values.iter().any(|known| known == value) {
            values.push(value.to_string());
        }
    }
    values
}

fn symbolic(p: &str, x: &str) -> Result<Vec<String>, MathErr> {
    // `test` gives nil (no output) when p isn't of degree 2.
    let formula = format!(
        "lcsolvea = 1/2 d(({p}),{x},2)\n\
         lcsolveb = eval(d(({p}),{x}),{x},0)\n\
         lcsolvec = eval(({p}),{x},0)\n\
         lcsolved = sqrt(lcsolveb^2 - 4 lcsolvea lcsolvec)\n\
         test(d(({p}),{x},3) == 0 and not(lcsolvea == 0), \
         ((-lcsolveb - lcsolved) / (2 lcsolvea), (-lcsolveb + lcsolved) / (2 lcsolvea)), nil)"
    );
    let linear = format!("test(d(({p}),{x},2) == 0, -eval(({p}),{x},0) / d(({p}),{x}), nil)");
    let mut error = MathErr::DomainError;
    for attempt in [
        linear,
        formula,
        format!("nroots(({p}),{x})"),
        format!("roots(({p}),{x})"),
    ] {
        match run(&attempt) {
            Ok(text) if text.is_empty() || text == "nil" => {}
            Ok(text) => return Ok(values(&text)),
            Err(err) => error = err,
        }
    }
    Err(error)
}

fn rational(coefficients: &[factor::Ratio], x: &str) -> Result<Vec<String>, MathErr> {
    if coefficients.iter().rposition(|&(n, _)| n != 0).unwrap_or(0) == 0 {
        return Err(MathErr::DomainError);
    }
    let factors = factor::split(coefficients).ok_or(MathErr::Overflow)?;
    let mut real: Vec<(f64, String)> = Vec::new();
    let mut complex = Vec::new();
    for ((a, b), _) in factors.linear {
        let text = if b == 1 {
            format!("{a}")
        } else {
            format!("{a}/{b}")
        };
        real.push((a as f64 / b as f64, text));
    }
    let rest = factor::square_free(&factors.rest).unwrap_or(factors.rest);
    if let Some(quadratics) = quadratics(&rest) {
        for [c, b, a] in quadratics {
            for sign in [-1, 1] {
                let text = run(&format!(
                    "(-({b}) + ({sign}) sqrt(({b})^2 - 4 ({a}) ({c}))) / (2 ({a}))"
                ))?;
                let (a, b, c) = (a as f64, b as f64, c as f64);
                let discriminant = b * b - 4.0 * a * c;
                if discriminant < 0.0 {
                    complex.push(text);
                } else {
                    let value = (-b + f64::from(sign) * libm::sqrt(discriminant)) / (2.0 * a);
                    real.push((value, text));
                }
            }
        }
    } else if rest.len() > 1 {
        let polynomial = factor::polynomial(&rest, x);
        for text in values(&run(&format!("nroots({polynomial},{x})"))?) {
            match text.parse() {
                Ok(value) => real.push((value, text)),
                Err(_) => complex.push(text),
            }
        }
    }
    real.sort_unstable_by(|(a, _), (b, _)| a.total_cmp(b));
    Ok(real
        .into_iter()
        .map(|(_, text)| text)
        .chain(complex)
        .collect())
}

fn quadratics(p: &[i128]) -> Option<Vec<[i128; 3]>> {
    match *p {
        [c, b, a] => Some(alloc::vec![[c, b, a]]),
        // a x⁴ + b x² + c, when x² is rational.
        [c, 0, b, 0, a] => {
            let discriminant = b
                .checked_mul(b)?
                .checked_sub(a.checked_mul(c)?.checked_mul(4)?)?;
            let root = square_root(discriminant)?;
            Some(alloc::vec![[b + root, 0, 2 * a], [b - root, 0, 2 * a]])
        }
        _ => None,
    }
}

fn square_root(n: i128) -> Option<i128> {
    let root = libm::sqrt(n.max(0) as f64) as i128;
    (root - 1..=root + 1).find(|root| root.checked_mul(*root) == Some(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadratics_in_a_square() {
        assert_eq!(
            quadratics(&[6, 0, -5, 0, 1]),
            Some(alloc::vec![[-4, 0, 2], [-6, 0, 2]])
        );
        assert_eq!(quadratics(&[1, 0, -5, 0, 1]), None);
        assert_eq!(quadratics(&[2, 0, 0, 1]), None);
    }
}
