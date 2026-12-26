use crate::elements::SYMBOLS;
use alloc::{format, string::String, vec, vec::Vec};
use core::fmt::Write;
use librecalc_i18n::Lang;

#[derive(Clone)]
struct Species {
    formula: String,
    atoms: Vec<(String, u32)>,
    charge: i32,
}

impl Species {
    fn count(&self, element: &str) -> u32 {
        self.atoms
            .iter()
            .filter(|(symbol, _)| symbol == element)
            .map(|(_, count)| *count)
            .sum()
    }

    fn is(&self, other: &Self) -> bool {
        self.charge == other.charge
            && self.atoms.len() == other.atoms.len()
            && self
                .atoms
                .iter()
                .all(|(symbol, count)| other.count(symbol) == *count)
    }
}

struct Anion {
    formula: &'static str,
    strong_acid: bool,
    dissolves: Dissolves,
}

#[derive(Clone, Copy)]
enum Dissolves {
    All,
    AllBut(&'static [&'static str]),
    Only(&'static [&'static str]),
}

const fn anion(formula: &'static str, strong_acid: bool, dissolves: Dissolves) -> Anion {
    Anion {
        formula,
        strong_acid,
        dissolves,
    }
}

const HALIDE: Dissolves = Dissolves::AllBut(&["Ag", "Pb", "Hg", "Cu1", "Tl"]);
const RARELY: Dissolves = Dissolves::Only(&[]);
const ANIONS: [Anion; 23] = [
    anion("Cl-", true, HALIDE),
    anion("Br-", true, HALIDE),
    anion("I-", true, HALIDE),
    anion("F-", false, Dissolves::Only(&["Ag"])),
    anion("NO3-", true, Dissolves::All),
    anion("SO4^2-", true, Dissolves::AllBut(&["Ba", "Pb", "Sr", "Ca"])),
    anion("ClO4-", true, Dissolves::All),
    anion("HO-", false, Dissolves::Only(&["Ba"])),
    anion("MnO4-", false, Dissolves::All),
    anion("Cr2O7^2-", false, Dissolves::All),
    anion("CrO4^2-", false, RARELY),
    anion("MnO4^2-", false, RARELY),
    anion("ClO3-", false, Dissolves::All),
    anion("ClO-", false, Dissolves::All),
    anion("BrO3-", false, RARELY),
    anion("IO3-", false, RARELY),
    anion("NO2-", false, RARELY),
    anion("SO3^2-", false, RARELY),
    anion("HSO3-", false, RARELY),
    anion("S2O3^2-", false, RARELY),
    anion("S4O6^2-", false, RARELY),
    anion("CO3^2-", false, RARELY),
    anion("C2O4^2-", false, RARELY),
];

const ALKALI: [&str; 6] = ["Li", "Na", "K", "Rb", "Cs", "NH4"];
const NONMETALS: [&str; 24] = [
    "H", "He", "B", "C", "N", "O", "F", "Ne", "Si", "P", "S", "Cl", "Ar", "As", "Se", "Br", "Kr",
    "Te", "I", "Xe", "At", "Rn", "Ts", "Og",
];
/// Oxidation numbers in order of preference; the last element left takes what remains.
const USUAL: [(&str, i64); 18] = [
    ("F", -1),
    ("Li", 1),
    ("Na", 1),
    ("K", 1),
    ("Rb", 1),
    ("Cs", 1),
    ("Mg", 2),
    ("Ca", 2),
    ("Sr", 2),
    ("Ba", 2),
    ("Al", 3),
    ("H", 1),
    ("O", -2),
    ("Cl", -1),
    ("Br", -1),
    ("I", -1),
    ("S", -2),
    ("N", -3),
];

struct Salt {
    cation: Species,
    anion: Species,
    dissolved: bool,
}

