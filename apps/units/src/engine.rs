use alloc::{format, string::String, vec::Vec};
use librecalc_i18n::Lang;

/// Exposants des 6 dimensions SI de base : [L (m), M (kg), T (s), I (A), Theta (K), N (mol)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dim(pub [i8; 6]);

impl Dim {
    pub const NONE: Self = Self([0, 0, 0, 0, 0, 0]);
    pub const L: Self = Self([1, 0, 0, 0, 0, 0]);
    pub const M: Self = Self([0, 1, 0, 0, 0, 0]);
    pub const T: Self = Self([0, 0, 1, 0, 0, 0]);
    pub const I: Self = Self([0, 0, 0, 1, 0, 0]);
    pub const THETA: Self = Self([0, 0, 0, 0, 1, 0]);
    pub const N: Self = Self([0, 0, 0, 0, 0, 1]);

    pub fn mul(self, rhs: Self) -> Self {
        Self(core::array::from_fn(|i| self.0[i].saturating_add(rhs.0[i])))
    }

    pub fn div(self, rhs: Self) -> Self {
        Self(core::array::from_fn(|i| self.0[i].saturating_sub(rhs.0[i])))
    }

    pub fn pow(self, exp: i8) -> Self {
        Self(core::array::from_fn(|i| self.0[i].saturating_mul(exp)))
    }

    pub fn si_label(&self) -> String {
        const SYMS: [&str; 6] = ["m", "kg", "s", "A", "K", "mol"];
        let mut parts = Vec::new();
        for (i, &e) in self.0.iter().enumerate() {
            if e == 1 {
                parts.push(String::from(SYMS[i]));
            } else if e != 0 {
                parts.push(format!("{}^{}", SYMS[i], e));
            }
        }
        if parts.is_empty() {
            String::from("-")
        } else {
            parts.join(".")
        }
    }

    pub fn name(&self) -> &'static str {
        let index = DIMENSIONS
            .iter()
            .position(|(dim, _)| dim == self)
            .unwrap_or(DIMENSIONS.len());
        Lang::current().list("units.dimensions")[index]
    }
}

// Dimension order follows the translated units.dimensions list.
const DIMENSIONS: &[(Dim, &[&str])] = &[
    (Dim::NONE, &[]),
    (Dim::L, &["mm", "cm", "m", "km", "in", "ft", "mi"]),
    (Dim([2, 0, 0, 0, 0, 0]), &["mm2", "cm2", "m2", "km2"]),
    (Dim([3, 0, 0, 0, 0, 0]), &["uL", "mL", "cL", "L", "m3"]),
    (Dim::M, &["mg", "g", "kg", "t", "oz", "lb"]),
    (Dim::T, &["ms", "s", "min", "h", "d"]),
    (Dim([0, 0, -1, 0, 0, 0]), &[]),
    (Dim([1, 0, -1, 0, 0, 0]), &["m/s", "km/h", "cm/s", "mi/h"]),
    (Dim([1, 0, -2, 0, 0, 0]), &[]),
    (Dim([1, 1, -2, 0, 0, 0]), &["mN", "N", "kN"]),
    (
        Dim([-1, 1, -2, 0, 0, 0]),
        &["Pa", "hPa", "kPa", "bar", "atm", "mmHg"],
    ),
    (
        Dim([2, 1, -2, 0, 0, 0]),
        &["mJ", "J", "kJ", "cal", "kcal", "Wh", "kWh", "eV"],
    ),
    (Dim([2, 1, -3, 0, 0, 0]), &["mW", "W", "kW", "MW"]),
    (Dim([0, 0, 1, 1, 0, 0]), &[]),
    (Dim([2, 1, -3, -1, 0, 0]), &[]),
    (Dim([2, 1, -3, -2, 0, 0]), &[]),
    (Dim::THETA, &["K", "degC", "degF"]),
    (Dim::N, &["nmol", "umol", "mmol", "mol"]),
    (
        Dim([-3, 0, 0, 0, 0, 1]),
        &["mol.m-3", "mmol.L-1", "mol.L-1", "umol.mL-1"],
    ),
    (Dim([-3, 1, 0, 0, 0, 0]), &["g.L-1", "g.cm-3", "kg.m-3"]),
    (Dim([0, 1, 0, 0, 0, -1]), &["g.mol-1", "kg.mol-1"]),
    (Dim::I, &[]),
];

