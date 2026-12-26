// SPDX-License-Identifier: GPL-3.0-only

use alloc::{vec, vec::Vec};
use core::ops::Range;
use librecalc_shared::shared;

type Function<'a> = &'a mut dyn FnMut(f64) -> f64;

fn noise(f: Function, x: f64) -> f64 {
    let ulp = f64::EPSILON * libm::fabs(x);
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for k in -4..=4 {
        let y = f(x + f64::from(k) * ulp);
        (low, high) = (low.min(y), high.max(y));
    }
    high - low
}

/// Moves `x`, where `f` is about lowest between `a` and `b`, to where its slope is 0: the lowest
/// value itself only tells half of the digits.
fn flatten(f: Function, a: f64, b: f64, x: f64) -> f64 {
    let h = (1e-3 * (1.0 + libm::fabs(x))).min((b - a) / 16.0);
    let around = (1e-4 * (1.0 + libm::fabs(x))).min((b - a) / 4.0);
    let mut slope = |x: f64| 8.0 * (f(x + h) - f(x - h)) - (f(x + 2.0 * h) - f(x - 2.0 * h));
    let (from, to) = (x - around, x + around);
    let (left, right) = (slope(from), slope(to));
    if !(left < 0.0 && right > 0.0) {
        return x;
    }
    let flat = bisect(&mut slope, from, to, left);
    let (y, least) = (f(flat), f(x));
    let rise = f(from).max(f(to)) - least;
    if y - least > 1e-6 * rise + 4.0 * noise(f, x) {
        return x;
    }
    if libm::fabs(flat) < 1e-9 && f(0.0) <= y {
        0.0
    } else {
        flat
    }
}

/// `root`, or the middle of a double root there: rounding gives those many zeros near each other.
fn settle(f: Function, root: f64, h: f64) -> f64 {
    let (left, right) = (f(root - h), f(root + h));
    if !(left * right > 0.0) {
        return root;
    }
    let sign = if left < 0.0 { -1.0 } else { 1.0 };
    let flat = flatten(&mut |x| sign * f(x), root - h, root + h, root);
    if libm::fabs(f(flat)) <= 16.0 * noise(f, flat) {
        flat
    } else {
        root
    }
}

fn edge(holds: &mut dyn FnMut(f64) -> bool, mut inside: f64, mut outside: f64) -> f64 {
    for _ in 0..1100 {
        let m = if inside.min(outside) < 0.0 && 0.0 < inside.max(outside) {
            0.0
        } else {
            0.5 * (inside + outside)
        };
        if m == inside || m == outside {
            break;
        }
        if holds(m) {
            inside = m;
        } else {
            outside = m;
        }
    }
    inside
}