fn salt(species: &Species) -> Option<Salt> {
    if species.charge != 0 {
        return None;
    }
    let ammonium = species.formula.starts_with("NH4") || species.formula.starts_with("(NH4)");
    let (cation, cations, rest) = if ammonium {
        let rest = species.formula.trim_start_matches('(');
        let rest = &rest[3..];
        let rest = rest.strip_prefix(')').unwrap_or(rest);
        let end = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        // Without brackets a digit cannot follow NH4.
        let count = rest[..end].parse().unwrap_or(1);
        ("NH4", count, parse_atoms(&rest[end..]).ok()?)
    } else {
        let (symbol, count) = species.atoms.first()?;
        (symbol.as_str(), *count, species.atoms[1..].to_vec())
    };
    let acid = cation == "H";
    if rest.is_empty() || !acid && NONMETALS.contains(&cation) {
        return None;
    }
    ANIONS.iter().find_map(|entry| {
        let anion = parse_species(entry.formula).ok()?;
        let (first, unit) = &anion.atoms[0];
        let total = rest.iter().find(|(symbol, _)| symbol == first)?.1;
        let anions = total / unit;
        let matches = anions > 0
            && rest.len() == anion.atoms.len()
            && rest
                .iter()
                .all(|(symbol, count)| anion.count(symbol) * anions == *count);
        let negative = -anion.charge * anions as i32;
        if !matches || negative % cations as i32 != 0 || acid && !entry.strong_acid {
            return None;
        }
        let charge = negative / cations as i32;
        if (acid || ALKALI.contains(&cation)) && charge != 1 {
            return None;
        }
        let listed = |metals: &[&str]| {
            metals.iter().any(|metal| {
                *metal == cation || charge == 1 && metal.strip_suffix('1') == Some(cation)
            })
        };
        let dissolved = acid
            || ALKALI.contains(&cation)
            || charge <= 3
                && match entry.dissolves {
                    Dissolves::All => true,
                    Dissolves::AllBut(metals) => !listed(metals),
                    Dissolves::Only(metals) => listed(metals),
                };
        let formula = if charge == 1 {
            format!("{cation}+")
        } else {
            format!("{cation}{charge}+")
        };
        Some(Salt {
            cation: Species {
                atoms: parse_atoms(cation).ok()?,
                formula,
                charge,
            },
            anion,
            dissolved,
        })
    })
}

fn ions(side: &[Species]) -> Vec<Species> {
    let mut out: Vec<Species> = Vec::new();
    let mut add = |species: Species| {
        if !out.iter().any(|other| other.is(&species)) {
            out.push(species);
        }
    };
    for species in side {
        match salt(species).filter(|salt| salt.dissolved) {
            Some(salt) => {
                add(salt.cation);
                add(salt.anion);
            }
            None => add(species.clone()),
        }
    }
    out
}