#[derive(Clone, Copy, Debug)]
pub struct Quantity {
    pub val: f64, // Valeur en unites SI de base
    pub dim: Dim,
    /// The size of the numbers it was made from: a sum far below it is rounding.
    scale: f64,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plain,
    /// 25 degC
    Temperature,
    /// 30 degC - 20 degC
    Difference,
}

#[derive(Clone, Debug)]
pub struct ConversionItem {
    pub unit_label: String,
    pub formatted_val: String,
}

#[derive(Clone, Debug)]
pub struct EvalOutput {
    pub dim_name: &'static str,
    pub si_unit: String,
    pub si_value: String,
    pub explicit_target: Option<ConversionItem>,
    pub suggestions: Vec<ConversionItem>,
}

struct UnitDef {
    sym: &'static str,
    factor: f64,
    offset: f64, // Pour C / F -> K
    dim: Dim,
    allow_prefix: bool,
}

const fn unit(sym: &'static str, factor: f64, dim: Dim, allow_prefix: bool) -> UnitDef {
    UnitDef {
        sym,
        factor,
        offset: 0.0,
        dim,
        allow_prefix,
    }
}

const UNITS: &[UnitDef] = &[
    // Longueur
    unit("m", 1.0, Dim::L, true),
    unit("in", 0.0254, Dim::L, false),
    unit("ft", 0.3048, Dim::L, false),
    unit("yd", 0.9144, Dim::L, false),
    unit("mi", 1609.344, Dim::L, false),
    unit("au", 1.495978707e11, Dim::L, false),
    unit("ly", 9.46073047258e15, Dim::L, false),
    // Volume
    unit("L", 1e-3, Dim([3, 0, 0, 0, 0, 0]), true),
    unit("l", 1e-3, Dim([3, 0, 0, 0, 0, 0]), true),
    // Masse
    unit("g", 1e-3, Dim::M, true),
    unit("t", 1000.0, Dim::M, false),
    unit("lb", 0.45359237, Dim::M, false),
    unit("oz", 0.028349523125, Dim::M, false),
    unit("u", 1.6605390666e-27, Dim::M, false),
    // Temps
    unit("s", 1.0, Dim::T, true),
    unit("min", 60.0, Dim::T, false),
    unit("h", 3600.0, Dim::T, false),
    unit("d", 86400.0, Dim::T, false),
    unit("j", 86400.0, Dim::T, false),
    // Frequence
    unit("Hz", 1.0, Dim([0, 0, -1, 0, 0, 0]), true),
    // Force
    unit("N", 1.0, Dim([1, 1, -2, 0, 0, 0]), true),
    // Pression
    unit("Pa", 1.0, Dim([-1, 1, -2, 0, 0, 0]), true),
    unit("bar", 1e5, Dim([-1, 1, -2, 0, 0, 0]), true),
    unit("atm", 101325.0, Dim([-1, 1, -2, 0, 0, 0]), false),
    unit("mmHg", 133.322387415, Dim([-1, 1, -2, 0, 0, 0]), false),
    // Energie
    unit("J", 1.0, Dim([2, 1, -2, 0, 0, 0]), true),
    unit("cal", 4.184, Dim([2, 1, -2, 0, 0, 0]), true),
    unit("Wh", 3600.0, Dim([2, 1, -2, 0, 0, 0]), true),
    unit("eV", 1.602176634e-19, Dim([2, 1, -2, 0, 0, 0]), true),
    // Puissance
    unit("W", 1.0, Dim([2, 1, -3, 0, 0, 0]), true),
    // Electricite
    unit("A", 1.0, Dim::I, true),
    unit("C", 1.0, Dim([0, 0, 1, 1, 0, 0]), true),
    unit("V", 1.0, Dim([2, 1, -3, -1, 0, 0]), true),
    unit("Ohm", 1.0, Dim([2, 1, -3, -2, 0, 0]), true),
    // Temperature
    unit("K", 1.0, Dim::THETA, false),
    UnitDef {
        sym: "degC",
        factor: 1.0,
        offset: 273.15,
        dim: Dim::THETA,
        allow_prefix: false,
    },
    UnitDef {
        sym: "degF",
        factor: 5.0 / 9.0,
        offset: 255.37222222222223,
        dim: Dim::THETA,
        allow_prefix: false,
    },
    // Quantite de matiere & Chimie
    unit("mol", 1.0, Dim::N, true),
    unit("M", 1000.0, Dim([-3, 0, 0, 0, 0, 1]), true),
];

