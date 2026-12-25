// SPDX-License-Identifier: GPL-3.0-only
//! Special functions, for probability distributions: about 1E-12 relative accuracy.

pub fn erf(x: f64) -> f64 {
    libm::erf(x)
}

pub fn erfc(x: f64) -> f64 {
    libm::erfc(x)
}

pub fn ln_gamma(x: f64) -> f64 {
    libm::lgamma(x)
}

pub fn gamma(x: f64) -> f64 {
    libm::tgamma(x)
}

pub fn factorial(n: f64) -> f64 {
    crate::expr::factorial(n)
}

pub fn ln_choose(n: f64, k: f64) -> f64 {
    ln_gamma(n + 1.0) - ln_gamma(k + 1.0) - ln_gamma(n - k + 1.0)
}

/// ln(1 + d) − d, without the cancellation of computing it so for small d.
fn log1pmx(d: f64) -> f64 {
    if libm::fabs(d) > 0.5 {
        return libm::log1p(d) - d;
    }
    let (mut power, mut sum) = (d, 0.0);
    for n in 2..100 {
        power *= -d;
        let term = power / f64::from(n);
        sum += term;
        if libm::fabs(term) <= libm::fabs(sum) * 1e-17 {
            break;
        }
    }
    sum
}

/// ln Γ(z) − ((z − ½) ln z − z + ½ ln 2π), for z ≥ 10.
fn stirling(z: f64) -> f64 {
    let w = 1.0 / (z * z);
    (1.0 / 12.0 - w * (1.0 / 360.0 - w * (1.0 / 1260.0 - w * (1.0 / 1680.0 - w / 1188.0)))) / z
}

const LN_SQRT_2PI: f64 = 0.918_938_533_204_672_8;

/// Iterations for the series and fractions below: they take about √a for a large a.
fn iterations(a: f64) -> usize {
    1000 + (10.0 * libm::sqrt(a)) as usize
}

/// Past this, Wilson and Hilferty's approximation of P(a, x) is closer than the series.
const GAMMA_LARGE: f64 = 1e9;

/// e⁻ˣ xᵃ / Γ(a), without subtracting the huge logarithms of a large a.
fn gamma_front(a: f64, x: f64) -> f64 {
    if a < 10.0 {
        return libm::exp(-x + a * libm::log(x) - ln_gamma(a));
    }
    libm::exp(a * log1pmx((x - a) / a) + 0.5 * libm::log(a) - LN_SQRT_2PI - stirling(a))
}

/// P(a, x) = γ(a, x) / Γ(a), and Q(a, x) = 1 − P(a, x) without the cancellation.
fn gamma_pq(a: f64, x: f64) -> (f64, f64) {
    if x.is_nan() || a <= 0.0 || x < 0.0 {
        return (f64::NAN, f64::NAN);
    }
    if x == 0.0 {
        return (0.0, 1.0);
    }
    if a > GAMMA_LARGE {
        let z = (libm::cbrt(x / a) - 1.0 + 1.0 / (9.0 * a)) * libm::sqrt(9.0 * a);
        return (normal_cdf(z), normal_cdf(-z));
    }
    if x < a + 1.0 {
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..iterations(a) {
            n += 1.0;
            term *= x / n;
            sum += term;
            if libm::fabs(term) < libm::fabs(sum) * 1e-16 {
                break;
            }
        }
        let p = (sum * gamma_front(a, x)).min(1.0);
        (p, 1.0 - p)
    } else {
        let q = gamma_q_fraction(a, x).min(1.0);
        (1.0 - q, q)
    }
}

pub fn gamma_p(a: f64, x: f64) -> f64 {
    gamma_pq(a, x).0
}

pub fn gamma_q(a: f64, x: f64) -> f64 {
    gamma_pq(a, x).1
}

fn gamma_q_fraction(a: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..iterations(a) {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        if libm::fabs(d) < TINY {
            d = TINY;
        }
        c = b + an / c;
        if libm::fabs(c) < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if libm::fabs(delta - 1.0) < 1e-16 {
            break;
        }
    }
    gamma_front(a, x) * h
}

pub fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    beta_inc_pair(a, b, x, 1.0 - x)
}

/// I_x(a, b), given x and y = 1 − x, whichever is small being exact: 1 − x loses the digits
/// of an x close to 1.
pub fn beta_inc_pair(a: f64, b: f64, x: f64, y: f64) -> f64 {
    if x.is_nan() || a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    if x == 0.0 || y == 0.0 {
        return if x == 0.0 { 0.0 } else { 1.0 };
    }
    if a >= 1e7 && b <= 1e-6 * a {
        return beta_wide(a, b, x, y).1;
    }
    if b >= 1e7 && a <= 1e-6 * b {
        return beta_wide(b, a, y, x).0;
    }
    if a.min(b) > 1e8 {
        // Wilson and Hilferty's approximation for Fisher's law.
        let ratio = libm::cbrt(x / a * (b / y));
        let (u, v) = (1.0 / (9.0 * a), 1.0 / (9.0 * b));
        return normal_cdf(((1.0 - v) * ratio - (1.0 - u)) / libm::sqrt(v * ratio * ratio + u));
    }
    let front = beta_front(a, b, x, y);
    // The fraction converges fast below this point; use the symmetry above it.
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_fraction(a, b, x) / a
    } else {
        1.0 - front * beta_fraction(b, a, y) / b
    }
}