fn oxidation(species: &Species, key: &str) -> Option<Frac> {
    if let Some(salt) = salt(species) {
        return oxidation(&salt.cation, key).or_else(|| oxidation(&salt.anion, key));
    }
    let mut left: Vec<&(String, u32)> = species.atoms.iter().collect();
    let mut charge = i64::from(species.charge);
    for (symbol, number) in USUAL {
        if left.len() < 2 {
            break;
        }
        if let Some(index) = left.iter().position(|(other, _)| other == symbol) {
            if symbol == key {
                return Some(Frac::from_int(number));
            }
            charge -= number * i64::from(left.remove(index).1);
        }
    }
    match left[..] {
        [(symbol, count)] if symbol == key => Frac::new(charge, i64::from(*count)),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct HalfEquation {
    pub ox: String,
    pub red: String,
    pub equation: String,
    reduction: bool,
}

#[derive(Clone, Debug)]
pub struct AnalysisResult {
    pub balanced_equation: Option<String>,
    pub pairs: Vec<HalfEquation>,
    pub spectators: Vec<String>,
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frac {
    num: i64,
    den: i64,
}

impl Frac {
    const ZERO: Self = Self { num: 0, den: 1 };
    const ONE: Self = Self { num: 1, den: 1 };

    fn new(mut num: i64, mut den: i64) -> Option<Self> {
        if den < 0 {
            num = num.checked_neg()?;
            den = den.checked_neg()?;
        }
        if num == 0 {
            return Some(Self::ZERO);
        }
        let g = gcd(num, den);
        Some(Self {
            num: num / g,
            den: den / g,
        })
    }

    fn from_int(n: i64) -> Self {
        Self { num: n, den: 1 }
    }

    fn sub(self, other: Self) -> Option<Self> {
        Self::new(
            self.num
                .checked_mul(other.den)?
                .checked_sub(other.num.checked_mul(self.den)?)?,
            self.den.checked_mul(other.den)?,
        )
    }

    fn mul(self, other: Self) -> Option<Self> {
        Self::new(
            self.num.checked_mul(other.num)?,
            self.den.checked_mul(other.den)?,
        )
    }

    fn div(self, other: Self) -> Option<Self> {
        Self::new(
            self.num.checked_mul(other.den)?,
            self.den.checked_mul(other.num)?,
        )
    }
}

pub fn analyze_equation(input: &str) -> Result<AnalysisResult, &'static str> {
    let (lhs_str, rhs_str) = input
        .split_once("->")
        .or_else(|| input.split_once('='))
        .ok_or_else(|| Lang::current().t("redox.missing_arrow"))?;

    let lhs = parse_side(lhs_str)?;
    let rhs = parse_side(rhs_str)?;
    if lhs.is_empty() || rhs.is_empty() {
        return Err(Lang::current().t("redox.empty_sides"));
    }

    let (left, right) = (ions(&lhs), ions(&rhs));
    let mut pairs = find_pairs(&left, &right);
    let has = |side: &[Species], formula: &str| {
        parse_species(formula).is_ok_and(|wanted| side.iter().any(|species| species.is(&wanted)))
    };
    let mut add = |from: &str, to: &str, key: &str| {
        if let (Ok(from), Ok(to)) = (parse_species(from), parse_species(to)) {
            pairs.extend(balance_half_equation(&from, &to, key));
        }
    };
    match (has(&left, "H2"), has(&right, "H2")) {
        (true, false) => add("H2", "H+", "H"),
        (false, true) => add("H+", "H2", "H"),
        _ => {}
    }
    let oxygen = (has(&left, "O2"), has(&right, "O2"));
    let ozone = has(&left, "O3") || has(&right, "O3");
    let peroxide = has(&left, "H2O2") && !has(&right, "H2O2");
    let mut peroxide_only_oxidised = false;
    if oxygen == (true, false) {
        add("O2", if has(&right, "H2O2") { "H2O2" } else { "H2O" }, "O");
    } else if peroxide {
        if oxygen.1 {
            add("H2O2", "O2", "O");
        }
        peroxide_only_oxidised = oxygen.1 && pairs.iter().any(|pair| pair.reduction);
        if !peroxide_only_oxidised
            && let (Ok(from), Ok(to)) = (parse_species("H2O2"), parse_species("H2O"))
        {
            pairs.extend(balance_half_equation(&from, &to, "O"));
        }
    } else if oxygen == (false, true) && !ozone {
        add("H2O", "O2", "O");
    } else if has(&left, "O3") && !oxygen.1 {
        add("O3", "H2O", "O");
    }

    let same = |species: &Species, side: &[Species]| side.iter().any(|other| other.is(species));
    let balanced_equation = solve_universal_balance(&lhs, &rhs, peroxide_only_oxidised)
        .or_else(|| {
            let rest = |side: &[Species], other: &[Species]| -> Vec<Species> {
                side.iter()
                    .filter(|species| !same(species, other))
                    .cloned()
                    .collect()
            };
            let (left, right) = (rest(&lhs, &rhs), rest(&rhs, &lhs));
            let found = (left.len() < lhs.len())
                .then(|| solve_universal_balance(&left, &right, peroxide_only_oxidised))??;
            let mut found = found.into_iter();
            Some(
                lhs.iter()
                    .map(|species| (species, &rhs))
                    .chain(rhs.iter().map(|species| (species, &lhs)))
                    .map(|(species, other)| {
                        if same(species, other) {
                            1
                        } else {
                            found.next().unwrap_or(1)
                        }
                    })
                    .collect(),
            )
        })
        .map(|counts| {
            let side = |species: &[Species], counts: &[i64]| {
                format_side(
                    counts
                        .iter()
                        .zip(species)
                        .map(|(&count, species)| (count, species.formula.as_str())),
                )
            };
            format!(
                "{} -> {}",
                side(&lhs, &counts[..lhs.len()]),
                side(&rhs, &counts[lhs.len()..])
            )
        });

    let spectators = left
        .iter()
        .filter(|species| same(species, &right))
        .map(|species| species.formula.clone())
        .filter(|formula| {
            !pairs
                .iter()
                .any(|pair| pair.ox == *formula || pair.red == *formula)
        })
        .collect();

    if balanced_equation.is_none() && pairs.is_empty() {
        return Err(Lang::current().t("redox.no_pair"));
    }

    Ok(AnalysisResult {
        balanced_equation,
        pairs,
        spectators,
    })
}

fn find_pairs(left: &[Species], right: &[Species]) -> Vec<HalfEquation> {
    let mut keys: Vec<&str> = Vec::new();
    for (symbol, _) in left.iter().flat_map(|species| &species.atoms) {
        if !matches!(symbol.as_str(), "H" | "O") && !keys.contains(&symbol.as_str()) {
            keys.push(symbol);
        }
    }

    let mut pairs = Vec::new();
    for key in keys {
        let states = |side: &[Species]| -> Vec<Frac> {
            side.iter()
                .filter_map(|species| oxidation(species, key))
                .collect()
        };
        let (before, after) = (states(left), states(right));
        let mut seen = Vec::new();
        for from in left.iter().filter(|species| species.count(key) > 0) {
            for to in right.iter().filter(|species| species.count(key) > 0) {
                match (oxidation(from, key), oxidation(to, key)) {
                    (Some(old), Some(new)) => {
                        // ClO3- and Cl- giving Cl2 and Cl-: the Cl- was already there.
                        let elsewhere = before.contains(&new)
                            && after.iter().any(|state| !before.contains(state));
                        if old == new || elsewhere || seen.contains(&(old, new)) {
                            continue;
                        }
                        if let Some(pair) = balance_half_equation(from, to, key) {
                            seen.push((old, new));
                            pairs.push(pair);
                        }
                    }
                    // Fe(CN)6^3- and Fe(CN)6^4-
                    (None, None) if main_element(from) == key && from.atoms == to.atoms => {
                        pairs.extend(balance_half_equation(from, to, key));
                    }
                    _ => {}
                }
            }
        }
    }
    pairs
}

fn solve_universal_balance(
    lhs: &[Species],
    rhs: &[Species],
    peroxide_only_oxidised: bool,
) -> Option<Vec<i64>> {
    let n_lhs = lhs.len();
    let cols = n_lhs + rhs.len();
    if cols < 2 {
        return None;
    }

    let mut elements = Vec::new();
    for sp in lhs.iter().chain(rhs.iter()) {
        for (el, _) in &sp.atoms {
            if !elements.contains(&el) {
                elements.push(el);
            }
        }
    }

    let rows = elements.len() + 1 + usize::from(peroxide_only_oxidised);
    let mut mat = vec![vec![Frac::ZERO; cols]; rows];

    for (c, sp) in lhs.iter().chain(rhs).enumerate() {
        let sign = if c < n_lhs { 1 } else { -1 };
        for (r, el) in elements.iter().enumerate() {
            mat[r][c] = Frac::from_int(sign * sp.count(el) as i64);
        }
        mat[elements.len()][c] = Frac::from_int(sign * sp.charge as i64);
        // All O2 then comes from H2O2, which settles an equation with two free counts.
        if peroxide_only_oxidised
            && sp.charge == 0
            && sp.count("O") == 2
            && (sp.atoms.len() == 1 || sp.atoms.len() == 2 && sp.count("H") == 2)
        {
            mat[elements.len() + 1][c] = Frac::from_int(sign);
        }
    }

    // Pivot de Gauss-Jordan
    let mut pivot_cols = Vec::new();
    for col in 0..cols {
        let pivot_row = pivot_cols.len();
        if pivot_row >= rows {
            break;
        }
        let Some(sel) = (pivot_row..rows).find(|&r| mat[r][col].num != 0) else {
            continue;
        };
        mat.swap(pivot_row, sel);
        let (before, rest) = mat.split_at_mut(pivot_row);
        let (pivot, after) = rest.split_first_mut().unwrap();
        let pivot_val = pivot[col];
        for value in &mut pivot[col..] {
            *value = value.div(pivot_val)?;
        }
        for row in before.iter_mut().chain(after) {
            if row[col].num != 0 {
                let factor = row[col];
                for (value, pivot_value) in row[col..].iter_mut().zip(&pivot[col..]) {
                    *value = value.sub(factor.mul(*pivot_value)?)?;
                }
            }
        }
        pivot_cols.push(col);
    }

    let mut free_cols = (0..cols).filter(|c| !pivot_cols.contains(c));
    let free = free_cols.next()?;
    if free_cols.next().is_some() {
        return None;
    }

    let mut sol = vec![Frac::ZERO; cols];
    sol[free] = Frac::ONE;
    for (r, &pcol) in pivot_cols.iter().enumerate() {
        sol[pcol] = Frac::ZERO.sub(mat[r][free])?;
    }

    let mut common_den = 1i64;
    for f in &sol {
        if f.num <= 0 {
            return None;
        }
        common_den = (common_den / gcd(common_den, f.den)).checked_mul(f.den)?;
    }

    let mut ints = sol
        .iter()
        .map(|f| f.num.checked_mul(common_den / f.den))
        .collect::<Option<Vec<i64>>>()?;

    let overall_gcd = ints.iter().fold(0, |common, &value| {
        if common == 0 {
            value
        } else {
            gcd(common, value)
        }
    });
    if overall_gcd > 1 {
        for v in &mut ints {
            *v /= overall_gcd;
        }
    }

    Some(ints)
}

fn format_side<'a>(terms: impl IntoIterator<Item = (i64, &'a str)>) -> String {
    let mut out = String::new();
    for (index, (coefficient, formula)) in terms.into_iter().enumerate() {
        if index > 0 {
            out.push_str(" + ");
        }
        if coefficient != 1 {
            let _ = write!(out, "{coefficient} ");
        }
        out.push_str(formula);
    }
    out
}