const PREFIXES: &[(&str, f64)] = &[
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
];

fn lookup_single_unit(name: &str) -> Option<(f64, f64, Dim)> {
    // 1. Correspondance directe sans prefixe
    for u in UNITS {
        if u.sym == name {
            return Some((u.factor, u.offset, u.dim));
        }
    }
    // 2. Avec prefixe SI
    for &(p_sym, p_mult) in PREFIXES {
        if let Some(rest) = name.strip_prefix(p_sym) {
            if rest.is_empty() {
                continue;
            }
            for u in UNITS {
                if u.allow_prefix && u.sym == rest && u.offset == 0.0 {
                    return Some((u.factor * p_mult, 0.0, u.dim));
                }
            }
        }
    }
    None
}

/// Analyse une unite composee comme "mol.L-1", "km/h", "m.s^-2", "cm3"
pub fn parse_unit_expr(raw: &str) -> Result<(f64, f64, Dim), &'static str> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok((1.0, 0.0, Dim::NONE));
    }

    // Cas special temperature avec decalage affine (degC, degF)
    if let Some((fac, off, dim)) = lookup_single_unit(s)
        && off != 0.0
    {
        return Ok((fac, off, dim));
    }

    let mut total_factor = 1.0;
    let mut total_dim = Dim::NONE;
    let mut in_denom = false;

    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let factor = i;
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i < bytes.len() && matches!(bytes[i], b'.' | b'*' | b'/') {
            // m/s/s and J/kg.K: everything after the first `/` divides.
            in_denom |= bytes[i] == b'/';
            i += 1;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
        }
        if factor > 0 && factor == i {
            return Err(Lang::current().t("units.invalid_unit"));
        }

        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        if start == i {
            return Err(Lang::current().t("units.invalid_unit"));
        }
        let sym = &s[start..i];
        let (fac, off, dim) =
            lookup_single_unit(sym).ok_or_else(|| Lang::current().t("units.unknown_unit"))?;
        if off != 0.0 {
            return Err(Lang::current().t("units.temperature"));
        }

        // Exposant eventuel : ^-1, -1, 2, 3...
        let caret = i < bytes.len() && bytes[i] == b'^';
        if caret {
            i += 1;
        }
        let mut exp_sign = 1i8;
        if i < bytes.len() && bytes[i] == b'-' {
            exp_sign = -1;
            i += 1;
        } else if caret && i < bytes.len() && bytes[i] == b'+' {
            i += 1;
        }
        let signed = caret || exp_sign < 0;
        let mut exp_mag = 0i8;
        let mut has_digits = false;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            exp_mag = exp_mag
                .saturating_mul(10)
                .saturating_add((bytes[i] - b'0') as i8);
            has_digits = true;
            i += 1;
        }
        if signed && !has_digits {
            return Err(Lang::current().t("units.invalid_unit"));
        }
        let mut exp = if has_digits { exp_sign * exp_mag } else { 1 };
        if in_denom {
            exp = -exp;
        }

        total_factor *= powi_f64(fac, exp);
        if exp >= 0 {
            total_dim = total_dim.mul(dim.pow(exp));
        } else {
            total_dim = total_dim.div(dim.pow(-exp));
        }
        in_range(total_dim)?;
    }

    Ok((total_factor, 0.0, total_dim))
}

/// The sums saturate, so a dimension at the limit has overflowed.
fn in_range(dim: Dim) -> Result<Dim, &'static str> {
    if dim.0.iter().any(|exponent| exponent.unsigned_abs() >= 127) {
        return Err(Lang::current().t("units.invalid_unit"));
    }
    Ok(dim)
}