/// Up to `limit` roots of `f`, found from `samples` steps between `a` and `b`. Where `f` is 0 over a
/// range, its ends.
#[shared("librecalc_solve_roots")]
pub fn roots(f: Function, a: f64, b: f64, samples: usize, limit: usize) -> Vec<f64> {
    let samples = samples.max(2);
    let step = (b - a) / samples as f64;
    let at = |i: usize| if i == samples { b } else { a + step * i as f64 };
    let mut found = Vec::new();
    let (mut x0, mut y0) = (a, f(a));
    let mut previous: Option<(f64, f64)> = None;
    let mut zeros = (y0 == 0.0).then_some((a, None));
    for i in 1..=samples {
        if found.len() >= limit {
            break;
        }
        let x1 = at(i);
        let y1 = f(x1);
        if y1 == 0.0 {
            if zeros.is_none() {
                zeros = Some((x1, y0.is_finite().then_some(x0)));
            }
            if i < samples {
                previous = None;
                (x0, y0) = (x1, y1);
                continue;
            }
        }
        if let Some((start, before)) = zeros.take() {
            let end = if y1 == 0.0 { x1 } else { x0 };
            let after = (y1 != 0.0 && y1.is_finite()).then_some(x1);
            zero_range(f, start..end, before, after, step, &mut found);
            if y1 == 0.0 {
                break;
            }
            x0 = end + (x1 - end) * 1e-4;
            y0 = f(x0);
            previous = None;
        }
        if y0.is_finite() && y1.is_finite() && (y0 < 0.0) != (y1 < 0.0) {
            let root = bisect(f, x0, x1, y0);
            // A sign change across a pole (1/x at 0) or a jump isn't a root.
            let y = libm::fabs(f(root));
            let near = 1e-6 * step;
            let beside = libm::fabs(f(root - near)).min(libm::fabs(f(root + near)));
            if y <= 1e-6 * libm::fabs(y0).min(libm::fabs(y1)) || y <= 0.1 * beside {
                found.push(settle(f, root, 0.5 * step));
            }
        } else if y0.is_finite() != y1.is_finite() {
            let (inside, outside) = if y0.is_finite() { (x0, x1) } else { (x1, x0) };
            let end = edge(&mut |x| f(x).is_finite(), inside, outside);
            // √x starts at 0 in 0; x·ln(x) only nears it.
            let y = libm::fabs(f(end));
            let beside = libm::fabs(f(end + (inside - end) * 1e-2));
            if y == 0.0 && beside > 0.0 || libm::fabs(end) > 1e-300 && y <= 1e-5 * beside {
                found.push(end);
            }
        }
        if let Some((x_left, y_left)) = previous
            && y1.is_finite()
        {
            let sizes = [y_left, y0, y1].map(libm::fabs);
            if (y_left < 0.0) == (y0 < 0.0)
                && (y0 < 0.0) == (y1 < 0.0)
                && sizes[1] <= sizes[0]
                && sizes[1] <= sizes[2]
                && sizes[0] + sizes[2] > 2.0 * sizes[1]
            {
                // A root can touch the axis without changing sign.
                let sign = if y0 < 0.0 { -1.0 } else { 1.0 };
                let mut size = |x: f64| sign * f(x);
                let root = golden(&mut size, x_left, x1);
                let root = flatten(&mut size, x_left, x1, root);
                let least = size(root);
                let y = libm::fabs(least);
                if y.is_finite() && least < 0.0 && y > 16.0 * noise(f, root) {
                    for (from, y) in [(x_left, y_left), (x1, y1)] {
                        found.push(bisect(f, from, root, y));
                    }
                } else if y <= 1e-6 * sizes[0].min(sizes[2]) && y <= 16.0 * noise(f, root) {
                    found.push(root);
                }
            }
        }
        previous = (y0.is_finite() && y0 != 0.0).then_some((x0, y0));
        (x0, y0) = (x1, y1);
    }
    crate::sort_f64(&mut found);
    found.dedup_by(|a, b| libm::fabs(*a - *b) <= libm::fabs(step) * 1e-3);
    found
}

/// Adds the root in `zeros`, or the ends of the range when `f` is 0 over more than a point.
/// `before` and `after` are points around it where `f` isn't 0.
fn zero_range(
    f: Function,
    zeros: Range<f64>,
    before: Option<f64>,
    after: Option<f64>,
    step: f64,
    found: &mut Vec<f64>,
) {
    let mut is_zero = |x: f64| f(x) == 0.0;
    let from = before.map(|before| edge(&mut is_zero, zeros.start, before));
    let to = after.map(|after| edge(&mut is_zero, zeros.end, after));
    let width = to.unwrap_or(zeros.end) - from.unwrap_or(zeros.start);
    let size = 1.0 + libm::fabs(zeros.start);
    if width <= 1e-6 * size {
        found.push(if width <= 1e-14 * size {
            zeros.start
        } else {
            settle(f, zeros.start, 0.5 * step)
        });
        return;
    }
    for (end, outside) in [(from, before), (to, after)] {
        if let (Some(end), Some(outside)) = (end, outside) {
            // e^x isn't 0 at -750: it is too small for a double.
            let beside = f(end + (outside - end) * 1e-9);
            if !(libm::fabs(beside) < 1e-280) {
                found.push(end);
            }
        }
    }
}

