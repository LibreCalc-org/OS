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
    Infinite(Vec<Vec<f64>>),
}

pub fn linear_system(matrix: &[Vec<f64>], rhs: &[f64]) -> System {
    let (m, n) = (rhs.len(), matrix.first().map_or(0, Vec::len));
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
    while rank < n.min(m) {
        let (mut row, mut col) = (rank, rank);
        for i in rank..m {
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
        for i in rank + 1..m {
            let factor = a[i][rank] / a[rank][rank];
            for j in rank..=n {
                a[i][j] -= factor * a[rank][j];
            }
            sizes[i] += libm::fabs(factor) * sizes[rank];
        }
        rank += 1;
    }
    if (rank..m).any(|i| libm::fabs(a[i][n]) > 1e-12 * sizes[i]) {
        return System::None;
    }
    let free = n - rank;
    let mut x = vec![vec![0.0; 1 + free]; n];
    for (k, &column) in order[rank..].iter().enumerate() {
        x[column][1 + k] = 1.0 / scales[column];
    }
    for i in (0..rank).rev() {
        for k in 0..=free {
            let known: f64 = (i + 1..n).map(|j| a[i][j] * x[order[j]][k]).sum();
            let right = if k == 0 { a[i][n] } else { 0.0 };
            x[order[i]][k] = (right - known) / a[i][i];
        }
    }
    for (values, scale) in x.iter_mut().zip(scales) {
        values
            .iter_mut()
            .for_each(|value| *value = snap(*value * scale));
    }
    if free > 0 {
        System::Infinite(x)
    } else {
        System::Unique(x.into_iter().map(|values| values[0]).collect())
    }
}

type Residual<'a> = &'a dyn Fn(&[f64]) -> f64;

pub fn linear_form(f: Residual, n: usize) -> Option<(Vec<f64>, f64)> {
    let mut at = vec![0.0; n];
    let constant = f(&at);
    let mut row = Vec::new();
    for j in 0..n {
        at[j] = 1.0;
        row.push(f(&at) - constant);
        at[j] = 0.0;
    }
    let linear = [0.7, -1.9, 3.3, -6.1].iter().all(|&start| {
        let point: Vec<f64> = (0..n).map(|j| start * (1.0 + 0.37 * j as f64)).collect();
        let terms = || row.iter().zip(&point).map(|(a, x)| a * x);
        let size = terms().map(libm::fabs).sum::<f64>() + libm::fabs(constant);
        libm::fabs(f(&point) - constant - terms().sum::<f64>()) <= 1e-10 * size
    });
    linear.then_some((row, -constant))
}

pub fn polynomial_form(f: Residual) -> Option<Vec<f64>> {
    const NODES: [f64; 6] = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0];
    let mut table = NODES.map(|x| f(&[x]));
    let largest = table.iter().fold(0.0, |m: f64, y| m.max(libm::fabs(*y)));
    for order in 1..NODES.len() {
        for i in (order..NODES.len()).rev() {
            table[i] = (table[i] - table[i - 1]) / (NODES[i] - NODES[i - order]);
        }
    }
    let mut c = vec![0.0; NODES.len()];
    for i in (0..NODES.len()).rev() {
        for k in (0..c.len()).rev() {
            c[k] = if k > 0 { c[k - 1] } else { 0.0 } - NODES[i] * c[k];
        }
        c[0] += table[i];
    }
    c[0] = f(&[0.0]);
    for value in &mut c[1..] {
        if libm::fabs(*value) <= 1e-13 * largest {
            *value = 0.0;
        } else if let Some((p, q)) = ratio(*value) {
            *value = p / q;
        }
    }
    while c.len() > 1 && c.last() == Some(&0.0) {
        c.pop();
    }
    let same = [0.5, -1.5, 4.3, -5.7, 7.1].iter().all(|&x| {
        let sum = |g: fn(f64) -> f64| c.iter().rev().fold(0.0, |sum, &k| sum * g(x) + g(k));
        libm::fabs(f(&[x]) - sum(|v| v)) <= 1e-10 * sum(libm::fabs)
    });
    same.then_some(c)
}

pub fn ratio(x: f64) -> Option<(f64, f64)> {
    (1..=1000).map(f64::from).find_map(|q| {
        let p = libm::round(x * q);
        let close = libm::fabs(x * q - p) <= 1e-11 * libm::fabs(p);
        (close && p != 0.0 && libm::fabs(p) < 1e12).then_some((p, q))
    })
}