fn main_element(s: &Species) -> &str {
    for (el, _) in &s.atoms {
        if el != "H" && el != "O" {
            return el;
        }
    }
    if s.atoms.iter().any(|(el, _)| el == "O") {
        "O"
    } else {
        "H"
    }
}

fn balance_half_equation(left: &Species, right: &Species, key_el: &str) -> Option<HalfEquation> {
    let n_l = left.count(key_el).max(1);
    let n_r = right.count(key_el).max(1);
    let common = (n_l / gcd(i64::from(n_l), i64::from(n_r)) as u32) * n_r;
    let c_left = common / n_l;
    let c_right = common / n_r;

    let mut o_l = left.count("O") as i32 * c_left as i32;
    let mut o_r = right.count("O") as i32 * c_right as i32;

    // A halide or sulfate that only one side holds goes free on the other; anything else is refused.
    let (mut free_l, mut free_r) = (Vec::new(), Vec::new());
    let mut charge = 0;
    let only_right = right
        .atoms
        .iter()
        .filter(|(symbol, _)| left.count(symbol) == 0);
    for (symbol, _) in left.atoms.iter().chain(only_right) {
        let excess =
            left.count(symbol) as i32 * c_left as i32 - right.count(symbol) as i32 * c_right as i32;
        if excess == 0 || matches!(symbol.as_str(), "H" | "O") || symbol == key_el {
            continue;
        }
        let holder = if excess > 0 { left } else { right };
        let (formula, unit, oxygen) = match symbol.as_str() {
            "F" | "Cl" | "Br" | "I" if oxidation(holder, symbol) == Some(Frac::from_int(-1)) => {
                (format!("{symbol}-"), -1, 0)
            }
            "S" if salt(holder).is_some_and(|salt| salt.anion.formula == "SO4^2-") => {
                (String::from("SO4^2-"), -2, 4)
            }
            _ => return None,
        };
        charge -= excess * unit;
        if excess > 0 {
            o_r += excess * oxygen;
            free_r.push((i64::from(excess), formula));
        } else {
            o_l -= excess * oxygen;
            free_l.push((i64::from(-excess), formula));
        }
    }

    // Equilibrage O avec H2O
    let delta_o = o_l - o_r;
    let h2o_l = if delta_o < 0 { (-delta_o) as u32 } else { 0 };
    let h2o_r = if delta_o > 0 { delta_o as u32 } else { 0 };

    // Equilibrage H avec H+
    let h_l = left.count("H") as i32 * c_left as i32 + (h2o_l as i32) * 2;
    let h_r = right.count("H") as i32 * c_right as i32 + (h2o_r as i32) * 2;
    let delta_h = h_l - h_r;
    let hp_l = if delta_h < 0 { (-delta_h) as u32 } else { 0 };
    let hp_r = if delta_h > 0 { delta_h as u32 } else { 0 };

    // Equilibrage des charges avec e-
    let q_l = left.charge * (c_left as i32) + (hp_l as i32);
    let q_r = right.charge * (c_right as i32) + (hp_r as i32);
    let delta_q = q_l - q_r + charge;
    if delta_q == 0 {
        return None;
    }

    let (e_l, e_r, ox, red) = if delta_q > 0 {
        (delta_q as u32, 0, &left.formula, &right.formula)
    } else {
        (0, (-delta_q) as u32, &right.formula, &left.formula)
    };

    let [lhs, rhs] = [
        (left, c_left, &free_l, hp_l, h2o_l, e_l),
        (right, c_right, &free_r, hp_r, h2o_r, e_r),
    ]
    .map(|(species, coefficient, free, hp, water, electrons)| {
        format_side(
            core::iter::once((coefficient as i64, species.formula.as_str())).chain(
                free.iter()
                    .map(|(count, formula)| (*count, formula.as_str()))
                    .chain([
                        (hp as i64, "H+"),
                        (water as i64, "H2O"),
                        (electrons as i64, "e-"),
                    ])
                    .filter(|(count, _)| *count > 0),
            ),
        )
    });

    Some(HalfEquation {
        reduction: delta_q > 0,
        ox: ox.clone(),
        red: red.clone(),
        equation: format!("{lhs} = {rhs}"),
    })
}