#[shared("librecalc_solve_bisect")]
pub fn bisect(f: Function, mut a: f64, mut b: f64, mut fa: f64) -> f64 {
    for _ in 0..200 {
        // Splitting at 0 first finds a root there exactly, not at 1E-61.
        let m = if a.min(b) < 0.0 && 0.0 < a.max(b) {
            0.0
        } else {
            0.5 * (a + b)
        };
        if m <= a.min(b) || m >= a.max(b) {
            break;
        }
        let fm = f(m);
        if fm == 0.0 {
            return m;
        }
        if (fm < 0.0) == (fa < 0.0) {
            (a, fa) = (m, fm);
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}

#[shared("librecalc_solve_extrema")]
pub fn extrema(
    f: Function,
    a: f64,
    b: f64,
    samples: usize,
    maximum: bool,
    limit: usize,
) -> Vec<(f64, f64)> {
    let sign = if maximum { -1.0 } else { 1.0 };
    let mut g = |x: f64| sign * f(x);
    let samples = samples.max(3);
    let step = (b - a) / samples as f64;
    let at = |i: usize| a + step * i as f64;
    let ys: Vec<f64> = (0..=samples).map(|i| g(at(i))).collect();
    let mut found = Vec::new();
    let mut start = 0;
    for i in 1..samples {
        if found.len() >= limit {
            break;
        }
        if ys[i] != ys[i - 1] {
            start = i;
        }
        let (m, r) = (ys[i], ys[i + 1]);
        let Some(l) = start.checked_sub(1).map(|before| ys[before]) else {
            continue;
        };
        if !(l.is_finite() && m.is_finite() && r.is_finite() && l > m && m < r) {
            continue;
        }
        let x = if i > start + 1 {
            let (from, to) = (at(start), at(i));
            if from <= 0.0 && 0.0 <= to {
                0.0
            } else {
                0.5 * (from + to)
            }
        } else {
            let (from, to) = (at(start - 1), at(i + 1));
            let x = golden(&mut g, from, to);
            flatten(&mut g, from, to, x)
        };
        let y = g(x);
        let rise = l.min(r) - y;
        let rounding = 1e-14 * (libm::fabs(l) + libm::fabs(r)) + 8.0 * noise(&mut g, x);
        if !y.is_finite() || y > m || rise <= rounding {
            continue;
        }
        // Towards a pole f keeps falling.
        let near = 1e-4 * step;
        if g(x - near).min(g(x + near)) - y > 0.5 * rise {
            continue;
        }
        found.push((x, sign * y));
    }
    found
}

#[shared("librecalc_solve_golden")]
pub fn golden(f: Function, mut a: f64, mut b: f64) -> f64 {
    const R: f64 = 0.618_033_988_749_894_8;
    // A flat minimum (1 + x² is 1 within 1E-8 of 0) ends anywhere; prefer 0 when it is as low.
    let zero = a <= 0.0 && 0.0 <= b;
    let (mut c, mut d) = (b - R * (b - a), a + R * (b - a));
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..100 {
        if libm::fabs(b - a) <= 1e-12 * (1.0 + libm::fabs(a) + libm::fabs(b)) {
            break;
        }
        if fc < fd {
            (b, d, fd) = (d, c, fc);
            c = b - R * (b - a);
            fc = f(c);
        } else {
            (a, c, fc) = (c, d, fd);
            d = a + R * (b - a);
            fd = f(d);
        }
    }
    let x = 0.5 * (a + b);
    if zero && f(0.0) <= f(x) { 0.0 } else { x }
}

/// The nodes of Kronrod's rule with 15 points, from the ends in, and their weights. Every other
/// node is one of Gauss's rule with 7 points.
const NODES: [(f64, f64); 8] = [
    (0.991_455_371_120_812_6, 0.022_935_322_010_529_22),
    (0.949_107_912_342_758_5, 0.063_092_092_629_978_55),
    (0.864_864_423_359_769_1, 0.104_790_010_322_250_18),
    (0.741_531_185_599_394_4, 0.140_653_259_715_525_92),
    (0.586_087_235_467_691_1, 0.169_004_726_639_267_9),
    (0.405_845_151_377_397_2, 0.190_350_578_064_785_4),
    (0.207_784_955_007_898_47, 0.204_432_940_075_298_9),
    (0.0, 0.209_482_141_084_727_83),
];
const GAUSS: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_64,
    0.381_830_050_505_118_93,
    0.417_959_183_673_469_4,
];

struct Piece {
    from: f64,
    to: f64,
    value: f64,
    size: f64,
    error: f64,
}

fn piece(f: Function, from: f64, to: f64) -> Piece {
    let (centre, half) = (0.5 * from + 0.5 * to, 0.5 * to - 0.5 * from);
    let mut ys = [0.0; 15];
    let node = |index: usize| {
        let (x, weight) = NODES[index.min(14 - index)];
        (if index < 7 { -x } else { x }, weight)
    };
    for (index, y) in ys.iter_mut().enumerate() {
        let x = centre + half * node(index).0;
        *y = f(x);
        // sin(x)/x has a hole at 0; 1/√(1 - x²) rounds to infinity close to 1.
        let inwards = if x < centre { half } else { -half };
        for other in [x + 1e-9 * inwards, x + 1e-3 * inwards, from, to] {
            if y.is_finite() {
                break;
            }
            *y = f(other);
        }
    }
    let (mut value, mut gauss, mut size) = (0.0, 0.0, 0.0);
    for (index, y) in ys.iter().enumerate() {
        let weight = node(index).1;
        value += weight * y;
        size += weight * libm::fabs(*y);
        if index % 2 == 1 {
            gauss += GAUSS[index.min(14 - index) / 2] * y;
        }
    }
    let mean = 0.5 * value;
    let spread: f64 = (0..15)
        .map(|index| node(index).1 * libm::fabs(ys[index] - mean))
        .sum();
    let off = libm::fabs(value - gauss);
    let error = if spread > 0.0 && off.is_finite() {
        spread * libm::pow(200.0 * off / spread, 1.5).min(1.0)
    } else {
        off
    };
    Piece {
        from,
        to,
        value: value * half,
        size: size * half,
        error: error * half,
    }
}

const MAX_PIECES: usize = 1024;

/// NaN when the integral diverges or can't be found.
#[shared("librecalc_solve_integral")]
pub fn integral(f: Function, a: f64, b: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    if !(b - a).is_finite() {
        return f64::NAN;
    }
    if a > b {
        return -integral(f, b, a);
    }
    // Uneven enough not to miss a peak, and finer towards the ends and 0 of a very wide interval.
    let mut stops: Vec<f64> = (0..=40)
        .map(|i| a + (b - a) * f64::from(i) / 40.0)
        .collect();
    stops[40] = b;
    let origins = [
        Some((a, 1.0)),
        Some((b, -1.0)),
        (a < 0.0 && 0.0 < b).then_some((0.0, 1.0)),
        (a < 0.0 && 0.0 < b).then_some((0.0, -1.0)),
    ];
    for (origin, sign) in origins.into_iter().flatten() {
        let mut distance = (b - a) / 160.0;
        while distance > 1.0 {
            stops.push(origin + sign * distance);
            distance /= 8.0;
        }
        stops.push(origin);
    }
    stops.retain(|&x| a <= x && x <= b);
    crate::sort_f64(&mut stops);
    stops.dedup();
    let mut pieces: Vec<Piece> = stops
        .windows(2)
        .map(|ends| piece(f, ends[0], ends[1]))
        .collect();
    loop {
        let sum = |part: fn(&Piece) -> f64| pieces.iter().map(part).sum::<f64>();
        let (value, size, error) = (
            sum(|piece| piece.value),
            sum(|piece| piece.size),
            sum(|piece| piece.error),
        );
        if !(value + error).is_finite() {
            return f64::NAN;
        }
        // tan(x) is finite at every double, but its pieces near π/2 never get small.
        let pole = |piece: &Piece| {
            let ulps = 1e-13 * libm::fabs(piece.from).max(libm::fabs(piece.to));
            piece.to - piece.from <= ulps && piece.size > 1e-4 * size
        };
        if error <= 1e-10 * size {
            return if pieces.iter().any(pole) {
                f64::NAN
            } else {
                value
            };
        }
        let worst = (0..pieces.len())
            .max_by(|&i, &j| pieces[i].error.total_cmp(&pieces[j].error))
            .unwrap();
        let (from, to) = (pieces[worst].from, pieces[worst].to);
        let middle = 0.5 * from + 0.5 * to;
        if middle <= from || middle >= to || pieces.len() == MAX_PIECES {
            // 1/√(x - 1) is certain to 8 digits; what is left of 1/(x - 1) stays large.
            let settled = error <= 1e-4 * size && !pieces.iter().any(pole);
            return if settled { value } else { f64::NAN };
        }
        pieces[worst] = piece(f, from, middle);
        pieces.push(piece(f, middle, to));
    }
}

#[shared("librecalc_solve_derivative")]
pub fn derivative(f: Function, x: f64) -> f64 {
    let y = f(x);
    let mut sides = |h: f64| {
        let (left, right) = ((y - f(x - h)) / h, (f(x + h) - y) / h);
        (
            libm::fabs(right - left),
            libm::fabs(left) + libm::fabs(right),
        )
    };
    let h = 1e-5 * (1.0 + libm::fabs(x)).min(1e5);
    let ((far, _), (near, size)) = (sides(h), sides(h / 16.0));
    if !near.is_finite() || near > 0.5 * far && near > 1e-3 * size {
        return f64::NAN;
    }
    // Ridders' method: smaller and smaller steps, extrapolated to 0.
    const ROWS: usize = 14;
    const RATIO: f64 = 2.5;
    let mut table = [[0.0; ROWS]; ROWS];
    let (mut best, mut error) = (f64::NAN, f64::INFINITY);
    let mut h = 0.02 * (1.0 + libm::fabs(x)).min(1e5);
    let mut first = 0;
    for row in 0..ROWS {
        table[row][0] = (f(x + h) - f(x - h)) / (2.0 * h);
        h /= RATIO;
        if !table[row][0].is_finite() {
            first = row + 1;
            continue;
        }
        let mut factor = 1.0;
        for column in 1..=row - first {
            factor *= RATIO * RATIO;
            table[row][column] = table[row][column - 1]
                + (table[row][column - 1] - table[row - 1][column - 1]) / (factor - 1.0);
            let off = libm::fabs(table[row][column] - table[row][column - 1])
                .max(libm::fabs(table[row][column] - table[row - 1][column - 1]));
            if off <= error {
                (best, error) = (table[row][column], off);
            }
        }
    }
    best
}

/// Solves `matrix` · x = `rhs` (`matrix` is n rows of n numbers) by Gaussian elimination with
/// partial pivoting. None if it is singular.
#[shared("librecalc_solve_linear_system")]
pub fn linear_system(matrix: &[Vec<f64>], rhs: &[f64]) -> Option<Vec<f64>> {
    let n = rhs.len();
    if matrix.len() != n || matrix.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut a: Vec<Vec<f64>> = matrix
        .iter()
        .zip(rhs)
        .map(|(row, &b)| row.iter().copied().chain([b]).collect())
        .collect();
    let columns = equilibrate(&mut a, n);
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&i, &j| libm::fabs(a[i][col]).total_cmp(&libm::fabs(a[j][col])))?;
        if libm::fabs(a[pivot][col]) <= 1e-13 {
            return None;
        }
        a.swap(col, pivot);
        for row in col + 1..n {
            let factor = a[row][col] / a[col][col];
            for k in col..=n {
                a[row][k] -= factor * a[col][k];
            }
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (a[row][n] - sum) / a[row][row];
    }
    Some(x.iter().zip(columns).map(|(x, scale)| x * scale).collect())
}