pub fn exact_text(x: f64, digits: usize) -> String {
    match ratio(x) {
        Some((p, q)) if q > 1.0 => format!("{}/{}", format(p, 15), format(q, 15)),
        _ => format(x, digits),
    }
}

const MAX_SETS: usize = 10;

pub struct Search<'a> {
    pub equations: &'a [Residual<'a>],
    pub unknowns: usize,
    pub range: (f64, f64),
}

impl Search<'_> {
    fn evaluate(&self, at: &[f64]) -> Option<(Vec<f64>, f64)> {
        let values: Vec<f64> = self.equations.iter().map(|f| f(at)).collect();
        let norm: f64 = values.iter().map(|r| r * r).sum();
        norm.is_finite().then_some((values, norm))
    }

    fn converge(&self, mut v: Vec<f64>) -> Option<Vec<f64>> {
        let n = self.unknowns;
        let (mut r, mut norm) = self.evaluate(&v)?;
        for _ in 0..60 {
            if norm < 1e-26 {
                break;
            }
            let mut slopes = Vec::with_capacity(n);
            for j in 0..n {
                let (saved, h) = (v[j], 1e-7 * libm::fabs(v[j]).max(1.0));
                v[j] = saved + h;
                let (moved, _) = self.evaluate(&v)?;
                v[j] = saved;
                let slope = moved.iter().zip(&r).map(|(a, b)| (a - b) / h);
                slopes.push(slope.collect::<Vec<f64>>());
            }
            let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
            let trace: f64 = slopes.iter().map(|slope| dot(slope, slope)).sum();
            let mut matrix: Vec<Vec<f64>> = slopes
                .iter()
                .map(|a| slopes.iter().map(|b| dot(a, b)).collect())
                .collect();
            for (j, row) in matrix.iter_mut().enumerate() {
                row[j] += 1e-14 * trace + 1e-300;
            }
            let rhs: Vec<f64> = slopes.iter().map(|slope| -dot(slope, &r)).collect();
            let step = solve::linear_system(&matrix, &rhs)?;
            let better = (0..12).find_map(|halvings| {
                let t = libm::scalbn(1.0, -halvings);
                let next: Vec<f64> = v.iter().zip(&step).map(|(x, d)| x + t * d).collect();
                let (values, size) = self.evaluate(&next).filter(|found| found.1 < norm)?;
                Some((next, values, size))
            });
            let Some((next, values, size)) = better else {
                break;
            };
            let moved: f64 = next.iter().zip(&v).map(|(a, b)| (a - b) * (a - b)).sum();
            (v, r, norm) = (next, values, size);
            if moved < 1e-30 * (1.0 + dot(&v, &v)) {
                break;
            }
        }
        (norm < 1e-18).then_some(v)
    }

    pub fn solutions(&self) -> (Vec<Vec<f64>>, bool) {
        let (n, (low, high)) = (self.unknowns, self.range);
        let per_axis = [41usize, 11, 6][n - 1];
        let near = |a: f64, b: f64, tolerance: f64| {
            libm::fabs(a - b) <= tolerance * libm::fabs(b).max(1.0)
        };
        let mut found: Vec<Vec<f64>> = Vec::new();
        for start in 0..per_axis.pow(n as u32) {
            let from = (0..n).map(|j| {
                let k = start / per_axis.pow(j as u32) % per_axis;
                let place = (k as f64 + 0.5 + 0.137 * (j + 1) as f64) / per_axis as f64;
                low + (high - low) * place
            });
            let Some(mut v) = self.converge(from.collect()) else {
                continue;
            };
            for x in &mut v {
                if near(*x, libm::round(*x), 1e-9) {
                    *x = libm::round(*x) + 0.0;
                }
            }
            let margin = |x: f64| 1e-9 * libm::fabs(x).max(1.0);
            let inside = v
                .iter()
                .all(|&x| x >= low - margin(x) && x <= high + margin(x));
            let known = found
                .iter()
                .any(|set| set.iter().zip(&v).all(|(&a, &b)| near(a, b, 1e-6)));
            if !inside || known {
                continue;
            }
            if found.len() == MAX_SETS {
                return (sorted(found), true);
            }
            found.push(v);
        }
        (sorted(found), false)
    }
}

