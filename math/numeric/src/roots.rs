// SPDX-License-Identifier: GPL-3.0-only
//! Every root of a polynomial, with its multiplicity.

use alloc::{vec, vec::Vec};
use core::ops::{Add, Div, Mul, Neg, Sub};
use librecalc_shared::shared;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Complex { re, im }
    }

    pub fn abs(self) -> f64 {
        libm::hypot(self.re, self.im)
    }

    pub fn conj(self) -> Self {
        Complex::new(self.re, -self.im)
    }

    fn times(self, k: f64) -> Self {
        Complex::new(self.re * k, self.im * k)
    }
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
}

impl Sub for Complex {
    type Output = Complex;
    fn sub(self, o: Complex) -> Complex {
        Complex::new(self.re - o.re, self.im - o.im)
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}

impl Div for Complex {
    type Output = Complex;
    fn div(self, o: Complex) -> Complex {
        let d = o.re * o.re + o.im * o.im;
        Complex::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

impl Neg for Complex {
    type Output = Complex;
    fn neg(self) -> Complex {
        Complex::new(-self.re, -self.im)
    }
}

const ZERO: Complex = Complex::new(0.0, 0.0);

/// The `k`th derivative of `c` (constant first) at `z`, over k!, and how far off it may be when
/// each coefficient is rounded to a double.
fn derivative(c: &[Complex], k: usize, z: Complex) -> (Complex, f64) {
    let (mut value, mut size) = (ZERO, 0.0);
    let radius = z.abs();
    for j in (k..c.len()).rev() {
        let choose = (0..k).fold(1.0, |product, i| product * (j - i) as f64 / (i + 1) as f64);
        value = value * z + c[j].times(choose);
        size = size * radius + c[j].abs() * choose;
    }
    (value, 3.0 * f64::EPSILON * size)
}

fn polish(c: &[Complex], k: usize, mut z: Complex) -> Complex {
    let mut size = derivative(c, k, z).0.abs();
    for _ in 0..20 {
        let slope = derivative(c, k + 1, z).0.times((k + 1) as f64);
        if size == 0.0 || slope.abs() == 0.0 {
            break;
        }
        let next = z - derivative(c, k, z).0 / slope;
        let next_size = derivative(c, k, next).0.abs();
        if !(next_size < size) {
            break;
        }
        (z, size) = (next, next_size);
    }
    z
}

/// Starting points as far from 0 as the roots are: for each piece of the upper hull of
/// ln|c[k]|, as many as it is long (Bini's method).
fn starting_points(c: &[Complex]) -> Vec<Complex> {
    let size = |k: usize| libm::log(c[k].abs());
    let mut points = Vec::new();
    let mut from = 0;
    while from + 1 < c.len() {
        let slope = |to: usize| (size(to) - size(from)) / (to - from) as f64;
        let mut to = c.len() - 1;
        for k in (from + 1..c.len()).rev() {
            if slope(k) > slope(to) {
                to = k;
            }
        }
        let radius = libm::exp(-slope(to));
        for index in 0..to - from {
            // None of them real or symmetric.
            let turn = index as f64 / (to - from) as f64 * core::f64::consts::TAU + 0.7;
            let angle = turn + from as f64;
            points.push(Complex::new(libm::cos(angle), libm::sin(angle)).times(radius));
        }
        from = to;
    }
    points
}

/// The Aberth–Ehrlich iteration.
fn iterate(c: &[Complex]) -> Vec<Complex> {
    let mut z = starting_points(c);
    let mut done = vec![false; z.len()];
    for _ in 0..200 {
        for i in 0..z.len() {
            if done[i] {
                continue;
            }
            let (value, error) = derivative(c, 0, z[i]);
            if value.abs() <= error {
                done[i] = true;
                continue;
            }
            let slope = derivative(c, 1, z[i]).0 / value;
            let others = (0..z.len())
                .filter(|&j| j != i && z[j] != z[i])
                .fold(ZERO, |sum, j| sum + Complex::new(1.0, 0.0) / (z[i] - z[j]));
            let step = Complex::new(1.0, 0.0) / (slope - others);
            if step.re.is_finite() && step.im.is_finite() {
                z[i] = z[i] - step;
                done[i] = step.abs() <= f64::EPSILON * z[i].abs();
            }
        }
        if done.iter().all(|done| *done) {
            break;
        }
    }
    z
}

/// The root of multiplicity `z.len()` that these points are, if the polynomial can't be told from
/// one that has it.
fn multiple(c: &[Complex], z: &[Complex]) -> Option<Complex> {
    let count = z.len();
    let mean = z
        .iter()
        .fold(ZERO, |sum, &z| sum + z)
        .times(1.0 / count as f64);
    // It is a simple root of the (m - 1)th derivative.
    let centre = polish(c, count - 1, mean);
    let mut error = 0.0;
    for k in 0..count {
        let (value, tolerance) = derivative(c, k, centre);
        if value.abs() > tolerance {
            return None;
        }
        error = if k == 0 { tolerance } else { error };
    }
    let slope = derivative(c, count, centre).0.abs();
    let spread = 10.0 * libm::pow(error / slope, 1.0 / count as f64);
    z.iter()
        .all(|&z| (z - centre).abs() <= spread)
        .then_some(centre)
}

#[shared("librecalc_solve_complex_roots")]
pub fn complex_roots(c: &[Complex]) -> Vec<(Complex, usize)> {
    let is_zero = |c: &&Complex| **c == ZERO;
    let mut roots = Vec::new();
    let zeros = c.iter().take_while(is_zero).count();
    let end = c.len() - c.iter().rev().take_while(is_zero).count();
    if zeros >= end || c.iter().any(|c| !c.abs().is_finite()) {
        return roots;
    }
    if zeros > 0 {
        roots.push((ZERO, zeros));
    }
    let c = &c[zeros..end];
    let degree = c.len() - 1;
    if degree == 0 {
        return roots;
    }
    // x = 2^scale y brings the roots around 1, and the coefficients in reach.
    let exponent =
        |c: Complex| libm::log(libm::fabs(c.re).max(libm::fabs(c.im))) / core::f64::consts::LN_2;
    let scale = libm::round((exponent(c[0]) - exponent(c[degree])) / degree as f64) as i32;
    let largest = (0..=degree)
        .map(|k| exponent(c[k]) + f64::from(scale) * k as f64)
        .fold(f64::MIN, f64::max) as i32;
    let scaled = |x: f64, k: usize| libm::scalbn(x, scale * k as i32 - largest);
    let c: Vec<Complex> = c
        .iter()
        .enumerate()
        .map(|(k, c)| Complex::new(scaled(c.re, k), scaled(c.im, k)))
        .collect();
    let mut points = iterate(&c);
    while let Some(first) = points.pop() {
        points.sort_unstable_by(|a, b| (*b - first).abs().total_cmp(&(*a - first).abs()));
        points.push(first);
        let (z, count) = (2..=points.len())
            .rev()
            .find_map(|m| Some((multiple(&c, &points[points.len() - m..])?, m)))
            .unwrap_or_else(|| (polish(&c, 0, first), 1));
        points.truncate(points.len() - count);
        // On an axis, when that can't be told from where it is.
        let on_axis = [Complex::new(z.re, 0.0), Complex::new(0.0, z.im)]
            .into_iter()
            .map(|near| polish_on_axis(&c, count, near))
            .find(|&near| {
                (near - z).abs() <= 1e-3 * z.abs()
                    && (0..count).all(|k| {
                        let (value, error) = derivative(&c, k, near);
                        value.abs() <= error
                    })
            });
        let z = on_axis.unwrap_or(z);
        roots.push((
            Complex::new(libm::scalbn(z.re, scale), libm::scalbn(z.im, scale)),
            count,
        ));
    }
    roots
}

fn polish_on_axis(c: &[Complex], count: usize, z: Complex) -> Complex {
    let polished = polish(c, count - 1, z);
    if z.im == 0.0 {
        Complex::new(polished.re, 0.0)
    } else {
        Complex::new(0.0, polished.im)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(c: &[f64]) -> Vec<(Complex, usize)> {
        let c: Vec<Complex> = c.iter().map(|&c| Complex::new(c, 0.0)).collect();
        let mut roots = complex_roots(&c);
        roots.sort_by(|a, b| a.0.re.total_cmp(&b.0.re).then(a.0.im.total_cmp(&b.0.im)));
        roots
    }

    #[track_caller]
    fn check(c: &[f64], expected: &[(f64, f64, usize)]) {
        let roots = real(c);
        assert_eq!(roots.len(), expected.len(), "{roots:?}");
        for (&(z, count), &(re, im, m)) in roots.iter().zip(expected) {
            let size = libm::hypot(re, im);
            assert!(
                count == m && (z - Complex::new(re, im)).abs() <= 1e-9 * size,
                "{z:?} × {count}, not {re} + {im}i × {m}"
            );
        }
    }

    #[test]
    fn repeated_roots() {
        check(
            &[0.0, -12.0, 16.0, -7.0, 1.0],
            &[(0.0, 0.0, 1), (2.0, 0.0, 2), (3.0, 0.0, 1)],
        );
        check(
            &[-35.301, 34.03, -10.3, 1.0],
            &[(2.1, 0.0, 1), (4.1, 0.0, 2)],
        );
        check(&[1.0, -6.0, 15.0, -20.0, 15.0, -6.0, 1.0], &[(1.0, 0.0, 6)]);
        check(&[1.0, 0.0, 2.0, 0.0, 1.0], &[(0.0, -1.0, 2), (0.0, 1.0, 2)]);
        check(&[0.01, -0.2, 1.0], &[(0.1, 0.0, 2)]);
    }

    #[test]
    fn small_and_large_roots() {
        let middle = (6.2e-12f64 + 3.1e-10 * 3.1e-10).sqrt();
        check(
            &[-6.2e-12, 6.2e-10, 1.0],
            &[(-3.1e-10 - middle, 0.0, 1), (middle - 3.1e-10, 0.0, 1)],
        );
        check(&[-1e-20, 0.0, 1.0], &[(-1e-10, 0.0, 1), (1e-10, 0.0, 1)]);
        check(&[1e-20, 0.0, 1.0], &[(0.0, -1e-10, 1), (0.0, 1e-10, 1)]);
        check(
            &[1.0, -(1.0 + 1e10), 1e10],
            &[(1e-10, 0.0, 1), (1.0, 0.0, 1)],
        );
        check(&[-1e300, 0.0, 1e-300], &[(-1e300, 0.0, 1), (1e300, 0.0, 1)]);
        let x = 20000f64.cbrt();
        let (re, im) = (-x / 2.0, x * 3f64.sqrt() / 2.0);
        check(
            &[-20000.0, 0.0, 0.0, 1.0],
            &[(re, -im, 1), (re, im, 1), (x, 0.0, 1)],
        );
        check(
            &[1.0 - 1e-12, -2.0, 1.0],
            &[(1.0 - 1e-6, 0.0, 1), (1.0 + 1e-6, 0.0, 1)],
        );
    }
}