fn parse_side(side: &str) -> Result<Vec<Species>, &'static str> {
    let mut list = Vec::new();
    let bytes = side.as_bytes();
    let (mut start, mut charge) = (0, None);

    for i in side.match_indices('+').map(|(i, _)| i).chain([side.len()]) {
        let prev = bytes[..i].last().copied().unwrap_or(b' ');
        let next = side.get(i + 1..).unwrap_or("").trim_start();
        let touches = !matches!(prev, b' ' | b'-') && charge.is_none_or(|c| c + 1 != i);
        if i < bytes.len()
            && (prev == b'^' || touches && (next.is_empty() || next.starts_with('+')))
        {
            charge = Some(i);
            continue;
        }
        let token = side[start..i].trim();
        if !token.is_empty() {
            list.push(parse_species(token)?);
        }
        start = i + 1;
    }
    Ok(list)
}

fn parse_species(raw: &str) -> Result<Species, &'static str> {
    let body = raw
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches(' ');
    if body.is_empty() {
        return Err(Lang::current().t("redox.empty_species"));
    }

    let (formula_part, charge) =
        extract_charge(body).ok_or_else(|| Lang::current().t("redox.invalid_formula"))?;
    let atoms = parse_atoms(formula_part)?;
    if atoms.is_empty() {
        return Err(Lang::current().t("redox.invalid_formula"));
    }

    Ok(Species {
        formula: String::from(body),
        atoms,
        charge,
    })
}

