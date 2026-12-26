// SPDX-License-Identifier: GPL-3.0-only

use alloc::{format, string::String, vec, vec::Vec};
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

#[derive(PartialEq, Debug)]
pub enum System {
    Unique(Vec<f64>),
    None,
    Infinite,
}

pub fn linear_system(matrix: &[Vec<f64>], rhs: &[f64]) -> System {
    let n = rhs.len();
    let mut a: Vec<Vec<f64>> = matrix
        .iter()
        .zip(rhs)
        .map(|(row, &b)| row.iter().copied().chain([b]).collect())
        .collect();
    let scales = solve::equilibrate(&mut a, n);
    // The size of the numbers behind each right-hand side, to tell a 0 from what rounding leaves.
    let mut sizes: Vec<f64> = a.iter().map(|row| libm::fabs(row[n])).collect();
    let mut order: Vec<usize> = (0..n).collect();
    let mut rank = 0;
    while rank < n {
        let (mut row, mut col) = (rank, rank);
        for i in rank..n {
            for j in rank..n {
                if libm::fabs(a[i][j]) > libm::fabs(a[row][col]) {
                    (row, col) = (i, j);
                }
            }
        }
        if !(libm::fabs(a[row][col]) > 1e-13) {
            break;
        }
        a.swap(rank, row);
        sizes.swap(rank, row);
        order.swap(rank, col);
        a.iter_mut().for_each(|row| row.swap(rank, col));
        for i in rank + 1..n {
            let factor = a[i][rank] / a[rank][rank];
            for j in rank..=n {
                a[i][j] -= factor * a[rank][j];
            }
            sizes[i] += libm::fabs(factor) * sizes[rank];
        }
        rank += 1;
    }
    if (rank..n).any(|i| libm::fabs(a[i][n]) > 1e-12 * sizes[i]) {
        return System::None;
    }
    if rank < n {
        return System::Infinite;
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let known: f64 = (i + 1..n).map(|j| a[i][j] * x[order[j]]).sum();
        x[order[i]] = (a[i][n] - known) / a[i][i];
    }
    System::Unique(
        x.iter()
            .zip(scales)
            .map(|(x, scale)| snap(x * scale))
            .collect(),
    )
}

const SAMPLES: usize = 2000;

pub fn solutions(f: &mut dyn FnMut(f64) -> f64, a: f64, b: f64, limit: usize) -> Vec<(f64, f64)> {
    let roots = solve::roots(f, a, b, SAMPLES, limit);
    // (x+1)² - x² - 2x - 1 isn't exactly 0 everywhere.
    let mut rounding: f64 = 0.0;
    for i in 0..=50 {
        let x = a + (b - a) * f64::from(i) / 50.0;
        let ulp = f64::EPSILON * libm::fabs(x);
        let (y, beside) = (f(x), f(x + ulp));
        if y.is_finite() && beside.is_finite() {
            rounding = rounding.max(libm::fabs(y - beside));
        }
    }
    let mut zero_between = |from: f64, to: f64| {
        to > from
            && (1..16)
                .all(|i| libm::fabs(f(from + (to - from) * f64::from(i) / 16.0)) <= 16.0 * rounding)
    };
    let mut found: Vec<(f64, f64)> = Vec::new();
    let mut last = a;
    for (index, &x) in roots.iter().enumerate() {
        if zero_between(last, x) {
            match found.last_mut() {
                Some(range) if index > 0 => range.1 = x,
                _ => found.push((last, x)),
            }
        } else {
            found.push((x, x));
        }
        last = x;
    }
    if zero_between(last, b) {
        match found.last_mut() {
            Some(range) => range.1 = b,
            None => found.push((a, b)),
        }
    }
    for (from, to) in &mut found {
        if from != to {
            continue;
        }
        let n = snap(*from);
        if n != *from && libm::fabs(f(n)) <= libm::fabs(f(*from)) {
            (*from, *to) = (n, n);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_in_order() {
        let i = |im| Complex::new(0.0, im);
        assert_eq!(
            polynomial_roots(&[4.0, -8.0, 5.0, -2.0, 1.0]),
            [(Complex::new(1.0, 0.0), 2), (i(2.0), 1), (i(-2.0), 1)]
        );
    }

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

    #[test]
    fn systems_with_large_and_small_numbers() {
        let solve = |matrix: &[[f64; 3]], rhs: &[f64]| {
            let matrix: Vec<Vec<f64>> =
                matrix.iter().map(|row| row[..rhs.len()].to_vec()).collect();
            linear_system(&matrix, rhs)
        };
        let two = [[1.0, 1.0, 0.0], [1.0, -1.0, 0.0]];
        assert_eq!(solve(&two, &[3e12, 1e12]), System::Unique(vec![2e12, 1e12]));
        let same = [[1.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        assert_eq!(solve(&same, &[1e11, 2e11]), System::None);
        assert_eq!(solve(&same, &[1e11, 1e11]), System::Infinite);
        assert_eq!(solve(&[[0.0; 3]; 2], &[0.0, 0.0]), System::Infinite);
        assert_eq!(solve(&[[0.0; 3]; 2], &[0.0, 1.0]), System::None);
        assert_eq!(
            solve(&[[0.1, 0.2, 0.0], [0.3, 0.6, 0.0]], &[0.1, 0.3]),
            System::Infinite
        );
        let parabola = [2010.0, 2015.0, 2020.0].map(|x| [x * x, x, 1.0]);
        let System::Unique(x) = solve(&parabola, &[5.0, 8.0, 16.0]) else {
            panic!("not unique");
        };
        assert!((x[0] - 0.1).abs() < 1e-9);
    }

    #[test]
    fn ranges_of_solutions() {
        let find = |f: &mut dyn FnMut(f64) -> f64| solutions(f, -10.0, 10.0, 100);
        assert_eq!(
            find(&mut |x| (x + 1.0) * (x + 1.0) - (x * x + 2.0 * x + 1.0)),
            [(-10.0, 10.0)]
        );
        assert_eq!(find(&mut |_| 0.0), [(-10.0, 10.0)]);
        assert_eq!(
            find(&mut |x: f64| x.sin().powi(2) + x.cos().powi(2) - 1.0),
            [(-10.0, 10.0)]
        );
        assert_eq!(find(&mut |x: f64| x.abs() - x), [(0.0, 10.0)]);
        assert_eq!(find(&mut |x: f64| x.abs() + x), [(-10.0, 0.0)]);
        assert_eq!(
            find(&mut |x| x * x * x - x),
            [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)]
        );
        assert_eq!(find(&mut |x| x * x + 1.0), []);
        assert_eq!(find(&mut |x| x * x - 6.0 * x + 9.0), [(3.0, 3.0)]);
        assert_eq!(find(&mut |x: f64| (20.0 * x).sin()).len(), 100);
        assert_eq!(find(&mut |x| 1e-20 * (x * x + 1.0)), []);
    }
}
