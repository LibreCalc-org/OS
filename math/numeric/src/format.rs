// SPDX-License-Identifier: GPL-3.0-only
use crate::Float;
use alloc::{format, string::String};
use librecalc_shared::shared;

/// `value` with at most `digits` significant digits (1 to 15), without trailing zeros: `0.25`,
/// `-1234`, `1.5E-7`, `3E12`. Scientific notation below 1E-4 and from 10^digits on. `undef` for
/// NaN, `∞` and `-∞` for infinities.
#[shared("librecalc_num_format")]
pub fn format(value: f64, digits: usize) -> String {
    let digits = digits.clamp(1, 15);
    if value.is_nan() {
        return "undef".into();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "∞".into()
        } else {
            "-∞".into()
        };
    }
    if value == 0.0 {
        return "0".into();
    }
    // Rounded to `digits` first: 9.9999 may become 10.
    let scientific = format!("{:.*e}", digits - 1, Float(value));
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if exponent < -4 || exponent >= digits as i32 {
        let mantissa = trim(mantissa);
        return format!("{mantissa}E{exponent}");
    }
    let decimals = (digits as i32 - 1 - exponent).max(0) as usize;
    trim(&format!("{:.decimals$}", Float(value))).into()
}

/// `text` with each decimal number in it rounded to `digits` significant digits: `2√3 + 0.30000000000000004`
/// becomes `2√3 + 0.3`, and `1.4999999999999999·10^(-9)` `1.5·10^(-9)`.
#[shared("librecalc_num_round_decimals")]
pub fn round_decimals(text: &str, digits: usize) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let length = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let (number, after) = rest.split_at(length);
        rest = after;
        let power = after.strip_prefix("·10^(").and_then(|power| {
            let (power, after) = power.split_once(')')?;
            Some((power.parse::<i32>().ok()?, after))
        });
        let value: Option<f64> = number.parse().ok().filter(|_| number.contains('.'));
        match (value, power) {
            (Some(value), Some((power, after))) => {
                let rounded = format(value, digits);
                let (mantissa, power) = match rounded.as_str() {
                    "10" => ("1", power + 1),
                    rounded => (rounded, power),
                };
                out.push_str(&format!("{mantissa}·10^({power})"));
                rest = after;
            }
            (Some(value), None) => match format(value, digits).split_once('E') {
                Some((mantissa, power)) => out.push_str(&format!("{mantissa}·10^({power})")),
                None => out.push_str(&format(value, digits)),
            },
            (None, _) => out.push_str(number),
        }
    }
    out.push_str(rest);
    out
}

fn trim(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::{format, round_decimals};

    #[test]
    fn rounds_decimals_in_text() {
        let round = |text| round_decimals(text, 10);
        assert_eq!(round("2√3 + 0.30000000000000004"), "2√3 + 0.3");
        assert_eq!(round("-3.589792907376932·10^(-9)"), "-3.589792907·10^(-9)");
        assert_eq!(round("9.999999999999999·10^(-11)"), "1·10^(-10)");
        assert_eq!(round("123456789012.75"), "1.23456789·10^(11)");
        assert_eq!(
            round("[12345678901234,1/3,x^2]"),
            "[12345678901234,1/3,x^2]"
        );
    }

    #[test]
    fn formats() {
        assert_eq!(format(0.25, 10), "0.25");
        assert_eq!(format(-1234.0, 10), "-1234");
        assert_eq!(format(1.0 / 3.0, 6), "0.333333");
        assert_eq!(format(2.0 / 3.0, 6), "0.666667");
        assert_eq!(format(1.5e-7, 6), "1.5E-7");
        assert_eq!(format(3e12, 6), "3E12");
        assert_eq!(format(99999.99, 4), "1E5");
        assert_eq!(format(0.0001, 4), "0.0001");
        assert_eq!(format(f64::NAN, 4), "undef");
    }
}