fn sorted(mut sets: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    for end in 1..sets.len() {
        for at in (1..=end).rev() {
            if sets[at].partial_cmp(&sets[at - 1]) == Some(core::cmp::Ordering::Less) {
                sets.swap(at, at - 1);
            }
        }
    }
    sets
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
        assert_eq!(
            linear_system(&singular, &[1.0, 2.0]),
            System::Infinite(vec![vec![1.0, -2.0], vec![0.0, 1.0]])
        );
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
        let infinite = |system| matches!(system, System::Infinite(_));
        assert!(infinite(solve(&same, &[1e11, 1e11])));
        assert!(infinite(solve(&[[0.0; 3]; 2], &[0.0, 0.0])));
        assert_eq!(solve(&[[0.0; 3]; 2], &[0.0, 1.0]), System::None);
        assert!(infinite(solve(
            &[[0.1, 0.2, 0.0], [0.3, 0.6, 0.0]],
            &[0.1, 0.3]
        )));
        let parabola = [2010.0, 2015.0, 2020.0].map(|x| [x * x, x, 1.0]);
        let System::Unique(x) = solve(&parabola, &[5.0, 8.0, 16.0]) else {
            panic!("not unique");
        };
        assert!((x[0] - 0.1).abs() < 1e-9);
    }

    #[test]
    fn systems_that_are_not_square() {
        let tall = [vec![1.0, 1.0], vec![1.0, -1.0], vec![2.0, 0.0]];
        assert_eq!(
            linear_system(&tall, &[3.0, 1.0, 4.0]),
            System::Unique(vec![2.0, 1.0])
        );
        assert_eq!(linear_system(&tall, &[3.0, 1.0, 5.0]), System::None);
        let System::Infinite(x) = linear_system(&[vec![1.0, 2.0, 4.0]], &[8.0]) else {
            panic!("not infinite");
        };
        for t in [[0.0, 0.0], [1.0, 0.0], [2.0, -3.0]] {
            let at = |j: usize| x[j][0] + x[j][1] * t[0] + x[j][2] * t[1];
            assert!((at(0) + 2.0 * at(1) + 4.0 * at(2) - 8.0).abs() < 1e-12);
        }
    }

    #[test]
    fn detects_linear_and_polynomial() {
        assert_eq!(
            linear_form(&|v| 2.0 * v[0] - v[1] + 3.0, 2),
            Some((vec![2.0, -1.0], -3.0))
        );
        assert_eq!(linear_form(&|v| v[0] * v[1], 2), None);
        assert_eq!(linear_form(&|v| v[0].abs(), 1), None);
        assert_eq!(linear_form(&|v| 1.0 / v[0], 1), None);
        assert_eq!(
            polynomial_form(&|v| (v[0] - 1.0) * (v[0] + 2.0) * v[0] / 3.0),
            Some(vec![0.0, -2.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0])
        );
        assert_eq!(
            polynomial_form(&|v| v[0].powi(5) - 1e-12),
            Some(vec![-1e-12, 0.0, 0.0, 0.0, 0.0, 1.0])
        );
        assert_eq!(polynomial_form(&|v| v[0].exp()), None);
        assert_eq!(polynomial_form(&|v| v[0].sin()), None);
        assert_eq!(polynomial_form(&|v| v[0].sqrt()), None);
        assert_eq!(polynomial_form(&|v| v[0].powi(6)), None);
        assert_eq!(exact_text(-2.0 / 3.0, 10), "-2/3");
        assert_eq!(exact_text(0.5f64.sqrt(), 4), "0.7071");
    }

    #[test]
    fn solves_nonlinear_systems() {
        let solve = |equations: &[Residual], unknowns| {
            Search {
                equations,
                unknowns,
                range: (-10.0, 10.0),
            }
            .solutions()
        };
        let circle = |v: &[f64]| v[0] * v[0] + v[1] * v[1] - 25.0;
        let product = |v: &[f64]| v[0] * v[1] - 12.0;
        assert_eq!(
            solve(&[&circle, &product], 2),
            (
                vec![
                    vec![-4.0, -3.0],
                    vec![-3.0, -4.0],
                    vec![3.0, 4.0],
                    vec![4.0, 3.0]
                ],
                false
            )
        );
        let far = |v: &[f64]| v[0] + v[1] - 100.0;
        assert_eq!(solve(&[&circle, &far], 2), (vec![], false));
        let (sets, _) = solve(&[&|v| v[0].sin(), &|v| v[1] - v[0]], 2);
        assert!(sets.len() == 7 && sets[3] == [0.0, 0.0]);
        let three: [Residual; 3] = [
            &|v| v[0] + v[1] + v[2] - 6.0,
            &|v| v[0] * v[1] * v[2] - 6.0,
            &|v| v[0] * v[0] + v[1] * v[1] + v[2] * v[2] - 14.0,
        ];
        let (sets, _) = solve(&three, 3);
        assert!(sets.contains(&vec![1.0, 2.0, 3.0]) && sets.len() == 6);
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