/// 1 - I_x(a, b) and I_x(a, b) for an a so much larger than b that the gamma function has all
/// the digits.
fn beta_wide(a: f64, b: f64, x: f64, y: f64) -> (f64, f64) {
    let ln_x = if y < 0.5 {
        libm::log1p(-y)
    } else {
        libm::log(x)
    };
    gamma_pq(b, -(a + 0.5 * (b - 1.0)) * ln_x)
}

/// xᵃ yᵇ / B(a, b), without subtracting the huge logarithms of a large a or b.
fn beta_front(a: f64, b: f64, x: f64, y: f64) -> f64 {
    let ln_x = if x < 0.5 {
        libm::log(x)
    } else {
        libm::log1p(-y)
    };
    let ln_y = if y < 0.5 {
        libm::log(y)
    } else {
        libm::log1p(-x)
    };
    let (small, large) = if a < b { (a, b) } else { (b, a) };
    if large < 1e4 {
        return libm::exp(a * ln_x + b * ln_y - ln_gamma(a) - ln_gamma(b) + ln_gamma(a + b));
    }
    if small < 10.0 {
        // ln Γ(large + small) − ln Γ(large), by Stirling's formula.
        let ratio = (large - 0.5) * libm::log1p(small / large) + small * libm::log(large + small)
            - small
            + stirling(large + small)
            - stirling(large);
        return libm::exp(a * ln_x + b * ln_y - ln_gamma(small) + ratio);
    }
    // Around the mean a / (a + b), as a·ln(1 + d₁) + b·ln(1 + d₂) with a·d₁ + b·d₂ = 0.
    let (d1, d2) = ((x * b - y * a) / a, (y * a - x * b) / b);
    libm::exp(
        a * log1pmx(d1) + b * log1pmx(d2) + 0.5 * libm::log(a * b / (a + b))
            - LN_SQRT_2PI
            - stirling(a)
            - stirling(b)
            + stirling(a + b),
    )
}

fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if libm::fabs(d) < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..iterations(a.min(b)) {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if libm::fabs(d) < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if libm::fabs(c) < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if libm::fabs(d) < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if libm::fabs(c) < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if libm::fabs(delta - 1.0) < 1e-16 {
            break;
        }
    }
    h
}

pub fn normal_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / core::f64::consts::SQRT_2)
}

/// Φ⁻¹(p), for 0 < p < 1: Acklam's approximation, then one Halley step.
pub fn normal_inv(p: f64) -> f64 {
    if p.is_nan() || !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.383_577_518_672_69e2,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    let low = 0.02425;
    let x = if p < low {
        let q = libm::sqrt(-2.0 * libm::log(p));
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - low {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = libm::sqrt(-2.0 * libm::log(1.0 - p));
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    // Halley's step brings it to full precision.
    let e = normal_cdf(x) - p;
    let u = e * libm::sqrt(2.0 * core::f64::consts::PI) * libm::exp(x * x / 2.0);
    x - u / (1.0 + x * u / 2.0)
}

/// The x where the increasing `cdf` reaches `p`, between `low` and `high` (which are widened
/// while `cdf` hasn't reached `p` at them, for unbounded supports). NaN when there is none.
pub fn invert(cdf: &mut dyn FnMut(f64) -> f64, p: f64, mut low: f64, mut high: f64) -> f64 {
    if p.is_nan() || !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    while !(cdf(low) <= p) {
        if !low.is_finite() {
            return f64::NAN;
        }
        low -= (high - low).max(1.0);
    }
    while !(cdf(high) >= p) {
        if !high.is_finite() {
            return f64::NAN;
        }
        high += (high - low).max(1.0);
    }
    for _ in 0..200 {
        let mid = 0.5 * (low + high);
        if mid <= low || mid >= high {
            break;
        }
        if cdf(mid) < p {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance * b.abs().max(1e-300)
    }

    #[test]
    fn values() {
        assert!(close(normal_cdf(1.96), 0.975_002_104_851_780, 1e-12));
        assert!(close(normal_inv(0.975), 1.959_963_984_540_054, 1e-12));
        assert!(close(normal_inv(1e-10), -6.361_340_902_404_056, 1e-10));
        // Student's t CDF at 2 with 5 degrees of freedom: 1 - I_{5/(5+4)}(5/2, 1/2)/2.
        let t = 1.0 - 0.5 * beta_inc(2.5, 0.5, 5.0 / 9.0);
        assert!(close(t, 0.949_030_260_585_070_6, 1e-11));
        // χ² CDF at 3.84 with 1 degree of freedom.
        assert!(close(
            gamma_p(0.5, 3.84 / 2.0),
            0.949_956_478_751_294_9,
            1e-11
        ));
        assert!(close(gamma_p(3.0, 10.0), 0.997_230_604_284_488_3, 1e-11));
        assert!(close(ln_gamma(10.0), 12.801_827_480_081_469, 1e-12));
        assert!(close(factorial(5.0), 120.0, 1e-15));
        let v = 1e12;
        let t2 = 1.96 * 1.96;
        let tail = 0.5 * beta_inc_pair(0.5 * v, 0.5, v / (v + t2), t2 / (v + t2));
        assert!(close(tail, 1.0 - 0.975_002_104_9, 1e-8));
        assert!(close(beta_inc(5e17, 5e17, 0.5), 0.5, 1e-9));
        assert!(invert(&mut |x| 0.5 + 0.0 * x, 0.7, 0.0, 1.0).is_nan());
        let x = invert(&mut normal_cdf, 0.3, 0.0, 1.0);
        assert!(close(x, normal_inv(0.3), 1e-9));
    }
}
