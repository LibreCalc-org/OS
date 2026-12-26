// SPDX-License-Identifier: GPL-3.0-only

use librecalc_numeric::special::{
    beta_inc_pair, gamma_p, gamma_q, invert, ln_choose, ln_gamma, normal_cdf, normal_inv,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Law {
    Normal,
    Student,
    ChiSquared,
    Fisher,
    Exponential,
    Uniform,
    Binomial,
    Poisson,
    Geometric,
}

pub type Parameter = (&'static str, &'static str, &'static str);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    AtMost,
    Between,
    AtLeast,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::AtMost, Kind::Between, Kind::AtLeast];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Invalid {
    Number(usize),
    Positive(usize),
    Integer(usize),
    Probability(usize),
    Order,
}

impl Law {
    pub const ALL: [Law; 9] = [
        Law::Normal,
        Law::Student,
        Law::ChiSquared,
        Law::Fisher,
        Law::Exponential,
        Law::Uniform,
        Law::Binomial,
        Law::Poisson,
        Law::Geometric,
    ];

    pub fn discrete(self) -> bool {
        matches!(self, Law::Binomial | Law::Poisson | Law::Geometric)
    }

    pub fn parameters(self) -> &'static [Parameter] {
        match self {
            Law::Normal => &[
                ("mu", "probability.mean", "0"),
                ("sigma", "probability.deviation", "1"),
            ],
            Law::Student => &[("nu", "probability.freedom", "5")],
            Law::ChiSquared => &[("k", "probability.freedom", "3")],
            Law::Fisher => &[
                ("d1", "probability.freedom", "5"),
                ("d2", "probability.freedom", "10"),
            ],
            Law::Exponential | Law::Poisson => &[("lambda", "probability.rate", "1")],
            Law::Uniform => &[
                ("a", "probability.lower", "0"),
                ("b", "probability.upper", "1"),
            ],
            Law::Binomial => &[
                ("n", "probability.trials", "10"),
                ("p", "probability.success", "0.5"),
            ],
            Law::Geometric => &[("p", "probability.success", "0.5")],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Distribution {
    pub law: Law,
    a: f64,
    b: f64,
}

fn integer(x: f64) -> bool {
    libm::floor(x) == x
}

/// The whole number that rounding missed by a hair, as in 0.58×100 = 57.99999999999999.
pub fn whole(x: f64) -> f64 {
    let near = libm::round(x);
    if libm::fabs(x - near) <= 1e-9 * near.abs().max(1.0) {
        near
    } else {
        x
    }
}

impl Distribution {
    pub fn new(law: Law, [a, b]: [f64; 2]) -> Result<Self, Invalid> {
        let a = if law == Law::Binomial { whole(a) } else { a };
        let positive = |index: usize, value: f64| {
            if value > 0.0 && value.is_finite() {
                Ok(())
            } else {
                Err(Invalid::Positive(index))
            }
        };
        let probability = |index: usize, value: f64, zero: bool| {
            if value <= 1.0 && (value > 0.0 || zero && value == 0.0) {
                Ok(())
            } else {
                Err(Invalid::Probability(index))
            }
        };
        let count = law.parameters().len();
        if let Some(index) = [a, b][..count].iter().position(|v| !v.is_finite()) {
            return Err(Invalid::Number(index));
        }
        match law {
            Law::Normal => positive(1, b)?,
            Law::Student | Law::ChiSquared | Law::Exponential | Law::Poisson => positive(0, a)?,
            Law::Fisher => {
                positive(0, a)?;
                positive(1, b)?;
            }
            Law::Uniform if !(a < b) => return Err(Invalid::Order),
            Law::Uniform => {}
            Law::Binomial => {
                if !(a >= 0.0 && a < 1e15 && integer(a)) {
                    return Err(Invalid::Integer(0));
                }
                probability(1, b, true)?;
            }
            Law::Geometric => probability(0, a, false)?,
        }
        Ok(Distribution { law, a, b })
    }

    pub fn support(&self) -> (f64, f64) {
        let (a, b) = (self.a, self.b);
        match self.law {
            Law::Normal | Law::Student => (f64::NEG_INFINITY, f64::INFINITY),
            Law::ChiSquared | Law::Fisher | Law::Exponential | Law::Poisson => (0.0, f64::INFINITY),
            Law::Uniform => (a, b),
            Law::Binomial => (0.0, a),
            Law::Geometric if a == 1.0 => (1.0, 1.0),
            Law::Geometric => (1.0, f64::INFINITY),
        }
    }

    pub fn density(&self, x: f64) -> f64 {
        let (a, b) = (self.a, self.b);
        let (low, high) = self.support();
        if x.is_nan() {
            return f64::NAN;
        }
        if x < low || x > high || self.law.discrete() && !integer(x) {
            return 0.0;
        }
        match self.law {
            Law::Normal => {
                let z = (x - a) / b;
                libm::exp(-0.5 * z * z) / (b * libm::sqrt(2.0 * core::f64::consts::PI))
            }
            Law::Student => libm::exp(
                ln_gamma((a + 1.0) / 2.0)
                    - ln_gamma(a / 2.0)
                    - 0.5 * libm::log(a * core::f64::consts::PI)
                    - (a + 1.0) / 2.0 * libm::log1p(x * x / a),
            ),
            Law::ChiSquared => {
                let half = a / 2.0;
                if x == 0.0 {
                    return if a < 2.0 {
                        f64::INFINITY
                    } else if a == 2.0 {
                        0.5
                    } else {
                        0.0
                    };
                }
                libm::exp(
                    (half - 1.0) * libm::log(x)
                        - x / 2.0
                        - half * core::f64::consts::LN_2
                        - ln_gamma(half),
                )
            }
            Law::Fisher => {
                if x == 0.0 {
                    return if a < 2.0 {
                        f64::INFINITY
                    } else if a == 2.0 {
                        1.0
                    } else {
                        0.0
                    };
                }
                let ln_beta = ln_gamma(a / 2.0) + ln_gamma(b / 2.0) - ln_gamma((a + b) / 2.0);
                libm::exp(
                    0.5 * (a * libm::log(a * x) + b * libm::log(b)
                        - (a + b) * libm::log(a * x + b))
                        - libm::log(x)
                        - ln_beta,
                )
            }
            Law::Exponential => a * libm::exp(-a * x),
            Law::Uniform => 1.0 / (b - a),
            Law::Binomial if b == 0.0 || b == 1.0 => f64::from(x == a * b),
            Law::Binomial => {
                libm::exp(ln_choose(a, x) + x * libm::log(b) + (a - x) * libm::log1p(-b))
            }
            Law::Poisson => libm::exp(x * libm::log(a) - a - ln_gamma(x + 1.0)),
            Law::Geometric => a * libm::pow(1.0 - a, x - 1.0),
        }
    }

    pub fn cdf(&self, x: f64) -> f64 {
        let (a, b) = (self.a, self.b);
        let (low, high) = self.support();
        if x.is_nan() {
            return f64::NAN;
        }
        if x < low {
            return 0.0;
        }
        if x >= high {
            return 1.0;
        }
        let k = libm::floor(x);
        match self.law {
            Law::Normal => normal_cdf((x - a) / b),
            Law::Student => {
                let (near, far) = (a / (a + x * x), x * x / (a + x * x));
                let tail = 0.5 * beta_inc_pair(a / 2.0, 0.5, near, far);
                if x > 0.0 { 1.0 - tail } else { tail }
            }
            Law::ChiSquared => gamma_p(a / 2.0, x / 2.0),
            Law::Fisher => beta_inc_pair(a / 2.0, b / 2.0, a * x / (a * x + b), b / (a * x + b)),
            Law::Exponential => -libm::expm1(-a * x),
            Law::Uniform => (x - a) / (b - a),
            Law::Binomial => beta_inc_pair(a - k, k + 1.0, 1.0 - b, b),
            Law::Poisson => gamma_q(k + 1.0, a),
            Law::Geometric => -libm::expm1(k * libm::log1p(-a)),
        }
    }

    /// P(X > x), with all its digits also when it is close to 0.
    pub fn above(&self, x: f64) -> f64 {
        let (a, b) = (self.a, self.b);
        let (low, high) = self.support();
        if x.is_nan() {
            return f64::NAN;
        }
        if x < low {
            return 1.0;
        }
        if x >= high {
            return 0.0;
        }
        let k = libm::floor(x);
        match self.law {
            Law::Normal => normal_cdf((a - x) / b),
            Law::Student => self.cdf(-x),
            Law::ChiSquared => gamma_q(a / 2.0, x / 2.0),
            Law::Fisher => beta_inc_pair(b / 2.0, a / 2.0, b / (a * x + b), a * x / (a * x + b)),
            Law::Exponential => libm::exp(-a * x),
            Law::Uniform => (b - x) / (b - a),
            Law::Binomial => beta_inc_pair(k + 1.0, a - k, b, 1.0 - b),
            Law::Poisson => gamma_p(k + 1.0, a),
            Law::Geometric => libm::exp(k * libm::log1p(-a)),
        }
    }

    fn reaches(&self, k: f64, p: f64) -> bool {
        if p < 0.5 {
            self.cdf(k) >= p * (1.0 - 1e-12)
        } else {
            self.above(k) <= (1.0 - p) * (1.0 + 1e-12) + f64::EPSILON
        }
    }

    /// For continuous laws the x where P(X ≤ x) = p; for discrete laws the smallest k with
    /// P(X ≤ k) ≥ p. NaN unless 0 ≤ p ≤ 1.
    pub fn quantile(&self, p: f64) -> f64 {
        let (a, b) = (self.a, self.b);
        let (low, high) = self.support();
        if !(0.0..=1.0).contains(&p) {
            return f64::NAN;
        }
        if p == 0.0 {
            return low;
        }
        if p == 1.0 {
            return high;
        }
        let cdf = &mut |x| self.cdf(x);
        match self.law {
            Law::Normal => a + b * normal_inv(p),
            Law::Exponential => -libm::log1p(-p) / a,
            Law::Uniform => a + p * (b - a),
            Law::Student => invert(cdf, p, -1.0, 1.0),
            Law::ChiSquared | Law::Fisher => invert(cdf, p, 0.0, 1.0),
            Law::Geometric => {
                // Rounding can put the quotient just past a whole number the CDF reaches.
                let k = libm::ceil(libm::log1p(-p) / libm::log1p(-a)).max(1.0);
                if k > 1.0 && self.reaches(k - 1.0, p) {
                    k - 1.0
                } else {
                    k
                }
            }
            Law::Binomial | Law::Poisson => {
                // Bisection stops at a jump of the CDF, give or take rounding: settle it.
                let reached = |k: f64| self.reaches(k, p);
                let mut k = libm::ceil(invert(cdf, p, 0.0, a.max(1.0))).clamp(low, high);
                // Bounded: past 2^53, k ± 1 is k again.
                for _ in 0..64 {
                    if !(k > low && reached(k - 1.0)) {
                        break;
                    }
                    k -= 1.0;
                }
                for _ in 0..64 {
                    if !(k < high && !reached(k)) {
                        break;
                    }
                    k += 1.0;
                }
                k
            }
        }
    }

    pub fn probability(&self, kind: Kind, a: f64, b: f64) -> f64 {
        let before = if self.law.discrete() {
            libm::ceil(a) - 1.0
        } else {
            a
        };
        match kind {
            Kind::AtMost => self.cdf(a),
            Kind::AtLeast => self.above(before),
            Kind::Between if b < a => 0.0,
            Kind::Between if self.law.discrete() && libm::floor(b) == before + 1.0 => {
                self.density(libm::floor(b))
            }
            Kind::Between if self.cdf(before) > 0.5 => {
                (self.above(before) - self.above(b)).max(0.0)
            }
            Kind::Between => (self.cdf(b) - self.cdf(before)).max(0.0),
        }
    }

    pub fn lower(&self, b: f64, p: f64) -> f64 {
        let below = self.cdf(b) - p;
        if below < -1e-12 {
            return f64::NAN;
        }
        if below <= 1e-12 {
            return self.support().0;
        }
        let before = self.quantile(below);
        if self.law.discrete() && self.cdf(before) <= below + 1e-12 {
            before + 1.0
        } else {
            before
        }
    }

    pub fn bound(&self, kind: Kind, a: f64, p: f64) -> f64 {
        let discrete = self.law.discrete();
        match kind {
            Kind::AtMost => self.quantile(p),
            Kind::AtLeast => {
                let bound = self.quantile(1.0 - p);
                let next = bound + 1.0;
                if discrete && self.probability(kind, next, 0.0) >= p - 1e-12 {
                    next
                } else {
                    bound
                }
            }
            Kind::Between => {
                let before = if discrete { libm::ceil(a) - 1.0 } else { a };
                self.quantile(self.cdf(before) + p)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance * b.abs().max(1e-300)
    }

    fn law(law: Law, a: f64, b: f64) -> Distribution {
        Distribution::new(law, [a, b]).unwrap()
    }

    #[test]
    fn continuous() {
        let normal = law(Law::Normal, 0.0, 1.0);
        assert!(close(normal.cdf(1.96), 0.975_002_104_851_780, 1e-12));
        assert!(close(normal.quantile(0.975), 1.959_963_984_540_054, 1e-12));
        let student = law(Law::Student, 5.0, 0.0);
        assert!(close(student.cdf(2.0), 0.949_030_260_585_070_6, 1e-10));
        assert!(close(student.quantile(0.949_030_260_585_070_6), 2.0, 1e-9));
        assert!(close(student.density(0.0), 0.379_606_689_822_494_5, 1e-12));
        let chi = law(Law::ChiSquared, 1.0, 0.0);
        assert!(close(chi.cdf(3.84), 0.949_956_478_751_294_9, 1e-10));
        let fisher = law(Law::Fisher, 5.0, 10.0);
        assert!(close(fisher.cdf(3.325_834_530_413_011), 0.95, 1e-9));
        assert!(close(fisher.density(1.0), 0.495_479_783_486_640_4, 1e-10));
        let exponential = law(Law::Exponential, 2.0, 0.0);
        assert!(close(
            exponential.quantile(exponential.cdf(0.7)),
            0.7,
            1e-12
        ));
        let uniform = law(Law::Uniform, 2.0, 6.0);
        assert!(close(
            uniform.probability(Kind::Between, 3.0, 4.0),
            0.25,
            1e-12
        ));
    }

    #[test]
    fn upper_tails() {
        let at_least = |d: Distribution, a: f64| d.probability(Kind::AtLeast, a, 0.0);
        let normal = law(Law::Normal, 0.0, 1.0);
        for (z, p) in [
            (6.0, 9.865_876_450_376_98e-10),
            (9.0, 1.128_588_405_953_84e-19),
        ] {
            assert!(close(at_least(normal, z), p, 1e-10));
            assert!(close(normal.probability(Kind::Between, z, 40.0), p, 1e-10));
        }
        assert!(close(at_least(normal, -1.96), 0.975_002_104_851_78, 1e-12));
        let exponential = law(Law::Exponential, 1.0, 0.0);
        assert!(close(
            at_least(exponential, 20.0),
            2.061_153_622_438_558e-9,
            1e-12
        ));
        let chi = law(Law::ChiSquared, 2.0, 0.0);
        assert!(close(at_least(chi, 50.0), libm::exp(-25.0), 1e-12));
        let coins = law(Law::Binomial, 30.0, 0.25);
        assert!(close(at_least(coins, 30.0), libm::pow(0.25, 30.0), 1e-10));
        for d in [
            normal,
            chi,
            coins,
            law(Law::Student, 5.0, 0.0),
            law(Law::Fisher, 5.0, 10.0),
            law(Law::Uniform, -1.0, 9.0),
            law(Law::Poisson, 3.0, 0.0),
            law(Law::Geometric, 0.25, 0.0),
        ] {
            for x in [-2.5, 0.0, 0.7, 1.0, 3.0, 8.0] {
                assert!(close(d.cdf(x) + d.above(x), 1.0, 1e-12));
            }
        }
        let poisson = law(Law::Poisson, 3.0, 0.0);
        assert_eq!(poisson.quantile(0.999_999_999_999), 22.0);
    }

    #[test]
    fn bounds_that_rounding_missed() {
        assert_eq!(whole(0.58 * 100.0), 58.0);
        assert_eq!(whole(57.9), 57.9);
        assert!(Distribution::new(Law::Binomial, [0.29 * 100.0, 0.5]).is_ok());
    }

    #[test]
    fn discrete() {
        let binomial = law(Law::Binomial, 10.0, 0.5);
        assert!(close(binomial.cdf(3.0), 0.171_875, 1e-12));
        assert!(close(binomial.density(3.0), 0.117_187_5, 1e-12));
        assert_eq!(binomial.quantile(0.171_875), 3.0);
        assert_eq!(binomial.quantile(0.171_876), 4.0);
        assert!(close(
            binomial.probability(Kind::Between, 3.0, 3.0),
            0.117_187_5,
            1e-12
        ));
        let large = law(Law::Binomial, 2000.0, 0.3);
        let total: f64 = (0..=2000).map(|k| large.density(f64::from(k))).sum();
        assert!(close(total, 1.0, 1e-10));
        assert!(close(large.cdf(600.0), 0.511_028_618_635_815, 1e-9));
        let poisson = law(Law::Poisson, 3.0, 0.0);
        let between = poisson.probability(Kind::Between, 2.0, 4.0);
        assert!(close(between, 0.616_114_971_052_316_4, 1e-10));
        assert!(close(
            poisson.probability(Kind::AtLeast, 2.0, 0.0),
            0.800_851_726_528_544,
            1e-10
        ));
        assert_eq!(poisson.quantile(0.5), 3.0);
        let geometric = law(Law::Geometric, 0.25, 0.0);
        assert!(close(geometric.cdf(2.0), 0.4375, 1e-12));
        assert_eq!(geometric.quantile(0.4375), 2.0);
        assert_eq!(geometric.density(0.0), 0.0);
    }

    #[test]
    fn invalid() {
        assert_eq!(
            Distribution::new(Law::Normal, [0.0, 0.0]),
            Err(Invalid::Positive(1))
        );
        assert_eq!(
            Distribution::new(Law::Binomial, [2.5, 0.5]),
            Err(Invalid::Integer(0))
        );
        assert_eq!(
            Distribution::new(Law::Binomial, [3.0, 1.5]),
            Err(Invalid::Probability(1))
        );
        assert_eq!(
            Distribution::new(Law::Geometric, [0.0, 0.0]),
            Err(Invalid::Probability(0))
        );
        assert_eq!(
            Distribution::new(Law::Uniform, [1.0, 1.0]),
            Err(Invalid::Order)
        );
    }

    #[test]
    fn large_parameters() {
        // Next to the normal approximation with its skewness term.
        let poisson = law(Law::Poisson, 1e6, 0.0);
        assert!(close(poisson.cdf(999_999.0), 0.499_867, 1e-5));
        let chi = law(Law::ChiSquared, 1e7, 0.0);
        assert!(close(chi.cdf(1e7), 0.500_059_5, 1e-6));
        let student = law(Law::Student, 1e15, 0.0);
        assert!(close(student.cdf(-1.0), 0.158_655_253_931_457, 1e-9));
        let binomial = law(Law::Binomial, 1e7, 0.3);
        assert!(close(binomial.cdf(3e6), 0.500_156, 1e-5));
        assert!(close(
            law(Law::Poisson, 1e17, 0.0).quantile(0.5),
            1e17,
            1e-12
        ));
    }

    #[test]
    fn bounds_from_a_probability() {
        let normal = law(Law::Normal, 0.0, 1.0);
        for (kind, a) in [
            (Kind::AtMost, 0.0),
            (Kind::Between, -1.0),
            (Kind::AtLeast, 0.0),
        ] {
            let bound = normal.bound(kind, a, 0.3);
            let p = match kind {
                Kind::Between => normal.probability(kind, a, bound),
                _ => normal.probability(kind, bound, 0.0),
            };
            assert!(close(p, 0.3, 1e-9));
        }
        assert!(normal.bound(Kind::Between, 0.0, 0.7).is_nan());
        let lower = normal.lower(1.0, 0.5);
        assert!(close(
            normal.probability(Kind::Between, lower, 1.0),
            0.5,
            1e-9
        ));
        assert!(normal.lower(0.0, 0.7).is_nan());
        assert_eq!(normal.lower(0.0, 0.5), f64::NEG_INFINITY);
        let binomial = law(Law::Binomial, 10.0, 0.5);
        for k in 1..=9 {
            let k = f64::from(k);
            let p = binomial.probability(Kind::AtLeast, k, 0.0);
            assert_eq!(binomial.bound(Kind::AtLeast, 0.0, p), k);
            let p = binomial.probability(Kind::Between, k, 9.0);
            assert_eq!(binomial.lower(9.0, p), k);
        }
    }

    #[test]
    fn geometric_quantile_reaches_its_steps() {
        for p in [0.1, 0.3, 0.6, 0.7, 0.9] {
            let geometric = law(Law::Geometric, p, 0.0);
            for k in 1..6 {
                let k = f64::from(k);
                assert_eq!(geometric.quantile(geometric.cdf(k)), k);
            }
        }
    }
}