/// Scales the rows and the first `n` columns of `a` by powers of two until their largest numbers
/// are about 1, and returns the factors of the columns.
#[shared("librecalc_solve_equilibrate")]
pub fn equilibrate(a: &mut [Vec<f64>], n: usize) -> Vec<f64> {
    let power = |largest: f64| {
        if largest > 0.0 && largest.is_finite() {
            libm::scalbn(1.0, -libm::frexp(largest).1)
        } else {
            1.0
        }
    };
    let mut columns = vec![1.0; n];
    for _ in 0..3 {
        for row in a.iter_mut() {
            let scale = power(row[..n].iter().fold(0.0, |m: f64, v| m.max(libm::fabs(*v))));
            row.iter_mut().for_each(|v| *v *= scale);
        }
        for (col, factor) in columns.iter_mut().enumerate() {
            let scale = power(
                a.iter()
                    .fold(0.0, |m: f64, row| m.max(libm::fabs(row[col]))),
            );
            a.iter_mut().for_each(|row| row[col] *= scale);
            *factor *= scale;
        }
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-7 * b.abs().max(1.0)
    }

    #[test]
    fn finds_roots_and_extrema() {
        let r = roots(&mut |x| x * x - 2.0, -3.0, 3.0, 100, 10);
        assert_eq!(r.len(), 2);
        assert!(close(r[0], -2f64.sqrt()) && close(r[1], 2f64.sqrt()));
        assert!(roots(&mut |x| 1.0 / x, -1.0, 1.0, 101, 10).is_empty());
        let m = extrema(
            &mut |x| (x - 1.0) * (x - 1.0) + 3.0,
            -5.0,
            5.0,
            50,
            false,
            5,
        );
        assert!(m.len() == 1 && close(m[0].0, 1.0) && close(m[0].1, 3.0));
        let m = extrema(&mut |x: f64| x.sin(), 0.0, 6.0, 60, true, 5);
        assert!(m.len() == 1 && close(m[0].0, core::f64::consts::FRAC_PI_2));
    }

    #[test]
    fn roots_at_edges_touching_and_false() {
        let find = |f: &mut dyn FnMut(f64) -> f64, a: f64, b: f64| roots(f, a, b, 400, 100);
        let one = |found: Vec<f64>, x: f64| found.len() == 1 && (found[0] - x).abs() < 1e-9;
        assert!(one(find(&mut |x: f64| x.sqrt(), -7.3, 8.1), 0.0));
        assert!(one(find(&mut |x: f64| (x - 1.3).sqrt(), -10.0, 10.0), 1.3));
        assert!(find(&mut |x: f64| x * x.ln(), -10.0, 0.9).is_empty());
        assert!(one(
            find(&mut |x: f64| x.sin() - 1.0, 0.0, 6.0),
            core::f64::consts::FRAC_PI_2
        ));
        assert!(one(find(&mut |x| x * x - 2.6 * x + 1.69, -10.0, 10.0), 1.3));
        assert!(one(find(&mut |x: f64| x.powi(20), -10.0, 10.0), 0.0));
        let r = find(&mut |x| (x - 3.0) * (x - 3.0) * (x - 4.0), -10.0, 10.0);
        assert!(r.len() == 2 && close(r[0], 3.0) && close(r[1], 4.0));
        assert_eq!(
            find(&mut |x| (x - 2.0) * (x - 2.5), -1000.0, 1000.0).len(),
            2
        );
        assert!(find(&mut |x: f64| x.exp(), -1000.0, 10.0).is_empty());
        assert!(find(&mut |x: f64| x.powi(20) + 1.0, -10.0, 10.0).is_empty());
        assert!(find(&mut |x: f64| x.powi(6) + 1.0, -10.0, 100.0).is_empty());
        assert!(find(&mut |x: f64| 1e-20 * (x * x + 1.0), -10.0, 10.0).is_empty());
        assert!(find(&mut |x: f64| x.floor() + 0.5, -10.0, 10.0).is_empty());
        let r = find(&mut |x: f64| x.floor(), -10.0, 10.03);
        assert!(r.len() == 2 && r[0] == 0.0 && close(r[1], 1.0));
        let r = find(&mut |x: f64| (x - 1.1).cbrt(), -10.0, 10.0);
        assert!(one(r, 1.1));
    }

    #[test]
    fn extrema_without_poles_and_steps() {
        let find =
            |f: &mut dyn FnMut(f64) -> f64, maximum| extrema(f, -10.0, 10.3, 200, maximum, 9);
        let m = find(&mut |x| x + 4.0 / x, false);
        assert!(
            m.len() == 1 && close(m[0].0, 2.0) && close(m[0].1, 4.0),
            "{m:?}"
        );
        assert!(find(&mut |x| 1.0 / (x - 1.0), true).is_empty());
        assert!(find(&mut |x| 1.0 / (x - 1.0), false).is_empty());
        assert!(find(&mut |x: f64| x.floor(), false).is_empty());
        assert!(find(&mut |x: f64| x.sin().powi(2) + x.cos().powi(2), false).is_empty());
        let m = find(&mut |x: f64| x.abs(), false);
        assert!(m.len() == 1 && m[0].0.abs() < 1e-9);
        let m = find(&mut |x: f64| (x * x).max(1.0), false);
        assert!(m.len() == 1 && m[0].1 == 1.0);
        let m = find(&mut |x: f64| (-x).max(3.0 * x), false);
        assert!(m.len() == 1 && m[0].1.abs() < 1e-9);
    }

    #[test]
    fn integrals_with_poles_and_wide_bounds() {
        let pi = core::f64::consts::PI;
        for (a, b) in [(-1.0, 2.0), (-1.0, 1.0), (-2.0, 3.0), (0.0, 1.0)] {
            assert!(integral(&mut |x| 1.0 / x, a, b).is_nan(), "{a} {b}");
            assert!(integral(&mut |x| 1.0 / (x * x), a, b).is_nan(), "{a} {b}");
        }
        assert!(integral(&mut |x| 1.0 / (x - 1.0), 0.0, 3.0).is_nan());
        assert!(integral(&mut |x: f64| x.tan(), 0.0, 3.0).is_nan());
        assert!(integral(&mut |x: f64| x.tan(), 1.0, 2.0).is_nan());
        assert!(close(integral(&mut |x: f64| x.floor(), 0.0, 3.3), 3.9));
        assert!(close(integral(&mut |x| 1.0 / (x * x), 1.0, 1e20), 1.0));
        assert!(close(integral(&mut |x: f64| (-x).exp(), 0.0, 1e99), 1.0));
        assert!(close(
            integral(&mut |x: f64| x * (-x).exp(), 0.0, 5000.0),
            1.0
        ));
        assert!(close(
            integral(&mut |x: f64| (-x * x).exp(), -1e9, 1e10),
            pi.sqrt()
        ));
        assert!(close(
            integral(&mut |x: f64| x.sin().powi(2), 0.0, 128.0 * pi),
            64.0 * pi
        ));
        assert!(close(integral(&mut |x: f64| 1.0 / x.sqrt(), 0.0, 1.0), 2.0));
        assert!(close(integral(&mut |x: f64| x.ln(), 0.0, 1.0), -1.0));
        let arc = integral(&mut |x: f64| 1.0 / (1.0 - x * x).sqrt(), -1.0, 1.0);
        assert!((arc - pi).abs() < 1e-6, "{arc}");
        assert!(close(
            integral(&mut |x: f64| x.sin() / x, 0.0, pi),
            1.851_937_051_98
        ));
        assert!(close(
            integral(&mut |x| (x * x - 1.0) / (x - 1.0), 0.0, 2.0),
            4.0
        ));
        assert!(close(integral(&mut |x| x * x, 3.0, 0.0), -9.0));
        assert_eq!(integral(&mut |_| 0.0, 0.0, 1.0), 0.0);
    }

    #[test]
    fn derivatives() {
        let d = |f: &mut dyn FnMut(f64) -> f64, x| derivative(f, x);
        assert!(d(&mut |x: f64| x.abs(), 0.0).is_nan());
        assert!(d(&mut |x| 1.0 / x, 0.0).is_nan());
        assert!(d(&mut |x: f64| x.floor(), 1.0).is_nan());
        assert!(d(&mut |x: f64| x.sqrt(), 0.0).is_nan());
        for x in [0.0, 1.0, 100.0, 1000.0, 1e5] {
            assert!(close(d(&mut |x: f64| x.sin(), x), x.cos()), "{x}");
        }
        assert!((d(&mut |x: f64| x.ln(), 2e-5) - 5e4).abs() < 1e-2);
        assert!((d(&mut |x: f64| x.ln(), 0.01) - 100.0).abs() < 1e-6);
        assert!((d(&mut |x| x * x * x, 1000.0) - 3e6).abs() < 1e-1);
        assert!((d(&mut |x: f64| x.exp(), 10.0) / 10f64.exp() - 1.0).abs() < 1e-9);
        assert_eq!(d(&mut |x| x * x, 0.0), 0.0);
        assert!(close(d(&mut |x| 3.0 * x + 1.0, 7.0), 3.0));
        assert_eq!(d(&mut |_| 5.0, 1.0), 0.0);
    }

    #[test]
    fn integrates() {
        assert!(close(integral(&mut |x| x * x, 0.0, 3.0), 9.0));
        assert!(close(
            integral(&mut |x: f64| x.sin(), 0.0, core::f64::consts::PI),
            2.0
        ));
        assert!(close(derivative(&mut |x| x * x * x, 2.0), 12.0));
        let pi = core::f64::consts::PI;
        assert!(close(
            integral(&mut |x: f64| x.sin().abs(), 0.0, 4.0 * pi),
            8.0
        ));
        let mut sin2 = |x: f64| x.sin() * x.sin();
        assert!(close(integral(&mut sin2, 0.0, 100.0 * pi), 50.0 * pi));
        let mut evaluations = 0;
        let mut x4 = |x: f64| {
            evaluations += 1;
            x.powi(4)
        };
        assert!(close(integral(&mut x4, 0.0, 1e4) / 2e19, 1.0));
        assert!(evaluations < 10_000);
    }

    #[test]
    fn solves() {
        let x = linear_system(&[vec![2.0, 1.0], vec![1.0, -1.0]], &[5.0, 1.0]).unwrap();
        assert!(close(x[0], 2.0) && close(x[1], 1.0));
        assert!(linear_system(&[vec![1.0, 2.0], vec![2.0, 4.0]], &[1.0, 2.0]).is_none());
        let x = linear_system(&[vec![1e-15, 0.0], vec![0.0, 1.0]], &[2e-15, 3.0]).unwrap();
        assert!(close(x[0], 2.0) && close(x[1], 3.0));
    }
}
