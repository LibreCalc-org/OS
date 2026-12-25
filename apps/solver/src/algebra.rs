// SPDX-License-Identifier: GPL-3.0-only

use alloc::{format, string::String, vec::Vec};
pub use librecalc_numeric::roots::Complex;
use librecalc_numeric::{format, roots::complex_roots, solve};

pub fn complex_text(z: Complex, digits: usize) -> String {
    let size = libm::fabs(z.im);
    let im = if size == 1.0 {
        String::new()
    } else {
        format(size, digits)
    };
    match (z.re == 0.0, z.im == 0.0) {
        (_, true) => format(z.re, digits),
        (true, false) => format!("{}{im}i", if z.im < 0.0 { "-" } else { "" }),
        (false, false) => {
            let sign = if z.im < 0.0 { '-' } else { '+' };
            format!("{}{sign}{im}i", format(z.re, digits))
        }
    }
}

/// `x` rounded to an integer when it is one up to rounding errors (but not to 0: a tiny `x` may
/// be right).
pub fn snap(x: f64) -> f64 {
    let n = libm::round(x);
    if n != 0.0 && libm::fabs(x - n) <= 1e-9 * libm::fabs(x) {
        n + 0.0
    } else {
        x
    }
}

/// Every root of the polynomial with these coefficients (constant first, the last one not 0),
/// with its multiplicity: real ones first, ascending, then conjugate pairs, `+` first.
/// Near-integers are rounded.
pub fn polynomial_roots(c: &[f64]) -> Vec<(Complex, usize)> {
    let c: Vec<Complex> = c.iter().map(|&k| Complex::new(k, 0.0)).collect();
    let mut roots = complex_roots(&c);
    for (z, _) in &mut roots {
        *z = Complex::new(snap(z.re), snap(z.im));
    }
    // Conjugates exactly: each one below the axis mirrors the one above it.
    let upper: Vec<(Complex, usize)> = roots.iter().copied().filter(|(z, _)| z.im > 0.0).collect();
    if upper.len() == roots.iter().filter(|(z, _)| z.im < 0.0).count() {
        roots.retain(|(z, _)| z.im == 0.0);
        roots.extend(upper.into_iter().flat_map(|(z, m)| [(z, m), (z.conj(), m)]));
    }
    roots.sort_unstable_by(|(a, _), (b, _)| {
        (a.im != 0.0)
            .cmp(&(b.im != 0.0))
            .then(a.re.total_cmp(&b.re))
            .then(b.im.abs().total_cmp(&a.im.abs()))
            .then(b.im.total_cmp(&a.im))
    });
    roots
}

pub fn rank(rows: &[Vec<f64>]) -> usize {
    // Each row scaled to its largest entry, so that equations of different sizes, like
    // 2E11·x = 1 and y = 2, are judged alike.
    let mut a: Vec<Vec<f64>> = rows
        .iter()
        .map(|row| {
            let size = row.iter().fold(0.0f64, |m, &v| m.max(libm::fabs(v)));
            let size = if size > 0.0 { size } else { 1.0 };
            row.iter().map(|v| v / size).collect()
        })
        .collect();
    let columns = a.first().map_or(0, Vec::len);
    let mut rank = 0;
    for col in 0..columns {
        if rank == a.len() {
            break;
        }
        let pivot = (rank..a.len())
            .max_by(|&i, &j| libm::fabs(a[i][col]).total_cmp(&libm::fabs(a[j][col])))
            .unwrap_or(rank);
        if libm::fabs(a[pivot][col]) <= 1e-10 {
            continue;
        }
        a.swap(rank, pivot);
        for row in rank + 1..a.len() {
            let factor = a[row][col] / a[rank][col];
            for k in col..columns {
                a[row][k] -= factor * a[rank][k];
            }
        }
        rank += 1;
    }
    rank
}

#[derive(PartialEq, Debug)]
pub enum System {
    Unique(Vec<f64>),
    None,
    Infinite,
}

pub fn linear_system(matrix: &[Vec<f64>], rhs: &[f64]) -> System {
    let augmented: Vec<Vec<f64>> = matrix
        .iter()
        .zip(rhs)
        .map(|(row, &b)| row.iter().copied().chain([b]).collect())
        .collect();
    let (r, ra) = (rank(matrix), rank(&augmented));
    if r == rhs.len() {
        if let Some(x) =
            solve::linear_system(matrix, rhs).filter(|x| x.iter().all(|v| v.is_finite()))
        {
            return System::Unique(x.into_iter().map(snap).collect());
        }
    }
    if ra > r {
        System::None
    } else {
        System::Infinite
    }
}

pub const SAMPLES: usize = 2000;

pub fn solutions(f: &mut dyn FnMut(f64) -> f64, a: f64, b: f64, limit: usize) -> Vec<f64> {
    let mut found = solve::roots(f, a, b, SAMPLES, limit);
    let step = (b - a) / SAMPLES as f64;
    let mut sizes: Vec<f64> = (0..=SAMPLES)
        .map(|i| libm::fabs(f(a + step * i as f64)))
        .filter(|v| v.is_finite())
        .collect();
    librecalc_numeric::sort_f64(&mut sizes);
    let typical = sizes.get(sizes.len() / 2).copied().unwrap_or(1.0);
    let tolerance = 1e-9 * (1.0 + typical);
    for (x, y) in solve::extrema(&mut |x| libm::fabs(f(x)), a, b, SAMPLES, false, limit) {
        if found.len() >= limit {
            break;
        }
        if y <= tolerance && !found.iter().any(|r| libm::fabs(r - x) <= 2.0 * step) {
            found.push(x);
        }
    }
    librecalc_numeric::sort_f64(&mut found);
    found
        .into_iter()
        .map(|x| {
            let n = snap(x);
            if n != x && libm::fabs(f(n)) <= libm::fabs(f(x)) {
                n
            } else {
                x
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn equations_of_different_sizes_have_a_unique_solution() {
        let matrix = [vec![2e11, 0.0], vec![0.0, 1.0]];
        let System::Unique(x) = linear_system(&matrix, &[1.0, 2.0]) else {
            panic!("not unique");
        };
        assert!((x[0] - 5e-12).abs() < 1e-20 && x[1] == 2.0);
        let singular = [vec![1.0, 2.0], vec![2.0, 4.0]];
        assert_eq!(linear_system(&singular, &[1.0, 2.0]), System::Infinite);
        assert_eq!(linear_system(&singular, &[1.0, 3.0]), System::None);
    }
}