fn extract_charge(s: &str) -> Option<(&str, i32)> {
    let sign = match s.as_bytes().last() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return Some((s, 0)),
    };
    let body = &s[..s.len() - 1];
    let head = body.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &body[head.len()..];
    let magnitude = |digits: &str| {
        let value = digits.parse::<i32>().ok().filter(|value| *value < 100)?;
        Some(sign * value)
    };
    if let Some(formula) = head.strip_suffix('^') {
        return Some((
            formula,
            if digits.is_empty() {
                sign
            } else {
                magnitude(digits)?
            },
        ));
    }
    // Fe3+ and SO42- have a charge, AuCl4- has a count.
    if SYMBOLS.contains(&head) && head.len() == 2 && digits.len() == 1 {
        return Some((head, magnitude(digits)?));
    }
    if digits.len() == 2 {
        return Some((&body[..body.len() - 1], magnitude(&digits[1..])?));
    }
    Some((body, sign))
}

const MAX_COUNT: u32 = 9999;

fn parse_atoms(formula: &str) -> Result<Vec<(String, u32)>, &'static str> {
    let mut atoms: Vec<(String, u32)> = Vec::new();
    let b = formula.as_bytes();
    let mut i = 0;

    while i < b.len() {
        let grouped = b[i] == b'(';
        let part = if grouped {
            let mut depth = 1;
            let start = i + 1;
            i += 1;
            while i < b.len() && depth > 0 {
                if b[i] == b'(' {
                    depth += 1;
                } else if b[i] == b')' {
                    depth -= 1;
                }
                i += 1;
            }
            if depth != 0 {
                return Err(Lang::current().t("redox.unclosed"));
            }
            &formula[start..i - 1]
        } else if b[i].is_ascii_uppercase() {
            let start = i;
            i += 1;
            while i < b.len() && b[i].is_ascii_lowercase() {
                i += 1;
            }
            if !SYMBOLS.contains(&&formula[start..i]) {
                return Err(Lang::current().t("redox.unknown_symbol"));
            }
            &formula[start..i]
        } else {
            return Err(Lang::current().t("redox.unknown_symbol"));
        };
        let mut count = 0u32;
        while i < b.len() && b[i].is_ascii_digit() {
            count = count
                .saturating_mul(10)
                .saturating_add((b[i] - b'0') as u32);
            i += 1;
        }
        let count = count.max(1);
        if count > MAX_COUNT {
            return Err(Lang::current().t("redox.invalid_formula"));
        }
        if grouped {
            for (element, inner_count) in parse_atoms(part)? {
                add_atom(&mut atoms, &element, inner_count * count);
            }
            if atoms.iter().any(|(_, count)| *count > MAX_COUNT) {
                return Err(Lang::current().t("redox.invalid_formula"));
            }
        } else {
            add_atom(&mut atoms, part, count);
        }
    }
    Ok(atoms)
}

