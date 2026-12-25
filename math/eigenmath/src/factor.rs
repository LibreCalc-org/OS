// SPDX-License-Identifier: GPL-3.0-only
//! factor(p, x) for a polynomial with rational coefficients, which this Eigenmath version
//! can't do: the content, the rational linear factors with their multiplicity, and what is
//! left, which has no rational root. `2x^3 + 3x^2 - 3x - 2` gives `(x - 1)(x + 2)(2x + 1)`.
//!
//! Eigenmath gives the coefficients; a decimal root is exact when `b x - a` divides the polynomial.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use librecalc_math::MathErr;
use librecalc_numeric::roots::{Complex, complex_roots};

use crate::cas::run;

/// Higher degrees are refused.
pub const MAX_DEGREE: usize = 12;

/// numerator, denominator > 0.
pub type Ratio = (i128, i128);

fn gcd(mut a: i128, mut b: i128) -> i128 {
    (a, b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn reduced((n, d): Ratio) -> Option<Ratio> {
    if d == 0 {
        return None;
    }
    let g = gcd(n, d).max(1);
    let sign = if d < 0 { -1 } else { 1 };
    Some((sign * n / g, sign * d / g))
}

/// The coefficients of `p` (Eigenmath's syntax) in `x`, constant first. None if one isn't rational
/// or the degree is too high.
pub fn coefficients(p: &str, x: &str) -> Result<Option<Vec<Ratio>>, MathErr> {
    run(&format!("lcfactor = ({p})"))?;
    let mut coefficients = Vec::new();
    let mut factorial: i128 = 1;
    for k in 0..=MAX_DEGREE as i128 + 1 {
        // One derivative at a time: together they don't fit in Eigenmath's memory.
        if k > 0 {
            factorial *= k;
            run(&format!("lcfactor = d(lcfactor,{x})"))?;
        }
        let Some((n, d)) = parse_ratio(&run(&format!("eval(lcfactor,{x},0)"))?) else {
            return Ok(None);
        };
        coefficients.push(reduced((n, d * factorial)).unwrap_or((n, d)));
        if run("eval(lcfactor)")? == "0" {
            return Ok(Some(coefficients));
        }
    }
    Ok(None)
}

/// `-3/4`, `5`.
pub fn parse_ratio(text: &str) -> Option<Ratio> {
    let text = text.trim();
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    let digits = |s: &str| {
        let s = s.strip_prefix('-').unwrap_or(s);
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    };
    if !digits(n) || !digits(d) {
        return None;
    }
    reduced((n.parse().ok()?, d.parse().ok()?))
}

/// The quotient of `p` (integers, constant first) by `b x - a`, if it divides `p` exactly.
fn divide(p: &[i128], a: i128, b: i128) -> Option<Vec<i128>> {
    let n = p.len() - 1;
    let mut q = alloc::vec![0i128; n];
    let mut carry = p[n];
    for k in (1..=n).rev() {
        if carry % b != 0 {
            return None;
        }
        q[k - 1] = carry / b;
        carry = p[k - 1].checked_add(a.checked_mul(q[k - 1])?)?;
    }
    // The constant term: -a q0 = p0.
    (carry == 0).then_some(q)
}

/// `2x^3 - x + 5`.
pub fn polynomial(p: &[i128], x: &str) -> String {
    let mut out = String::new();
    for (power, &c) in p.iter().enumerate().rev() {
        if c == 0 {
            continue;
        }
        if out.is_empty() {
            if c < 0 {
                out.push('-');
            }
        } else {
            out.push_str(if c < 0 { " - " } else { " + " });
        }
        if c.abs() != 1 || power == 0 {
            out.push_str(&c.abs().to_string());
        }
        match power {
            0 => {}
            1 => out.push_str(x),
            _ => out.push_str(&format!("{x}^{power}")),
        }
    }
    out
}

pub struct Factors {
    pub content: Ratio,
    /// `(b x - a)^power`.
    pub linear: Vec<(Ratio, u32)>,
    /// What is left, primitive and constant first, without rational roots.
    pub rest: Vec<i128>,
}

/// Divides `coefficients` (constant first, not all 0) by the content and by the rational roots.
/// None when the numbers get too large.
pub fn split(coefficients: &[Ratio]) -> Option<Factors> {
    let degree = coefficients.iter().rposition(|&(n, _)| n != 0)?;
    let coefficients = &coefficients[..=degree];
    let mut denominator: i128 = 1;
    for &(_, d) in coefficients {
        denominator = (denominator / gcd(denominator, d)).checked_mul(d)?;
    }
    let mut integers = Vec::with_capacity(coefficients.len());
    for &(n, d) in coefficients {
        // i128::MIN has no opposite.
        integers.push(n.checked_mul(denominator / d).filter(|&n| n != i128::MIN)?);
    }
    let (mut rest, mut content) = primitive(integers);
    if rest[degree] < 0 {
        content = -content;
        rest.iter_mut().for_each(|c| *c = -*c);
    }
    let decimals: Vec<Complex> = rest.iter().map(|&c| Complex::new(c as f64, 0.0)).collect();
    let mut real: Vec<f64> = complex_roots(&decimals)
        .iter()
        .filter(|(root, _)| root.im == 0.0)
        .map(|(root, _)| root.re)
        .collect();
    librecalc_numeric::sort_f64(&mut real);
    // Gauss's lemma: dividing a primitive polynomial by a primitive one leaves integer
    // coefficients, and the denominator of a root divides the first one.
    let mut linear = Vec::new();
    let lead = rest[degree];
    for root in real {
        let Some((a, b)) = reduced((libm::round(root * lead as f64) as i128, lead)) else {
            continue;
        };
        let mut power = 0;
        while rest.len() > 1
            && let Some(quotient) = divide(&rest, a, b)
        {
            rest = quotient;
            power += 1;
        }
        if power > 0 {
            linear.push(((a, b), power));
        }
    }
    Some(Factors {
        content: reduced((content, denominator))?,
        linear,
        rest,
    })
}

fn primitive(mut p: Vec<i128>) -> (Vec<i128>, i128) {
    let content = p.iter().fold(0, |g, &c| gcd(g, c)).max(1);
    p.iter_mut().for_each(|c| *c /= content);
    (p, content)
}

pub fn square_free(p: &[i128]) -> Option<Vec<i128>> {
    let derivative: Option<Vec<i128>> = (1..p.len()).map(|k| p[k].checked_mul(k as i128)).collect();
    let (mut a, mut b) = (p.to_vec(), primitive(derivative?).0);
    while !b.is_empty() {
        let rest = remainder(a, &b)?;
        (a, b) = (b, rest);
    }
    if a.len() == 1 {
        return Some(p.to_vec());
    }
    let (mut rest, lead) = (p.to_vec(), a[a.len() - 1]);
    let mut quotient = alloc::vec![0; p.len() + 1 - a.len()];
    for k in (0..quotient.len()).rev() {
        let top = rest[k + a.len() - 1];
        if top % lead != 0 {
            return None;
        }
        quotient[k] = top / lead;
        for (j, &c) in a.iter().enumerate() {
            rest[k + j] = rest[k + j].checked_sub(quotient[k].checked_mul(c)?)?;
        }
    }
    let sign = quotient[quotient.len() - 1].signum();
    quotient.iter_mut().for_each(|c| *c *= sign);
    Some(primitive(quotient).0)
}

/// What remains of `a`, times a constant, after division by `b`; empty for 0.
fn remainder(mut a: Vec<i128>, b: &[i128]) -> Option<Vec<i128>> {
    let lead = b[b.len() - 1];
    while a.len() >= b.len() {
        let top = a[a.len() - 1];
        let (times, by) = (lead / gcd(lead, top), top / gcd(lead, top));
        let shift = a.len() - b.len();
        for (k, c) in a.iter_mut().enumerate() {
            let minus = match k.checked_sub(shift) {
                Some(k) => b[k].checked_mul(by)?,
                None => 0,
            };
            *c = c.checked_mul(times)?.checked_sub(minus)?;
        }
        while a.last() == Some(&0) {
            a.pop();
        }
        a = primitive(a).0;
    }
    Some(a)
}

/// `coefficients` (constant first) as a product, in Calcul's notation. None when the
/// numbers get too large.
pub fn factor(coefficients: &[Ratio], x: &str) -> Option<String> {
    let degree = match coefficients.iter().rposition(|&(n, _)| n != 0) {
        Some(degree) => degree,
        None => return Some("0".to_string()),
    };
    if degree == 0 {
        let (n, d) = coefficients[0];
        return Some(if d == 1 {
            n.to_string()
        } else {
            format!("{n}/{d}")
        });
    }
    let Factors {
        content,
        linear,
        rest,
    } = split(coefficients)?;
    // Text, whether it needs parentheses, power.
    let mut factors: Vec<(String, bool, u32)> = linear
        .into_iter()
        .map(|((a, b), power)| (polynomial(&[-a, b], x), a != 0 || b != 1, power))
        .collect();
    if rest.len() > 1 {
        factors.push((polynomial(&rest, x), true, 1));
    }

    let mut out = match content {
        (1, 1) => String::new(),
        (-1, 1) => "-".to_string(),
        (n, 1) => n.to_string(),
        (n, d) => format!("{n}/{d}·"),
    };
    if factors.len() == 1 && factors[0].2 == 1 && content == (1, 1) {
        return Some(factors.remove(0).0);
    }
    for (text, parentheses, power) in factors {
        if parentheses {
            out.push_str(&format!("({text})"));
        } else {
            out.push_str(&text);
        }
        if power > 1 {
            out.push_str(&format!("^{power}"));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(c: &[i128]) -> Vec<Ratio> {
        c.iter().map(|&n| (n, 1)).collect()
    }

    #[test]
    fn factors() {
        // 2x^3 + 3x^2 - 3x - 2 = (x - 1)(x + 2)(2x + 1)
        assert_eq!(
            factor(&ints(&[-2, -3, 3, 2]), "x").unwrap(),
            "(x + 2)(2x + 1)(x - 1)"
        );
        // x^3 - x^2 = x^2(x - 1)
        assert_eq!(factor(&ints(&[0, 0, -1, 1]), "x").unwrap(), "x^2(x - 1)");
        // -x^2 + 1
        assert_eq!(factor(&ints(&[1, 0, -1]), "x").unwrap(), "-(x + 1)(x - 1)");
        // 2x^2 + 2
        assert_eq!(factor(&ints(&[2, 0, 2]), "x").unwrap(), "2(x^2 + 1)");
        // x^2 + 1
        assert_eq!(factor(&ints(&[1, 0, 1]), "x").unwrap(), "x^2 + 1");
        // x^2/2 - 1/2
        assert_eq!(
            factor(&[(-1, 2), (0, 1), (1, 2)], "x").unwrap(),
            "1/2·(x + 1)(x - 1)"
        );
        // (x^2 - 2)(x - 3) = x^3 - 3x^2 - 2x + 6
        assert_eq!(
            factor(&ints(&[6, -2, -3, 1]), "t").unwrap(),
            "(t - 3)(t^2 - 2)"
        );
        assert_eq!(square_free(&[4, 0, -4, 0, 1]), Some(alloc::vec![-2, 0, 1]));
        assert_eq!(square_free(&[-2, 0, 1]), Some(alloc::vec![-2, 0, 1]));
        assert_eq!(factor(&ints(&[0, i128::MIN]), "x"), None);
        assert_eq!(factor(&ints(&[4]), "x").unwrap(), "4");
        assert_eq!(factor(&ints(&[0, 0]), "x").unwrap(), "0");
        assert_eq!(factor(&ints(&[0, 3]), "x").unwrap(), "3x");
    }

    #[test]
    fn parses() {
        assert_eq!(parse_ratio("-1/2"), Some((-1, 2)));
        assert_eq!(parse_ratio("3"), Some((3, 1)));
        assert_eq!(parse_ratio("a"), None);
        assert_eq!(parse_ratio("0.5"), None);
    }
}
