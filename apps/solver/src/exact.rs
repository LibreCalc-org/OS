// SPDX-License-Identifier: GPL-3.0-only

use alloc::{format, string::String, vec, vec::Vec};
use graphite_ui::shared;
use librecalc_eigenmath as eigenmath;
use librecalc_math::AngleMode;

pub enum Polynomial {
    Roots(String),
    Factored(String),
}

pub fn prepare(angle_setting: u32, unknowns: &[&str]) {
    let angle = [AngleMode::Rad, AngleMode::Deg, AngleMode::Grad][angle_setting.min(2) as usize];
    eigenmath::set_angle_mode(angle);
    for (name, value) in shared::variables() {
        if !unknowns.contains(&name.as_str()) {
            let _ = eigenmath::assign(&name, &value);
        }
    }
}

pub fn polynomial(coefficients: &[&str], distinct: usize) -> Option<Polynomial> {
    if coefficients.iter().any(|text| mentions(text, &["x"])) {
        return None;
    }
    let degree = coefficients.len() - 1;
    let terms: Vec<String> = coefficients
        .iter()
        .enumerate()
        .map(|(index, text)| match degree - index {
            0 => term(text),
            1 => format!("{}*x", term(text)),
            power => format!("{}*x^{power}", term(text)),
        })
        .collect();
    let p = terms.join("+");
    let roots = eval(&format!("solve({p}=0,x)")).filter(|text| is_exact(text));
    let found = roots.as_deref().map_or(0, |text| values(text).len());
    if found == distinct {
        let roots = roots?;
        let roots = values(&roots);
        if roots.iter().all(|root| is_integer(root)) {
            return None;
        }
        let irrational = roots
            .iter()
            .any(|root| root.contains('√') || mentions(root, &["i"]));
        if let [a, b, c] = coefficients
            && irrational
            && let Some(pair) = quadratic(a, b, c)
        {
            return Some(Polynomial::Roots(pair));
        }
        return Some(Polynomial::Roots(roots.join(", ")));
    }
    if found > 0 && found < distinct {
        return eval(&format!("factor({p},x)"))
            .filter(|text| is_exact(text))
            .map(Polynomial::Factored);
    }
    None
}