fn powi_f64(base: f64, exp: i8) -> f64 {
    let mut res = 1.0;
    let n = exp.unsigned_abs();
    for _ in 0..n {
        res *= base;
    }
    if exp < 0 { 1.0 / res } else { res }
}

const MAX_DEPTH: u8 = 32;

// --- Lexer & Parseur d'expressions arithmetiques avec unites ---

#[derive(Debug)]
enum Tok {
    Num(f64),
    Unit(String),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

fn tokenize(expr: &str) -> Result<Vec<Tok>, &'static str> {
    let mut out = Vec::new();
    let b = expr.as_bytes();
    let mut i = 0;

    while i < b.len() {
        if b[i] == b' ' {
            i += 1;
            continue;
        }
        let start = i;
        let character = b[i];
        i += 1;
        let token = match character {
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            c if c.is_ascii_digit() || c == b'.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                if i < b.len()
                    && (b[i] == b'e' || b[i] == b'E')
                    && i + 1 < b.len()
                    && (b[i + 1].is_ascii_digit() || b[i + 1] == b'+' || b[i + 1] == b'-')
                {
                    i += 1;
                    if b[i] == b'+' || b[i] == b'-' {
                        i += 1;
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let val = librecalc_numeric::parse_float(&expr[start..i])
                    .map_err(|_| Lang::current().t("units.invalid_number"))?;
                Tok::Num(val)
            }
            c if c.is_ascii_alphabetic() => {
                // Lit un bloc d'unite complet (ex: "mol.L-1", "km/h", "m.s^-2", "cm3")
                while i < b.len() {
                    let ch = b[i];
                    if ch.is_ascii_alphabetic() || ch == b'.' || ch == b'^' {
                        i += 1;
                    } else if ch == b'/' {
                        // '/' fait partie de l'unite uniquement s'il est immediatement suivi d'une lettre (ex: km/h)
                        if i + 1 < b.len() && b[i + 1].is_ascii_alphabetic() {
                            i += 1;
                        } else {
                            break;
                        }
                    } else if ch == b'-' || ch == b'+' {
                        // Signe d'exposant uniquement apres une lettre ou '^' (ex: L-1 ou s^-2), pas "1m+1km"
                        let prev = b[i - 1];
                        let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
                        let after = &b[i + 1 + digits..];
                        let unit = after.trim_ascii_start();
                        let quantity = unit.first().is_some_and(u8::is_ascii_alphabetic)
                            || after.len() > 1 && after[0] == b'.' && after[1].is_ascii_digit();
                        let exponent =
                            prev == b'^' || ch == b'-' && prev.is_ascii_alphabetic() && !quantity;
                        // 10m-2*3m is a subtraction or a power, and only spaces can tell.
                        if exponent
                            && digits > 0
                            && prev != b'^'
                            && matches!(after.first(), Some(b'*' | b'/'))
                            && !b[start..i].contains(&b'.')
                        {
                            return Err(Lang::current().t("units.unexpected"));
                        }
                        if exponent && digits > 0 {
                            i += 1;
                        } else {
                            break;
                        }
                    } else if ch.is_ascii_digit() {
                        // Exposant colle (ex: cm3 ou L-1)
                        let prev = b[i - 1];
                        if prev.is_ascii_alphabetic()
                            || prev == b'-'
                            || prev == b'+'
                            || prev == b'^'
                            || prev.is_ascii_digit()
                        {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                Tok::Unit(String::from(&expr[start..i]))
            }
            _ => return Err(Lang::current().t("units.unknown_character")),
        };
        out.push(token);
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
    depth: u8,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn parse_expr(&mut self) -> Result<Quantity, &'static str> {
        let mut left = self.parse_term()?;
        while let Some(tok @ (Tok::Plus | Tok::Minus)) = self.peek() {
            let subtract = matches!(tok, Tok::Minus);
            self.pos += 1;
            let right = self.parse_term()?;
            if left.dim != right.dim {
                return Err(Lang::current().t(if subtract {
                    "units.incompatible_sub"
                } else {
                    "units.incompatible_add"
                }));
            }
            left.kind = match (left.kind, subtract, right.kind) {
                (Kind::Temperature, false, Kind::Temperature)
                | (Kind::Difference, true, Kind::Temperature) => {
                    return Err(Lang::current().t("units.temperature"));
                }
                (_, true, Kind::Temperature) => Kind::Difference,
                (Kind::Temperature, ..) | (.., Kind::Temperature) => Kind::Temperature,
                (Kind::Difference, ..) | (.., Kind::Difference) => Kind::Difference,
                _ => Kind::Plain,
            };
            left.scale = left.scale.max(right.scale);
            left.val = if subtract {
                left.val - right.val
            } else {
                left.val + right.val
            };
            if libm::fabs(left.val) < left.scale * 1e-14 {
                left.val = 0.0;
            }
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Quantity, &'static str> {
        let mut left = self.parse_unary()?;
        while let Some(tok @ (Tok::Star | Tok::Slash)) = self.peek() {
            let divide = matches!(tok, Tok::Slash);
            self.pos += 1;
            let right = self.parse_unary()?;
            if left.kind == Kind::Temperature || right.kind == Kind::Temperature {
                return Err(Lang::current().t("units.temperature"));
            }
            if divide && right.val == 0.0 {
                return Err(Lang::current().t("units.division_by_zero"));
            }
            let val = if divide {
                left.val / right.val
            } else {
                left.val * right.val
            };
            left = Quantity {
                val,
                scale: libm::fabs(val),
                kind: if left.kind == right.kind {
                    left.kind
                } else {
                    Kind::Difference
                },
                dim: in_range(if divide {
                    left.dim.div(right.dim)
                } else {
                    left.dim.mul(right.dim)
                })?,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Quantity, &'static str> {
        let negative = matches!(self.peek(), Some(Tok::Minus));
        if negative || matches!(self.peek(), Some(Tok::Plus)) {
            self.pos += 1;
        }
        self.parse_primary(if negative { -1.0 } else { 1.0 })
    }

    /// `sign` applies before a unit's offset: -5 degC is 268.15 K.
    fn parse_primary(&mut self, sign: f64) -> Result<Quantity, &'static str> {
        let (mut quantity, affine) = match self.toks.get(self.pos) {
            Some(Tok::Num(n)) => {
                let n = *n;
                self.pos += 1;
                (
                    Quantity {
                        val: sign * n,
                        dim: Dim::NONE,
                        scale: n,
                        kind: Kind::Plain,
                    },
                    true,
                )
            }
            Some(Tok::Unit(_)) => (
                Quantity {
                    val: sign,
                    dim: Dim::NONE,
                    scale: 1.0,
                    kind: Kind::Plain,
                },
                true,
            ),
            Some(Tok::LParen) => {
                self.pos += 1;
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(Lang::current().t("units.invalid_expression"));
                }
                let mut inner = self.parse_expr()?;
                self.depth -= 1;
                if !matches!(self.peek(), Some(Tok::RParen)) {
                    return Err(Lang::current().t("units.unclosed"));
                }
                self.pos += 1;
                if inner.kind == Kind::Temperature && sign < 0.0 {
                    return Err(Lang::current().t("units.temperature"));
                }
                inner.val *= sign;
                (inner, false)
            }
            _ => return Err(Lang::current().t("units.invalid_expression")),
        };
        if let Some(Tok::Unit(unit)) = self.toks.get(self.pos) {
            self.pos += 1;
            let (factor, offset, dim) = parse_unit_expr(unit)?;
            if offset != 0.0 && !affine || quantity.kind == Kind::Temperature {
                return Err(Lang::current().t("units.temperature"));
            }
            quantity.val = quantity.val * factor + offset;
            quantity.scale = libm::fabs(quantity.scale * factor) + offset;
            if offset != 0.0 {
                quantity.kind = Kind::Temperature;
            }
            quantity.dim = in_range(quantity.dim.mul(dim))?;
        }
        Ok(quantity)
    }
}

pub fn evaluate(input: &str) -> Result<EvalOutput, &'static str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Lang::current().t("units.empty"));
    }

    let trimmed = trimmed.replace('\u{1d07}', "e");
    let trimmed = trimmed.as_str();
    let (expr_part, target_part) = trimmed
        .split_once("->")
        // The last one: `3 in in cm` converts inches, `1 in + 1 in` adds them.
        .or_else(|| {
            [" in ", " en "]
                .iter()
                .filter_map(|word| trimmed.rsplit_once(word))
                .find(|(_, target)| {
                    target
                        .trim_start()
                        .starts_with(|c: char| c.is_ascii_alphabetic())
                })
        })
        .map_or((trimmed, None), |(expr, target)| {
            (expr, Some(target.trim()))
        });

    let toks = tokenize(expr_part)?;
    if toks.is_empty() {
        return Err(Lang::current().t("units.empty"));
    }
    let mut parser = Parser {
        toks: &toks,
        pos: 0,
        depth: 0,
    };
    let qty = parser.parse_expr()?;
    if parser.pos < toks.len() {
        return Err(Lang::current().t("units.unexpected"));
    }

    if !qty.val.is_finite() {
        return Err(Lang::current().t("units.invalid_number"));
    }

    let explicit_target = target_part
        .filter(|target| !target.is_empty())
        .map(|target| {
            let (factor, offset, dim) = parse_unit_expr(target)?;
            if dim != qty.dim {
                return Err(Lang::current().t("units.incompatible_target"));
            }
            let converted = convert(qty, factor, offset);
            if !converted.is_finite() {
                return Err(Lang::current().t("units.invalid_number"));
            }
            Ok(ConversionItem {
                unit_label: String::from(target),
                formatted_val: format_f64(converted),
            })
        })
        .transpose()?;

    let suggestions = build_suggestions(qty);

    Ok(EvalOutput {
        dim_name: qty.dim.name(),
        si_unit: qty.dim.si_label(),
        si_value: format_f64(qty.val),
        explicit_target,
        suggestions,
    })
}

/// 32 degF is 0 degC, not the 5e-14 that the offsets leave.
fn convert(qty: Quantity, factor: f64, offset: f64) -> f64 {
    let offset = if qty.kind == Kind::Difference {
        0.0
    } else {
        offset
    };
    let difference = qty.val - offset;
    if offset != 0.0 && libm::fabs(difference) < qty.scale.max(offset) * 1e-14 {
        0.0
    } else {
        difference / factor
    }
}

fn build_suggestions(qty: Quantity) -> Vec<ConversionItem> {
    let candidates: &[&str] = DIMENSIONS
        .iter()
        .find(|(dim, _)| *dim == qty.dim)
        .map_or(&[], |(_, units)| *units);

    let mut out = Vec::new();
    for &u in candidates {
        if let Ok((fac, off, _)) = parse_unit_expr(u) {
            let v = convert(qty, fac, off);
            out.push(ConversionItem {
                unit_label: String::from(u),
                formatted_val: format_f64(v),
            });
        }
    }
    out
}

/// Formatage propre sans dependance std (9 chiffres significatifs ou notation scientifique)
pub fn format_f64(x: f64) -> String {
    if x.is_nan() {
        return String::from("NaN");
    }
    if x.is_infinite() {
        return String::from(if x > 0.0 { "inf" } else { "-inf" });
    }
    if x == 0.0 {
        return String::from("0");
    }

    let sign = if x < 0.0 { "-" } else { "" };
    let mut v = x.abs();

    let mut exp: i32 = 0;
    while v >= 10.0 {
        v /= 10.0;
        exp += 1;
    }
    while v < 1.0 {
        v *= 10.0;
        exp -= 1;
    }
    let mut scaled = (v * 100_000_000.0 + 0.5) as u64;
    // 9.9999999996 rounds to 10: 1e8, not 10e7.
    if scaled >= 1_000_000_000 {
        scaled /= 10;
        exp += 1;
    }
    let (point, suffix) = if (-4..7).contains(&exp) {
        (exp, String::new())
    } else {
        (0, format!("e{exp}"))
    };
    let width = (8 - point) as usize;
    let unit = 10u64.pow(width as u32);
    let (whole, fraction) = (scaled / unit, trim_zeros(scaled % unit, width));
    if fraction.is_empty() {
        format!("{sign}{whole}{suffix}")
    } else {
        format!("{sign}{whole}.{fraction}{suffix}")
    }
}

fn trim_zeros(val: u64, width: usize) -> String {
    if val == 0 {
        return String::new();
    }
    let mut buf = format!("{val:0width$}");
    buf.truncate(buf.trim_end_matches('0').len());
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(input: &str) -> String {
        match evaluate(input) {
            Err(_) => String::from("error"),
            Ok(out) => match out.explicit_target {
                Some(target) => format!("{} {}", target.formatted_val, target.unit_label),
                None => format!("{} {}", out.si_value, out.si_unit),
            },
        }
    }

    fn check(cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            assert_eq!(show(input), *expected, "{input}");
        }
    }

    #[test]
    fn temperatures_and_differences() {
        check(&[
            ("32 degF -> degC", "0 degC"),
            ("25 degC -> K", "298.15 K"),
            ("300 K -> degC", "26.85 degC"),
            ("-5 degC", "268.15 K"),
            ("30 degC - 20 degC", "10 K"),
            ("30 degC - 20 degC -> degC", "10 degC"),
            ("30 degC - 20 degC -> degF", "18 degF"),
            ("2 * (30 degC - 20 degC) -> degC", "20 degC"),
            ("4 J/K * (30 degC - 20 degC)", "40 m^2.kg.s^-2"),
            ("20 degC + 5 K -> degC", "25 degC"),
            ("5 K + 20 degC -> degC", "25 degC"),
            ("25 degC + 10 degC", "error"),
            ("2 * 20 degC", "error"),
            ("25 degC/2", "error"),
            ("-(5 degC)", "error"),
        ]);
    }

    #[test]
    fn signs_after_a_unit() {
        check(&[
            ("5m-3m", "2 m"),
            ("5m-3 m", "2 m"),
            ("5m+3 m", "8 m"),
            ("2h-45 min", "4500 s"),
            ("1h+30min", "5400 s"),
            ("100 km/h-5 m/s -> m/s", "22.7777778 m/s"),
            ("5m+3", "error"),
            ("10m-2*3m", "error"),
            ("10m - 2*3m", "4 m"),
            ("5 m-2", "5 m^-2"),
            ("5 m^-2*3 m", "15 m^-1"),
            ("1.8 mol.L-1 * 500 mL", "0.9 mol"),
            ("1.8 mol.L-1*500 mL", "0.9 mol"),
            ("1.8 mol.L-1 -> mmol.mL-1", "1.8 mmol.mL-1"),
        ]);
    }

    #[test]
    fn inches_and_the_word_in() {
        check(&[
            ("5 in + 2 ft", "0.7366 m"),
            ("5 in + 2 ft -> cm", "73.66 cm"),
            ("3 in * 4 in", "0.00774192 m^2"),
            ("3 in in cm", "7.62 cm"),
            ("5 km in m", "5000 m"),
            ("5 km en m", "5000 m"),
        ]);
    }

    #[test]
    fn malformed_units_and_numbers() {
        check(&[
            ("1 m^", "error"),
            ("1 m2m", "error"),
            ("1 m->m/", "error"),
            ("1 m->m**", "error"),
            ("1 m^200", "error"),
            ("1 m^100*1 m^100", "error"),
            ("1e309 m", "error"),
            ("1e308 m->pm", "error"),
            ("1 m^2", "1 m^2"),
            ("10 m/s2", "10 m.s^-2"),
            ("1 N.m -> N m", "1 N m"),
            ("8 J/kg.K", "8 m^2.s^-2.K^-1"),
        ]);
        check(&[(&"(".repeat(500), "error")]);
        assert_eq!(
            show(&format!("{}1m{}", "(".repeat(30), ")".repeat(30))),
            "1 m"
        );
    }

    #[test]
    fn digits() {
        check(&[
            ("5\u{1d07}3 m", "5000 m"),
            ("15 Pa -> atm", "0.00014803849 atm"),
            ("1 ft -> km", "0.0003048 km"),
            ("12345678 m", "1.2345678e7 m"),
            ("1 mi", "1609.344 m"),
            ("0.1 m + 0.2 m - 0.3 m", "0 m"),
            ("9.9999999996 m", "10 m"),
            ("1 A", "1 A"),
        ]);
        assert_ne!(
            evaluate("1 A").unwrap().dim_name,
            evaluate("1 kg.m").unwrap().dim_name
        );
    }
}
