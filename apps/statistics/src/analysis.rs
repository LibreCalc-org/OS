// SPDX-License-Identifier: GPL-3.0-only
//! The statistics and regressions of a series, apart from the screens: plain functions of the
//! data, so they can be tested on the host.
//!
//! A series is a list of rows `[x, second]`, where a missing value is NaN. One-variable
//! statistics read `second` as the frequency of `x` (missing means 1); regressions read it as y.

use alloc::{vec, vec::Vec};
use librecalc_numeric::solve::linear_system;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Error {
    Empty,
    Frequency,
    NotEnough,
    XPositive,
    YPositive,
    NoY,
    Bins,
}

#[derive(Clone, Copy, Debug)]
pub struct OneVar {
    pub count: f64,
    pub mean: f64,
    pub sum: f64,
    pub squares: f64,
    pub sigma: f64,
    pub sample: f64,
    pub variance: f64,
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
}

pub fn weighted(rows: &[[f64; 2]]) -> Result<Vec<(f64, f64)>, Error> {
    let mut pairs = Vec::new();
    for &[x, n] in rows {
        let n = if n.is_nan() { 1.0 } else { n };
        if !x.is_finite() || n == 0.0 || n.is_infinite() {
            continue;
        }
        if n < 0.0 {
            return Err(Error::Frequency);
        }
        pairs.push((x, n));
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(pairs)
}

pub fn one_var(rows: &[[f64; 2]]) -> Result<OneVar, Error> {
    let pairs = weighted(rows)?;
    let count: f64 = pairs.iter().map(|p| p.1).sum();
    if pairs.is_empty() || count <= 0.0 {
        return Err(Error::Empty);
    }
    let sum: f64 = pairs.iter().map(|&(x, n)| x * n).sum();
    let squares: f64 = pairs.iter().map(|&(x, n)| x * x * n).sum();
    let mean = if pairs[0].0 == pairs[pairs.len() - 1].0 {
        pairs[0].0
    } else {
        sum / count
    };
    // Around the mean rather than squares / count − mean², which cancels.
    let variance = pairs
        .iter()
        .map(|&(x, n)| (x - mean) * (x - mean) * n)
        .sum::<f64>()
        / count;
    let sample = if count > 1.0 {
        libm::sqrt(variance * count / (count - 1.0))
    } else {
        f64::NAN
    };
    Ok(OneVar {
        count,
        mean,
        sum,
        squares,
        sigma: libm::sqrt(variance),
        sample,
        variance,
        min: pairs[0].0,
        q1: quantile(&pairs, count, 0.25),
        median: median(&pairs, count),
        q3: quantile(&pairs, count, 0.75),
        max: pairs[pairs.len() - 1].0,
    })
}

/// The smallest value with at least `fraction` of the frequency at or below it: the quartiles
/// of the NumWorks, always values of the data.
pub fn quantile(sorted: &[(f64, f64)], count: f64, fraction: f64) -> f64 {
    let (target, slack) = (fraction * count, 1e-9 * count);
    let mut below = 0.0;
    for &(x, n) in sorted {
        below += n;
        if below >= target - slack {
            return x;
        }
    }
    sorted.last().map_or(f64::NAN, |p| p.0)
}

/// The median: the middle value, or the mean of the two middle ones when exactly half of the
/// frequency is at or below one of them.
pub fn median(sorted: &[(f64, f64)], count: f64) -> f64 {
    let (half, slack) = (0.5 * count, 1e-9 * count);
    let mut below = 0.0;
    for (index, &(x, n)) in sorted.iter().enumerate() {
        below += n;
        if below >= half - slack {
            return match sorted.get(index + 1) {
                Some(next) if libm::fabs(below - half) <= slack => 0.5 * (x + next.0),
                _ => x,
            };
        }
    }
    f64::NAN
}

pub fn clear_cell(rows: &mut Vec<[f64; 2]>, row: usize, side: usize) -> bool {
    let Some(cells) = rows.get_mut(row).filter(|cells| !cells[side].is_nan()) else {
        return false;
    };
    cells[side] = f64::NAN;
    if cells.iter().all(|cell| cell.is_nan()) {
        rows.remove(row);
    }
    true
}

/// The bin of a histogram that x is in. An x on an edge belongs to the bin on its right, also when
/// rounding puts it just below: (1.7 - 1.5) / 0.05 is 3.9999999999999996.
pub fn bin(x: f64, start: f64, width: f64) -> f64 {
    let at = (x - start) / width;
    let near = libm::round(at);
    if libm::fabs(at - near) <= 1e-9 * near.abs().max(1.0) {
        near
    } else {
        libm::floor(at)
    }
}

fn mean(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let first = values.clone().next().unwrap_or(f64::NAN);
    if values.clone().all(|v| v == first) {
        return first;
    }
    values.clone().sum::<f64>() / values.count() as f64
}

pub fn points(rows: &[[f64; 2]]) -> Vec<(f64, f64)> {
    rows.iter()
        .filter(|row| row[0].is_finite() && row[1].is_finite())
        .map(|row| (row[0], row[1]))
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct TwoVar {
    pub covariance: f64,
    pub r: f64,
}

pub fn two_var(points: &[(f64, f64)]) -> Result<TwoVar, Error> {
    if points.len() < 2 {
        return Err(Error::NotEnough);
    }
    let n = points.len() as f64;
    let mx = mean(points.iter().map(|p| p.0));
    let my = mean(points.iter().map(|p| p.1));
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for &(x, y) in points {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx) * (x - mx);
        syy += (y - my) * (y - my);
    }
    Ok(TwoVar {
        covariance: sxy / n,
        r: sxy / libm::sqrt(sxx * syy),
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Model {
    #[default]
    Linear,
    Quadratic,
    Cubic,
    Quartic,
    Exponential,
    Power,
    Logarithmic,
}

impl Model {
    pub const ALL: [Model; 7] = [
        Model::Linear,
        Model::Quadratic,
        Model::Cubic,
        Model::Quartic,
        Model::Exponential,
        Model::Power,
        Model::Logarithmic,
    ];

    pub fn equation(self) -> &'static str {
        match self {
            Model::Linear => "y=ax+b",
            Model::Quadratic => "y=ax²+bx+c",
            Model::Cubic => "y=ax³+bx²+cx+d",
            Model::Quartic => "y=ax^4+bx³+cx²+dx+e",
            Model::Exponential => "y=a·e^(bx)",
            Model::Power => "y=a·x^b",
            Model::Logarithmic => "y=a+b·ln(x)",
        }
    }

    fn degree(self) -> usize {
        match self {
            Model::Quadratic => 2,
            Model::Cubic => 3,
            Model::Quartic => 4,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fit {
    pub model: Model,
    pub coefficients: Vec<f64>,
    centred: Centred,
    ln_a: f64,
    pub r: Option<f64>,
    pub r2: f64,
}

impl Fit {
    pub fn eval(&self, x: f64) -> f64 {
        match self.model {
            Model::Linear | Model::Quadratic | Model::Cubic | Model::Quartic => {
                self.centred.eval(x)
            }
            // Not a·e^(bx): with years for x, a can be too large or too small for a number.
            Model::Exponential => libm::exp(self.centred.eval(x)),
            Model::Power => libm::exp(self.centred.eval(libm::log(x))),
            Model::Logarithmic => self.centred.eval(libm::log(x)),
        }
    }

    /// The first coefficient of a·e^(bx) or a·x^b when it is out of a number's range: a in
    /// a·10^n, and n.
    pub fn huge(&self) -> Option<(f64, f64)> {
        let a = self.coefficients[0];
        if self.ln_a.is_nan() || a.is_normal() {
            return None;
        }
        let log = self.ln_a / core::f64::consts::LN_10;
        let power = libm::floor(log);
        Some((libm::exp((log - power) * core::f64::consts::LN_10), power))
    }

    pub fn inverse(&self, y: f64) -> Option<f64> {
        let [constant, slope] = self.centred.coefficients[..] else {
            return None;
        };
        let y = match self.model {
            Model::Exponential | Model::Power => libm::log(y),
            _ => y,
        };
        let x = self.centred.centre + self.centred.scale * (y - constant) / slope;
        let x = match self.model {
            Model::Power | Model::Logarithmic => libm::exp(x),
            _ => x,
        };
        x.is_finite().then_some(x)
    }

    pub fn invertible(&self) -> bool {
        self.model.degree() == 1
    }
}

/// A polynomial in (x - centre) / scale, constant first: in x itself, years like 2015 to 2024
/// leave few digits.
#[derive(Clone, Debug)]
struct Centred {
    centre: f64,
    scale: f64,
    coefficients: Vec<f64>,
}

impl Centred {
    fn eval(&self, x: f64) -> f64 {
        let u = (x - self.centre) / self.scale;
        self.coefficients
            .iter()
            .rev()
            .fold(0.0, |sum, &k| sum * u + k)
    }

    fn expand(&self) -> Vec<f64> {
        let mut out: Vec<f64> = vec![0.0; self.coefficients.len()];
        for &k in self.coefficients.iter().rev() {
            for i in (0..out.len()).rev() {
                let lower = if i > 0 { out[i - 1] } else { 0.0 };
                out[i] = (lower - self.centre * out[i]) / self.scale;
            }
            out[0] += k;
        }
        out
    }
}

fn polynomial(points: &[(f64, f64)], degree: usize) -> Option<Centred> {
    let centre = mean(points.iter().map(|p| p.0));
    let level = mean(points.iter().map(|p| p.1));
    let scale = points
        .iter()
        .fold(0.0, |far: f64, p| far.max(libm::fabs(p.0 - centre)));
    let size = degree + 1;
    let mut powers = vec![0.0; 2 * degree + 1];
    let mut rhs = vec![0.0; size];
    for &(x, y) in points {
        let u = (x - centre) / scale;
        let mut p = 1.0;
        for (k, power) in powers.iter_mut().enumerate() {
            *power += p;
            if k < size {
                rhs[k] += (y - level) * p;
            }
            p *= u;
        }
    }
    let matrix: Vec<Vec<f64>> = (0..size).map(|i| powers[i..i + size].to_vec()).collect();
    let mut coefficients = linear_system(&matrix, &rhs)?;
    coefficients[0] += level;
    Some(Centred {
        centre,
        scale,
        coefficients,
    })
}

/// Fits `model` to `points` by least squares. Exponential, power and logarithmic models are
/// fitted on ln y and ln x, as the NumWorks does.
pub fn fit(model: Model, points: &[(f64, f64)]) -> Result<Fit, Error> {
    if points.is_empty() {
        return Err(Error::Empty);
    }
    let needs_x = matches!(model, Model::Power | Model::Logarithmic);
    let needs_y = matches!(model, Model::Power | Model::Exponential);
    if needs_x && points.iter().any(|p| p.0 <= 0.0) {
        return Err(Error::XPositive);
    }
    if needs_y && points.iter().any(|p| p.1 <= 0.0) {
        return Err(Error::YPositive);
    }
    let mut distinct: Vec<f64> = points.iter().map(|p| p.0).collect();
    librecalc_numeric::sort_f64(&mut distinct);
    distinct.dedup();
    if distinct.len() <= model.degree() {
        return Err(Error::NotEnough);
    }
    let transformed: Vec<(f64, f64)> = points
        .iter()
        .map(|&(x, y)| match model {
            Model::Exponential => (x, libm::log(y)),
            Model::Power => (libm::log(x), libm::log(y)),
            Model::Logarithmic => (libm::log(x), y),
            _ => (x, y),
        })
        .collect();
    let centred = polynomial(&transformed, model.degree()).ok_or(Error::NotEnough)?;
    let solved = centred.expand();
    let ln_a = match model {
        Model::Exponential | Model::Power => solved[0],
        _ => f64::NAN,
    };
    let coefficients = match model {
        Model::Exponential | Model::Power => vec![libm::exp(solved[0]), solved[1]],
        Model::Logarithmic => solved,
        _ => solved.into_iter().rev().collect(),
    };
    let mut fit = Fit {
        model,
        coefficients,
        centred,
        ln_a,
        r: None,
        r2: f64::NAN,
    };
    if model == Model::Linear {
        let r = two_var(points).map_or(f64::NAN, |t| t.r);
        (fit.r, fit.r2) = (Some(r), r * r);
    } else {
        let mean = mean(points.iter().map(|p| p.1));
        let total: f64 = points.iter().map(|p| (p.1 - mean) * (p.1 - mean)).sum();
        let residual: f64 = points
            .iter()
            .map(|&(x, y)| (y - fit.eval(x)) * (y - fit.eval(x)))
            .sum();
        fit.r2 = if total > 0.0 {
            1.0 - residual / total
        } else {
            f64::NAN
        };
    }
    Ok(fit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        libm::fabs(a - b) <= 1e-9 * (1.0 + libm::fabs(b))
    }

    #[test]
    fn clearing_a_cell_keeps_the_rest_of_its_row() {
        let mut rows = vec![[11.0, f64::NAN], [12.0, 3.0]];
        assert!(!clear_cell(&mut rows, 0, 1));
        assert!(!clear_cell(&mut rows, 2, 0));
        assert_eq!(rows.len(), 2);
        assert!(clear_cell(&mut rows, 1, 1));
        assert_eq!((rows.len(), rows[1][0]), (2, 12.0));
        assert!(clear_cell(&mut rows, 1, 0));
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn quartiles() {
        let rows: Vec<[f64; 2]> = (1..=8).map(|x| [x as f64, f64::NAN]).collect();
        let s = one_var(&rows).unwrap();
        assert!(close(s.q1, 2.0) && close(s.median, 4.5) && close(s.q3, 6.0));
        let rows = [[1.0, 3.0], [2.0, 1.0], [5.0, 4.0]];
        let s = one_var(&rows).unwrap();
        assert!(
            close(s.count, 8.0) && close(s.median, 3.5) && close(s.q1, 1.0) && close(s.q3, 5.0)
        );
    }

    #[test]
    fn constant_data() {
        let s = one_var(&[[0.1, f64::NAN]; 3]).unwrap();
        assert_eq!((s.mean, s.sigma, s.sample), (0.1, 0.0, 0.0));
        let flat: Vec<(f64, f64)> = (1..=5).map(|x| (x as f64, 7.0)).collect();
        for model in Model::ALL {
            let f = fit(model, &flat).unwrap();
            assert!(f.r2.is_nan() && close(f.eval(9.0), 7.0));
        }
        let f = fit(Model::Quadratic, &flat).unwrap();
        assert_eq!(f.coefficients, [0.0, 0.0, 7.0]);
    }

    #[test]
    fn values_on_an_edge_are_in_the_bin_on_its_right() {
        for k in 0..=8 {
            let x: f64 = alloc::format!("1.{}", 50 + 5 * k).parse().unwrap();
            assert_eq!(bin(x, 1.5, 0.05), f64::from(k));
        }
        assert_eq!(bin(1.699, 1.5, 0.05), 3.0);
        assert_eq!(bin(149.0, 150.0, 5.0), -1.0);
    }

    #[test]
    fn steep_growth_over_years() {
        for (factor, power) in [(2.0, -606.0), (0.7, 314.0)] {
            let points: Vec<(f64, f64)> = (0..6)
                .map(|t| (2018.0 + t as f64, 100.0 * libm::pow(factor, t as f64)))
                .collect();
            let f = fit(Model::Exponential, &points).unwrap();
            assert!(close(f.r2, 1.0) && close(f.eval(2021.0), points[3].1));
            assert!(close(f.inverse(points[4].1).unwrap(), 2022.0));
            assert_eq!(f.huge().unwrap().1, power);
        }
        let f = fit(Model::Power, &[(1.0, 1.0), (4.0, 2.0), (16.0, 4.0)]).unwrap();
        assert!(f.inverse(-2.0).is_none() && close(f.inverse(2.0).unwrap(), 4.0));
        assert!(f.huge().is_none());
    }

    #[test]
    fn fits() {
        let line: Vec<(f64, f64)> = (0..5).map(|x| (x as f64, 2.0 * x as f64 + 1.0)).collect();
        let f = fit(Model::Linear, &line).unwrap();
        assert!(close(f.coefficients[0], 2.0) && close(f.coefficients[1], 1.0) && close(f.r2, 1.0));
        let growth: Vec<(f64, f64)> = (0..5)
            .map(|x| (x as f64, 3.0 * libm::exp(0.5 * x as f64)))
            .collect();
        let f = fit(Model::Exponential, &growth).unwrap();
        assert!(close(f.coefficients[0], 3.0) && close(f.coefficients[1], 0.5));
        assert_eq!(fit(Model::Power, &line).unwrap_err(), Error::XPositive);
        let years = |f: fn(f64) -> f64| -> Vec<(f64, f64)> {
            (2015..=2024)
                .map(|x| (x as f64, f(x as f64 - 2020.0)))
                .collect()
        };
        let f = fit(Model::Linear, &years(|t| 17e6 + 1e5 * t)).unwrap();
        assert!(close(f.coefficients[0], 1e5) && close(f.eval(2030.0), 18e6));
        let f = fit(Model::Quadratic, &years(|t| t * t + 3.0 * t + 5.0)).unwrap();
        assert!(close(f.coefficients[0], 1.0) && close(f.coefficients[1], -4037.0));
        assert!(close(f.coefficients[2], 4074345.0) && close(f.r2, 1.0));
        let f = fit(Model::Quartic, &years(|t| t * t * t * t - t)).unwrap();
        assert!(close(f.eval(2025.0), 620.0) && close(f.r2, 1.0));
        let f = fit(Model::Exponential, &years(|t| 3.0 * libm::exp(0.02 * t))).unwrap();
        assert!(close(f.eval(2025.0), 3.0 * libm::exp(0.1)));
        let waves = [(4e-7, 1.0), (5e-7, 3.0), (6e-7, 5.0)];
        assert!(close(
            fit(Model::Linear, &waves).unwrap().coefficients[0],
            2e7
        ));
    }
}