fn add_atom(atoms: &mut Vec<(String, u32)>, sym: &str, count: u32) {
    if let Some((_, existing)) = atoms.iter_mut().find(|(e, _)| e == sym) {
        *existing += count;
    } else {
        atoms.push((String::from(sym), count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(input: &str, balanced: &str, pairs: &[&str], spectators: &str) {
        let result = analyze_equation(input).unwrap_or_else(|error| panic!("{input}: {error}"));
        let found: Vec<_> = result.pairs.iter().map(|p| p.equation.as_str()).collect();
        assert_eq!(
            result.balanced_equation.as_deref().unwrap_or(""),
            balanced,
            "{input}"
        );
        assert_eq!(found, pairs, "{input}");
        assert_eq!(result.spectators.join(", "), spectators, "{input}");
    }

    #[test]
    fn salts_and_acids_react_as_ions() {
        check(
            "KMnO4 + FeSO4 + H2SO4 -> MnSO4 + Fe2(SO4)3 + K2SO4 + H2O",
            "2 KMnO4 + 10 FeSO4 + 8 H2SO4 -> 2 MnSO4 + 5 Fe2(SO4)3 + K2SO4 + 8 H2O",
            &["MnO4- + 8 H+ + 5 e- = Mn2+ + 4 H2O", "Fe2+ = Fe3+ + e-"],
            "K+, SO4^2-",
        );
        check(
            "KMnO4 + HCl -> KCl + MnCl2 + Cl2 + H2O",
            "2 KMnO4 + 16 HCl -> 2 KCl + 2 MnCl2 + 5 Cl2 + 8 H2O",
            &["MnO4- + 8 H+ + 5 e- = Mn2+ + 4 H2O", "2 Cl- = Cl2 + 2 e-"],
            "K+",
        );
        check(
            "Cu + HNO3 -> Cu(NO3)2 + NO + H2O",
            "3 Cu + 8 HNO3 -> 3 Cu(NO3)2 + 2 NO + 4 H2O",
            &["Cu = Cu2+ + 2 e-", "NO3- + 4 H+ + 3 e- = NO + 2 H2O"],
            "",
        );
        check(
            "Pb + PbO2 + H2SO4 -> PbSO4 + H2O",
            "Pb + PbO2 + 2 H2SO4 -> 2 PbSO4 + 2 H2O",
            &[
                "Pb + SO4^2- = PbSO4 + 2 e-",
                "PbO2 + SO4^2- + 4 H+ + 2 e- = PbSO4 + 2 H2O",
            ],
            "",
        );
        check(
            "AuCl4- + Sn2+ -> Au + Sn4+ + Cl-",
            "2 AuCl4- + 3 Sn2+ -> 2 Au + 3 Sn4+ + 8 Cl-",
            &["AuCl4- + 3 e- = Au + 4 Cl-", "Sn2+ = Sn4+ + 2 e-"],
            "",
        );
    }

    #[test]
    fn no_pair_without_a_change_in_oxidation() {
        check(
            "AgNO3 + NaCl -> AgCl + NaNO3",
            "AgNO3 + NaCl -> AgCl + NaNO3",
            &[],
            "NO3-, Na+",
        );
        check(
            "HCl + NaOH -> NaCl + H2O",
            "HCl + NaOH -> NaCl + H2O",
            &[],
            "Cl-, Na+",
        );
        check(
            "CO2 + H2O -> HCO3- + H+",
            "CO2 + H2O -> HCO3- + H+",
            &[],
            "",
        );
    }

    #[test]
    fn hydrogen_and_oxygen_form_pairs() {
        check(
            "Zn + HCl -> ZnCl2 + H2",
            "Zn + 2 HCl -> ZnCl2 + H2",
            &["Zn = Zn2+ + 2 e-", "2 H+ + 2 e- = H2"],
            "Cl-",
        );
        check(
            "H2+O2->H2O",
            "2 H2 + O2 -> 2 H2O",
            &["H2 = 2 H+ + 2 e-", "O2 + 4 H+ + 4 e- = 2 H2O"],
            "",
        );
        check(
            "C3H8 + O2 -> CO2 + H2O",
            "C3H8 + 5 O2 -> 3 CO2 + 4 H2O",
            &[
                "C3H8 + 6 H2O = 3 CO2 + 20 H+ + 20 e-",
                "O2 + 4 H+ + 4 e- = 2 H2O",
            ],
            "",
        );
        check(
            "H2O2 -> H2O + O2",
            "2 H2O2 -> 2 H2O + O2",
            &["H2O2 = O2 + 2 H+ + 2 e-", "H2O2 + 2 H+ + 2 e- = 2 H2O"],
            "",
        );
        check(
            "H2O2 + I- + H+ -> I2 + H2O",
            "H2O2 + 2 I- + 2 H+ -> I2 + 2 H2O",
            &["2 I- = I2 + 2 e-", "H2O2 + 2 H+ + 2 e- = 2 H2O"],
            "",
        );
        check(
            "MnO4- + H2O2 + H+ -> Mn2+ + O2 + H2O",
            "2 MnO4- + 5 H2O2 + 6 H+ -> 2 Mn2+ + 5 O2 + 8 H2O",
            &[
                "MnO4- + 8 H+ + 5 e- = Mn2+ + 4 H2O",
                "H2O2 = O2 + 2 H+ + 2 e-",
            ],
            "",
        );
        check(
            "K2Cr2O7 + H2O2 + H2SO4 -> K2SO4 + Cr2(SO4)3 + O2 + H2O",
            "K2Cr2O7 + 3 H2O2 + 4 H2SO4 -> K2SO4 + Cr2(SO4)3 + 3 O2 + 7 H2O",
            &[
                "Cr2O7^2- + 14 H+ + 6 e- = 2 Cr3+ + 7 H2O",
                "H2O2 = O2 + 2 H+ + 2 e-",
            ],
            "K+, SO4^2-",
        );
    }

    #[test]
    fn a_halide_is_counted_once() {
        let result = analyze_equation("Hg2Cl2 -> Hg + HgCl2").unwrap();
        assert_eq!(result.pairs[1].equation, "Hg2Cl2 + 2 Cl- = 2 HgCl2 + 2 e-");
    }

    #[test]
    fn one_element_can_be_oxidised_and_reduced() {
        check(
            "Cl2 + HO- -> Cl- + ClO- + H2O",
            "Cl2 + 2 HO- -> Cl- + ClO- + H2O",
            &["Cl2 + 2 e- = 2 Cl-", "Cl2 + 2 H2O = 2 ClO- + 4 H+ + 2 e-"],
            "",
        );
        check(
            "KClO3 + HCl -> KCl + Cl2 + H2O",
            "KClO3 + 6 HCl -> KCl + 3 Cl2 + 3 H2O",
            &[
                "2 ClO3- + 12 H+ + 10 e- = Cl2 + 6 H2O",
                "2 Cl- = Cl2 + 2 e-",
            ],
            "K+",
        );
        check(
            "Fe(CN)6^3- + I- -> Fe(CN)6^4- + I2",
            "2 Fe(CN)6^3- + 2 I- -> 2 Fe(CN)6^4- + I2",
            &["Fe(CN)6^3- + e- = Fe(CN)6^4-", "2 I- = I2 + 2 e-"],
            "",
        );
    }

    #[test]
    fn a_spectator_does_not_stop_the_balance() {
        check(
            "MnO4- + Fe2+ + H+ + K+ -> Mn2+ + Fe3+ + H2O + K+",
            "MnO4- + 5 Fe2+ + 8 H+ + K+ -> Mn2+ + 5 Fe3+ + 4 H2O + K+",
            &["MnO4- + 8 H+ + 5 e- = Mn2+ + 4 H2O", "Fe2+ = Fe3+ + e-"],
            "K+",
        );
    }

    #[test]
    fn plus_signs_and_charges() {
        for input in [
            "Fe2+ + Ce4+ -> Fe3+ + Ce3+",
            "Fe2++Ce4+->Fe3++Ce3+",
            "Fe^2+ + Ce^4+ = Fe^3+ + Ce^3+",
        ] {
            let result = analyze_equation(input).unwrap();
            assert!(result.balanced_equation.is_some(), "{input}");
            assert_eq!(result.pairs.len(), 2, "{input}");
        }
        for (input, balanced) in [
            ("Zn+Cu2+->Zn2++Cu", "Zn + Cu2+ -> Zn2+ + Cu"),
            ("Ag^+ + Cu -> Ag + Cu2+", "2 Ag^+ + Cu -> 2 Ag + Cu2+"),
            ("H2+ O2 -> H2O", "2 H2 + O2 -> 2 H2O"),
            ("S2O82- + I- -> SO42- + I2", "S2O82- + 2 I- -> 2 SO42- + I2"),
        ] {
            let result = analyze_equation(input).unwrap();
            assert_eq!(
                result.balanced_equation.as_deref(),
                Some(balanced),
                "{input}"
            );
        }
    }

    #[test]
    fn nonsense_is_refused() {
        for input in [
            "Hcl + Zn -> H2",
            "E- + H+ -> H2",
            "H99999999999 -> H2",
            "H^999+ -> H2",
        ] {
            assert!(analyze_equation(input).is_err(), "{input}");
        }
        let large = "Fe9973Cu9967 + Zn9949Fe9941 + Cu9931Zn9929 -> Fe9923Zn9907 + Cu9901Fe9887 + Zn9883Cu9871";
        let _ = analyze_equation(large);
    }
}