fn quadratic(a: &str, b: &str, c: &str) -> Option<String> {
    let (a, b, c) = (term(a), term(b), term(c));
    let p = eval(&format!("-{b}/(2*{a})")).filter(|text| is_exact(text))?;
    let q = eval(&format!("sqrt({b}^2-4*{a}*{c})/(2*{a})")).filter(|text| is_exact(text))?;
    if p == "0" {
        return Some(format!("±{}", q.strip_prefix('-').unwrap_or(&q)));
    }
    let denominator = |x: &str| eval(&format!("denominator({x})"))?.parse::<i128>().ok();
    let (dp, dq) = (denominator(&p)?, denominator(&q)?);
    if dp <= 0 || dq <= 0 {
        return None;
    }
    let d = dp / gcd(dp, dq) * dq;
    let scaled = |x: &str| eval(&format!("({x})*{d}")).filter(|text| is_exact(text));
    let (big_p, big_q) = (scaled(&p)?, scaled(&q)?);
    let big_q = big_q.strip_prefix('-').unwrap_or(&big_q);
    let numerator = match big_p.as_str() {
        "0" => format!("±{big_q}"),
        _ => format!("{big_p}±{big_q}"),
    };
    Some(match (d, big_p.as_str()) {
        (1, _) => numerator,
        (_, "0") => format!("{numerator}/{d}"),
        _ => format!("({numerator})/{d}"),
    })
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub fn system(equations: &[&str], unknowns: &[&str]) -> Option<String> {
    let equations: Vec<String> = equations
        .iter()
        .map(|text| match text.contains('=') {
            true => decimals_as_fractions(text),
            false => format!("{}=0", decimals_as_fractions(text)),
        })
        .collect();
    let text = eval(&format!(
        "solve({},{})",
        equations.join(","),
        unknowns.join(",")
    ))?;
    if unknowns.len() == 1 {
        let several = text.starts_with('(') && values(&text).len() > 1;
        let useful = is_exact(&text) && !is_integer(&text) && !several;
        return useful.then(|| format!("{} = {text}", unknowns[0]));
    }
    let values: Vec<&str> = text
        .split(", ")
        .zip(unknowns)
        .map(|(pair, x)| pair.strip_prefix(x)?.strip_prefix(" = "))
        .collect::<Option<_>>()?;
    let complete = values.len() == unknowns.len() && values.iter().all(|value| is_exact(value));
    (complete && !values.iter().all(|value| is_integer(value))).then_some(text)
}

fn eval(input: &str) -> Option<String> {
    let mut out = vec![0u8; 512];
    let length = eigenmath::eval(input, &mut out).ok()?;
    out.truncate(length);
    String::from_utf8(out).ok()
}

fn term(text: &str) -> String {
    match text.trim() {
        "" => "(0)".into(),
        text => format!("({})", decimals_as_fractions(text)),
    }
}

fn decimals_as_fractions(text: &str) -> String {
    let is_number = |c: char| c.is_ascii_digit() || c == '.';
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let in_name = out.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        if !is_number(c) || in_name {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let length = rest.find(|c: char| !is_number(c)).unwrap_or(rest.len());
        let number = &rest[..length];
        let number = match number.split_once('.') {
            Some((whole, fraction)) if !fraction.contains('.') && number != "." => {
                let digits = format!("{whole}{fraction}");
                let digits = match digits.trim_start_matches('0') {
                    "" => "0",
                    digits => digits,
                };
                format!("({digits}/1{})", "0".repeat(fraction.len()))
            }
            _ => number.into(),
        };
        rest = &rest[length..];
        match exponent(rest) {
            Some((exponent, length)) => {
                out.push_str(&format!("({number}*10^({exponent}))"));
                rest = &rest[length..];
            }
            None => out.push_str(&number),
        }
    }
    out
}

/// The exponent the EE key types after a number, `E3` or `E-3`, and the length of its text.
fn exponent(text: &str) -> Option<(String, usize)> {
    let after = text.strip_prefix('E').or_else(|| text.strip_prefix('ᴇ'))?;
    let (negative, digits) = match after.chars().next() {
        Some(sign @ ('-' | '−')) => (true, &after[sign.len_utf8()..]),
        Some('+') => (false, &after[1..]),
        _ => (false, after),
    };
    let count = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if count == 0 {
        return None;
    }
    let sign = if negative { "-" } else { "" };
    let length = text.len() - digits.len() + count;
    Some((format!("{sign}{}", &digits[..count]), length))
}

fn is_exact(text: &str) -> bool {
    !text.is_empty() && !text.contains('.')
}

fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn mentions(text: &str, names: &[&str]) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(|word| word.trim_start_matches(|c: char| c.is_ascii_digit()))
        .any(|word| names.contains(&word))
}

fn values(text: &str) -> Vec<&str> {
    let Some(inner) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) else {
        return vec![text];
    };
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (index, c) in inner.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
        if depth < 0 {
            return vec![text];
        }
    }
    parts.push(&inner[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_become_fractions() {
        assert_eq!(decimals_as_fractions("0.25"), "(25/100)");
        assert_eq!(decimals_as_fractions("-1.5x"), "-(15/10)x");
        assert_eq!(decimals_as_fractions(".5+3."), "(5/10)+(3/1)");
        assert_eq!(decimals_as_fractions("a2+12"), "a2+12");
        assert_eq!(decimals_as_fractions("√2/3"), "√2/3");
        assert_eq!(decimals_as_fractions("-2E3"), "-(2*10^(3))");
        assert_eq!(decimals_as_fractions("1.5E−3x"), "((15/10)*10^(-3))x");
        assert_eq!(decimals_as_fractions("2E+x"), "2E+x");
    }

    #[test]
    fn splits_lists() {
        assert_eq!(values("(-1,1/2)"), ["-1", "1/2"]);
        assert_eq!(values("((1+√5)/2,(1-√5)/2)"), ["(1+√5)/2", "(1-√5)/2"]);
        assert_eq!(values("(1+√5)/2"), ["(1+√5)/2"]);
        assert_eq!(values("(1)+(2)"), ["(1)+(2)"]);
        assert_eq!(values("3"), ["3"]);
    }

    #[test]
    fn tells_exact_and_integer() {
        assert!(is_exact("1/3"));
        assert!(!is_exact("0.333333"));
        assert!(is_integer("-12"));
        assert!(!is_integer("1/2"));
        assert!(mentions("2x+1", &["x"]));
        assert!(mentions("2*y", &["x", "y"]));
        assert!(!mentions("max(1,2)+a2", &["x", "a"]));
    }
}
