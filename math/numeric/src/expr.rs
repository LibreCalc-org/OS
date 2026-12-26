// SPDX-License-Identifier: GPL-3.0-only

use alloc::{string::String, vec::Vec};
use librecalc_shared::shared;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Angle {
    #[default]
    Rad,
    Deg,
    Grad,
}

impl Angle {
    pub fn from_setting(value: u32) -> Self {
        match value {
            1 => Angle::Deg,
            2 => Angle::Grad,
            _ => Angle::Rad,
        }
    }

    fn radians(self) -> f64 {
        match self {
            Angle::Rad => 1.0,
            Angle::Deg => core::f64::consts::PI / 180.0,
            Angle::Grad => core::f64::consts::PI / 200.0,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Error {
    Empty,
    Syntax,
    Unknown(String),
    TooComplex,
}

#[derive(Clone, Copy, Default)]
pub struct Names<'a> {
    pub variables: &'a [&'a str],
    pub functions: &'a [&'a str],
    pub constant: Option<&'a dyn Fn(&str) -> Option<f64>>,
}

impl<'a> Names<'a> {
    pub const fn variables(variables: &'a [&'a str]) -> Self {
        Names {
            variables,
            functions: &[],
            constant: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Func1 {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Ln,
    Log10,
    Exp,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Sign,
    Frac,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Func2 {
    Root,
    LogB,
    Min,
    Max,
    Mod,
    Comb,
    Perm,
    Gcd,
    Lcm,
}

const FUNCS1: [(&str, Func1); 29] = [
    ("sin", Func1::Sin),
    ("cos", Func1::Cos),
    ("tan", Func1::Tan),
    ("asin", Func1::Asin),
    ("acos", Func1::Acos),
    ("atan", Func1::Atan),
    ("arcsin", Func1::Asin),
    ("arccos", Func1::Acos),
    ("arctan", Func1::Atan),
    ("sinh", Func1::Sinh),
    ("cosh", Func1::Cosh),
    ("tanh", Func1::Tanh),
    ("asinh", Func1::Asinh),
    ("acosh", Func1::Acosh),
    ("atanh", Func1::Atanh),
    ("arsinh", Func1::Asinh),
    ("arcosh", Func1::Acosh),
    ("artanh", Func1::Atanh),
    ("ln", Func1::Ln),
    ("log", Func1::Log10),
    ("exp", Func1::Exp),
    ("sqrt", Func1::Sqrt),
    ("abs", Func1::Abs),
    ("floor", Func1::Floor),
    ("ceil", Func1::Ceil),
    ("round", Func1::Round),
    ("sign", Func1::Sign),
    ("frac", Func1::Frac),
    ("int", Func1::Floor),
];

const FUNCS2: [(&str, Func2); 11] = [
    ("root", Func2::Root),
    ("logb", Func2::LogB),
    ("min", Func2::Min),
    ("max", Func2::Max),
    ("mod", Func2::Mod),
    ("comb", Func2::Comb),
    ("nCr", Func2::Comb),
    ("perm", Func2::Perm),
    ("nPr", Func2::Perm),
    ("gcd", Func2::Gcd),
    ("lcm", Func2::Lcm),
];

#[derive(Clone, PartialEq, Debug)]
enum Op {
    Num(f64),
    Var(u8),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Fact,
    F1(Func1),
    F2(Func2),
    Call(u8, u8),
}

const STACK: usize = 48;

#[derive(Clone, PartialEq, Debug)]
pub struct Expr {
    ops: Vec<Op>,
    radians: f64,
}

impl Expr {
    pub fn eval(&self, variables: &[f64]) -> f64 {
        self.eval_with(variables, &mut |_, _| f64::NAN)
    }

    #[shared("librecalc_expr_eval", Expr)]
    pub fn eval_with(&self, variables: &[f64], call: &mut dyn FnMut(usize, &[f64]) -> f64) -> f64 {
        let mut stack = [0.0f64; STACK];
        let mut top = 0;
        for op in &self.ops {
            match *op {
                Op::Num(value) => {
                    stack[top] = value;
                    top += 1;
                }
                Op::Var(slot) => {
                    stack[top] = variables
                        .get(usize::from(slot))
                        .copied()
                        .unwrap_or(f64::NAN);
                    top += 1;
                }
                Op::Neg => stack[top - 1] = -stack[top - 1],
                Op::Fact => stack[top - 1] = factorial(stack[top - 1]),
                Op::F1(func) => stack[top - 1] = self.apply1(func, stack[top - 1]),
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow | Op::F2(_) => {
                    top -= 1;
                    let (a, b) = (stack[top - 1], stack[top]);
                    stack[top - 1] = match *op {
                        Op::Add => a + b,
                        Op::Sub => a - b,
                        Op::Mul => a * b,
                        Op::Div => a / b,
                        Op::Pow => power(a, b),
                        Op::F2(func) => apply2(func, a, b),
                        _ => unreachable!(),
                    };
                }
                Op::Call(index, count) => {
                    let count = usize::from(count);
                    top -= count;
                    stack[top] = call(usize::from(index), &stack[top..top + count]);
                    top += 1;
                }
            }
        }
        if top == 1 { stack[0] } else { f64::NAN }
    }

    pub fn uses_variable(&self, slot: usize) -> bool {
        self.ops.iter().any(|op| *op == Op::Var(slot as u8))
    }

    pub fn calls(&self, index: usize) -> bool {
        self.ops
            .iter()
            .any(|op| matches!(op, Op::Call(called, _) if usize::from(*called) == index))
    }

    fn sin_cos(&self, x: f64) -> (f64, f64) {
        if self.radians == 1.0 {
            return (libm::sin(x), libm::cos(x));
        }
        let right = libm::round(core::f64::consts::FRAC_PI_2 / self.radians);
        let x = x % (4.0 * right);
        let turns = x / right;
        if turns == libm::trunc(turns) {
            return match (turns as i32).rem_euclid(4) {
                0 => (0.0, 1.0),
                1 => (1.0, 0.0),
                2 => (0.0, -1.0),
                _ => (-1.0, 0.0),
            };
        }
        (libm::sin(x * self.radians), libm::cos(x * self.radians))
    }

    fn apply1(&self, func: Func1, x: f64) -> f64 {
        let r = self.radians;
        match func {
            Func1::Sin => self.sin_cos(x).0,
            Func1::Cos => self.sin_cos(x).1,
            Func1::Tan => {
                // tan(90°) is undefined, not 1.6E16.
                let (sin, cos) = self.sin_cos(x);
                if libm::fabs(cos) < 1e-15 {
                    f64::NAN
                } else {
                    sin / cos
                }
            }
            Func1::Asin => libm::asin(x) / r,
            Func1::Acos => libm::acos(x) / r,
            Func1::Atan => libm::atan(x) / r,
            Func1::Sinh => libm::sinh(x),
            Func1::Cosh => libm::cosh(x),
            Func1::Tanh => libm::tanh(x),
            Func1::Asinh => libm::asinh(x),
            Func1::Acosh if x < 1.0 => f64::NAN,
            Func1::Acosh => libm::acosh(x),
            Func1::Atanh => libm::atanh(x),
            Func1::Ln => libm::log(x),
            Func1::Log10 => libm::log10(x),
            Func1::Exp => libm::exp(x),
            Func1::Sqrt => libm::sqrt(x),
            Func1::Abs => libm::fabs(x),
            Func1::Floor => libm::floor(x),
            Func1::Ceil => libm::ceil(x),
            Func1::Round => libm::round(x),
            Func1::Sign => {
                if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    x
                }
            }
            Func1::Frac => x - libm::floor(x),
        }
    }
}

/// a^b, with odd roots of negative numbers: (-8)^(1/3) = -2 and (-8)^(2/3) = 4.
fn power(a: f64, b: f64) -> f64 {
    let value = libm::pow(a, b);
    if value.is_nan() && a < 0.0 && b.is_finite() {
        // b close to 1/q for an odd q.
        let q = libm::round(1.0 / b);
        if q != 0.0 && libm::fabs(1.0 / b - q) < 1e-9 && q % 2.0 != 0.0 {
            return -libm::pow(-a, b);
        }
        for q in (3..100).step_by(2) {
            let p = libm::round(b * f64::from(q));
            if libm::fabs(b - p / f64::from(q)) <= f64::EPSILON * libm::fabs(b) {
                let size = libm::pow(-a, b);
                return if p % 2.0 == 0.0 { size } else { -size };
            }
        }
    }
    value
}

fn integer(x: f64) -> Option<u64> {
    (x >= 0.0 && x == libm::floor(x) && x < 1e15).then_some(x as u64)
}

pub(crate) fn factorial(x: f64) -> f64 {
    match integer(x) {
        Some(n) if n <= 170 => (1..=n).fold(1.0, |product, k| product * k as f64),
        Some(_) => f64::INFINITY,
        None if x > -1.0 => libm::tgamma(x + 1.0),
        None => f64::NAN,
    }
}

fn apply2(func: Func2, a: f64, b: f64) -> f64 {
    match func {
        Func2::Root => {
            if a == 0.0 {
                f64::NAN
            } else {
                power(b, 1.0 / a)
            }
        }
        Func2::LogB if a <= 0.0 || a == 1.0 => f64::NAN,
        Func2::LogB => libm::log(b) / libm::log(a),
        Func2::Min | Func2::Max if a.is_nan() || b.is_nan() => f64::NAN,
        Func2::Min => a.min(b),
        Func2::Max => a.max(b),
        Func2::Mod => {
            let rest = a % b;
            if rest != 0.0 && (rest < 0.0) != (b < 0.0) {
                rest + b
            } else {
                rest
            }
        }
        Func2::Comb | Func2::Perm => match (integer(a), integer(b)) {
            (Some(n), Some(k)) if k <= n => {
                let k = if func == Func2::Comb { k.min(n - k) } else { k };
                // The product grows, so it overflows within about 1000 steps however big k is.
                let mut product = 1.0;
                for i in 0..k {
                    let (times, by) = ((n - i) as f64, (i + 1) as f64);
                    product = match func {
                        Func2::Perm => product * times,
                        _ if product > 1e290 => product * (times / by),
                        _ => product * times / by,
                    };
                    if product.is_infinite() {
                        break;
                    }
                }
                product
            }
            (Some(_), Some(_)) => 0.0,
            _ => f64::NAN,
        },
        Func2::Gcd | Func2::Lcm => match (integer(libm::fabs(a)), integer(libm::fabs(b))) {
            (Some(x), Some(y)) => {
                let (mut p, mut q) = (x, y);
                while q != 0 {
                    (p, q) = (q, p % q);
                }
                match func {
                    Func2::Gcd => p as f64,
                    _ if p == 0 => 0.0,
                    _ => (x / p) as f64 * y as f64,
                }
            }
            _ => f64::NAN,
        },
    }
}

pub fn value_of(text: &str, angle: Angle) -> Option<f64> {
    let value = parse(text, &Names::default(), angle).ok()?.eval(&[]);
    value.is_finite().then_some(value)
}

/// Parses `text`. Multiplication may be implicit (`2x`, `3(x+1)`, `xsin(x)`, `2π`); `-x^2` is
/// `-(x^2)`; `^` groups from the right; `E` after a number is its exponent (`3E-2`).
#[shared("librecalc_expr_parse")]
pub fn parse(text: &str, names: &Names, angle: Angle) -> Result<Expr, Error> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.is_empty() {
        return Err(Error::Empty);
    }
    let mut parser = Parser {
        chars,
        at: 0,
        names,
        ops: Vec::new(),
        depth: 0,
    };
    parser.sum()?;
    if parser.at != parser.chars.len() {
        return Err(Error::Syntax);
    }
    // The stack never holds more than the depth this simulation reaches.
    let mut depth = 0usize;
    let mut deepest = 0;
    for op in &parser.ops {
        depth = match op {
            Op::Num(_) | Op::Var(_) => depth + 1,
            Op::Neg | Op::Fact | Op::F1(_) => depth,
            Op::Call(_, count) => depth + 1 - usize::from(*count),
            _ => depth - 1,
        };
        deepest = deepest.max(depth);
    }
    if deepest > STACK {
        return Err(Error::TooComplex);
    }
    Ok(Expr {
        ops: parser.ops,
        radians: angle.radians(),
    })
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    names: &'a Names<'a>,
    ops: Vec<Op>,
    depth: usize,
}

/// How deeply operands may nest, so that parsing fits in an app's stack.
const MAX_DEPTH: usize = 32;

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let eaten = self.peek() == Some(c);
        self.at += usize::from(eaten);
        eaten
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(Error::Syntax)
        }
    }

    fn sum(&mut self) -> Result<(), Error> {
        self.product()?;
        loop {
            let op = match self.peek() {
                Some('+') => Op::Add,
                Some('-' | '−') => Op::Sub,
                _ => return Ok(()),
            };
            self.at += 1;
            self.product()?;
            self.ops.push(op);
        }
    }

    fn product(&mut self) -> Result<(), Error> {
        self.unary()?;
        loop {
            let op = match self.peek() {
                Some('*' | '×' | '·') => {
                    self.at += 1;
                    Op::Mul
                }
                Some('/' | '÷') => {
                    self.at += 1;
                    Op::Div
                }
                Some(c) if c.is_ascii_alphanumeric() || "(.√πℯ".contains(c) => Op::Mul,
                _ => return Ok(()),
            };
            self.unary()?;
            self.ops.push(op);
        }
    }

    fn nested(&mut self, parse: fn(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        if self.depth >= MAX_DEPTH {
            return Err(Error::TooComplex);
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn unary(&mut self) -> Result<(), Error> {
        self.nested(Self::signed)
    }

    fn signed(&mut self) -> Result<(), Error> {
        match self.peek() {
            Some('-' | '−') => {
                self.at += 1;
                self.unary()?;
                self.ops.push(Op::Neg);
                Ok(())
            }
            Some('+') => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<(), Error> {
        self.postfix()?;
        if self.eat('^') {
            self.unary()?;
            self.ops.push(Op::Pow);
        }
        Ok(())
    }

    fn postfix(&mut self) -> Result<(), Error> {
        self.primary()?;
        loop {
            match self.peek() {
                Some('!') => self.ops.push(Op::Fact),
                Some('²') => self.ops.extend([Op::Num(2.0), Op::Pow]),
                _ => return Ok(()),
            }
            self.at += 1;
        }
    }

    fn primary(&mut self) -> Result<(), Error> {
        self.nested(Self::operand)
    }

    fn operand(&mut self) -> Result<(), Error> {
        let Some(c) = self.peek() else {
            return Err(Error::Syntax);
        };
        match c {
            '0'..='9' | '.' => self.number(),
            '(' => {
                self.at += 1;
                self.sum()?;
                // A missing `)` at the end is forgiven: `sin(x` is `sin(x)`.
                if !self.eat(')') && self.at != self.chars.len() {
                    return Err(Error::Syntax);
                }
                Ok(())
            }
            '|' => {
                self.at += 1;
                self.sum()?;
                self.expect('|')?;
                self.ops.push(Op::F1(Func1::Abs));
                Ok(())
            }
            '√' => {
                self.at += 1;
                self.primary()?;
                self.ops.push(Op::F1(Func1::Sqrt));
                Ok(())
            }
            'π' => {
                self.at += 1;
                self.ops.push(Op::Num(core::f64::consts::PI));
                Ok(())
            }
            'ℯ' => {
                self.at += 1;
                self.ops.push(Op::Num(core::f64::consts::E));
                Ok(())
            }
            c if c.is_ascii_alphabetic() => self.name(),
            _ => Err(Error::Syntax),
        }
    }

    fn number(&mut self) -> Result<(), Error> {
        let start = self.at;
        while matches!(self.peek(), Some('0'..='9' | '.')) {
            self.at += 1;
        }
        let mut text: String = self.chars[start..self.at].iter().collect();
        // An exponent: E or ᴇ, then a signed integer. `2E` alone is 2 times the variable E.
        if matches!(self.peek(), Some('E' | 'ᴇ')) {
            let mut end = self.at + 1;
            if matches!(self.chars.get(end), Some('-' | '−' | '+')) {
                end += 1;
            }
            let digits = end;
            while matches!(self.chars.get(end), Some('0'..='9')) {
                end += 1;
            }
            if end > digits {
                text.push('e');
                for &c in &self.chars[self.at + 1..end] {
                    text.push(if c == '−' { '-' } else { c });
                }
                self.at = end;
            }
        }
        let value = crate::parse_float(&text).map_err(|_| Error::Syntax)?;
        self.ops.push(Op::Num(value));
        Ok(())
    }

    fn name(&mut self) -> Result<(), Error> {
        let mut end = self.at;
        while self.chars.get(end).is_some_and(|c| c.is_ascii_alphabetic()) {
            end += 1;
        }
        let letters: String = self.chars[self.at..end].iter().collect();
        let call = |name: &str| {
            letters.starts_with(name) && self.chars.get(self.at + name.len()) == Some(&'(')
        };

        let names = self.names;
        // Longest first among the functions that are called here.
        let mut best: Option<(usize, Named)> = None;
        let mut consider = |length: usize, named: Named| {
            if best.as_ref().is_none_or(|(longest, _)| length > *longest) {
                best = Some((length, named));
            }
        };
        for (index, name) in names.functions.iter().enumerate() {
            if call(name) {
                consider(name.len(), Named::Call(index));
            }
        }
        for (name, func) in FUNCS1 {
            if call(name) {
                consider(name.len(), Named::F1(func));
            }
        }
        for (name, func) in FUNCS2 {
            if call(name) {
                consider(name.len(), Named::F2(func));
            }
        }
        for (slot, name) in names.variables.iter().enumerate() {
            if letters.starts_with(name) {
                consider(name.len(), Named::Var(slot));
            }
        }
        for name in ["pi", "Ans"] {
            if letters.starts_with(name) {
                consider(name.len(), Named::Constant);
            }
        }
        let (length, named) = best.unwrap_or((1, Named::Constant));
        let name: String = letters[..length].into();
        self.at += length;
        match named {
            Named::Var(slot) => self.ops.push(Op::Var(slot as u8)),
            Named::Constant => {
                let value = match name.as_str() {
                    "pi" => Some(core::f64::consts::PI),
                    "e" => Some(core::f64::consts::E),
                    _ => names.constant.and_then(|constant| constant(&name)),
                };
                self.ops.push(Op::Num(value.ok_or(Error::Unknown(name))?));
            }
            Named::F1(func) => {
                self.arguments(1)?;
                self.ops.push(Op::F1(func));
            }
            Named::F2(func) => {
                self.arguments(2)?;
                self.ops.push(Op::F2(func));
            }
            Named::Call(index) => {
                let count = self.arguments(0)?;
                self.ops.push(Op::Call(index as u8, count as u8));
            }
        }
        Ok(())
    }

    fn arguments(&mut self, count: usize) -> Result<usize, Error> {
        self.expect('(')?;
        let mut found = 0;
        loop {
            self.sum()?;
            found += 1;
            if !self.eat(',') {
                break;
            }
        }
        if !self.eat(')') && self.at != self.chars.len() {
            return Err(Error::Syntax);
        }
        if count != 0 && found != count || found > STACK {
            return Err(Error::Syntax);
        }
        Ok(found)
    }
}

enum Named {
    Var(usize),
    Constant,
    F1(Func1),
    F2(Func2),
    Call(usize),
}

const ALGEBRA: &[&str] = &[
    "Im",
    "Re",
    "adj",
    "arccosh",
    "arcsinh",
    "arctanh",
    "arg",
    "binomial",
    "ceiling",
    "conj",
    "cross",
    "d",
    "defint",
    "denominator",
    "deriv",
    "derivn",
    "det",
    "diff",
    "dim",
    "dot",
    "eigenval",
    "eigenvals",
    "erf",
    "erfc",
    "expand",
    "factor",
    "float",
    "hadamard",
    "im",
    "imag",
    "integral",
    "inv",
    "lgamma",
    "lim",
    "mag",
    "minor",
    "nroots",
    "numerator",
    "polar",
    "prod",
    "product",
    "rationalize",
    "re",
    "real",
    "rect",
    "rev",
    "roots",
    "sgn",
    "simplify",
    "solve",
    "subst",
    "substitute",
    "sum",
    "tangent",
    "tangente",
    "taylor",
    "tgamma",
    "trace",
    "transpose",
    "unit",
    "zero",
];

const EXPANDED: usize = 2000;

fn next_name(text: &str) -> (&str, bool) {
    let end = text
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let run = &text[..end];
    let known = || {
        FUNCS1.iter().any(|(name, _)| *name == run)
            || FUNCS2.iter().any(|(name, _)| *name == run)
            || ALGEBRA.contains(&run)
    };
    if text[end..].starts_with('(') && known() {
        return (run, true);
    }
    let constant = ["Ans", "ans", "pi", "PI"];
    let constant = constant.into_iter().find(|name| text.starts_with(name));
    (&text[..constant.map_or(1, str::len)], constant.is_some())
}

fn closing(text: &str) -> Option<usize> {
    let mut depth = 0;
    text.char_indices().find_map(|(at, c)| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        (depth == 0).then_some(at)
    })
}

#[shared("librecalc_expr_expand")]
pub fn expand(text: &str, body: &dyn Fn(&str) -> Option<String>) -> String {
    expand_in(text, None, body, 0).unwrap_or_else(|| text.into())
}

fn expand_in(
    text: &str,
    x: Option<&str>,
    body: &dyn Fn(&str) -> Option<String>,
    depth: u32,
) -> Option<String> {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(c) = rest.chars().next() {
        if out.len() > EXPANDED {
            return None;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let (name, whole) = next_name(rest);
        rest = &rest[name.len()..];
        let called = !whole && rest.starts_with('(');
        if let Some(function) = called.then(|| body(name)).flatten() {
            let end = closing(rest).filter(|_| depth < 8)?;
            let argument = expand_in(&rest[1..end], x, body, depth + 1)?;
            let value = expand_in(&function, Some(&argument), body, depth + 1)?;
            out.extend(["(", &value, ")"]);
            rest = &rest[end + 1..];
        } else if let Some(x) = x.filter(|_| name == "x") {
            out.extend(["(", x, ")"]);
        } else {
            out.push_str(name);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(text: &str, x: f64) -> f64 {
        parse(text, &Names::variables(&["x"]), Angle::Rad)
            .unwrap()
            .eval(&[x])
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn arithmetic() {
        assert_eq!(eval("1+2*3", 0.0), 7.0);
        assert_eq!(eval("(1+2)*3", 0.0), 9.0);
        assert_eq!(eval("2^3^2", 0.0), 512.0);
        assert_eq!(eval("-x^2", 3.0), -9.0);
        assert_eq!(eval("2^-1", 0.0), 0.5);
        assert_eq!(eval("2x^2-3", 2.0), 5.0);
        assert_eq!(eval("3(x+1)", 1.0), 6.0);
        assert_eq!(eval("x/2x", 4.0), 8.0);
        assert_eq!(eval("5!", 0.0), 120.0);
        assert_eq!(eval("3E-2", 0.0), 0.03);
        assert_eq!(eval("1.5E3x", 2.0), 3000.0);
        assert_eq!(eval("x²", 3.0), 9.0);
        assert_eq!(eval("|x-5|", 2.0), 3.0);
        assert_eq!(eval("(-8)^(1/3)", 0.0), -2.0);
        assert_eq!(eval("root(3,27)", 0.0), 3.0);
        assert_eq!(eval("comb(5,2)", 0.0), 10.0);
        assert_eq!(eval("perm(5,2)", 0.0), 20.0);
        assert_eq!(eval("gcd(12,18)+lcm(4,6)", 0.0), 18.0);
        assert!(close(eval("logb(2,8)", 0.0), 3.0));
        assert!(close(eval("log(1000)", 0.0), 3.0));
    }

    #[test]
    fn functions_and_constants() {
        assert!(close(eval("sin(πx)", 0.5), 1.0));
        assert!(close(eval("xsin(x)", 1.0), 1f64.sin()));
        assert!(close(eval("√x+√(x+5)", 4.0), 5.0));
        assert!(close(eval("2π", 0.0), 2.0 * core::f64::consts::PI));
        assert!(close(eval("e^x", 1.0), core::f64::consts::E));
        assert!(close(eval("ln(e)", 0.0), 1.0));
        assert!(close(eval("exp(x)", 0.0), 1.0));
        assert!(close(eval("sin(x", 1.0), 1f64.sin()));
        assert!(eval("ln(x)", -1.0).is_nan());
        let degrees = parse("sin(x)", &Names::variables(&["x"]), Angle::Deg).unwrap();
        assert!(close(degrees.eval(&[30.0]), 0.5));
        assert!(degrees.eval(&[90.0]) == 1.0);
        assert!(
            parse("tan(x)", &Names::variables(&["x"]), Angle::Deg)
                .unwrap()
                .eval(&[90.0])
                .is_nan()
        );
    }

    #[test]
    fn names() {
        let constant = |name: &str| (name == "A").then_some(2.0);
        let names = Names {
            variables: &["n"],
            functions: &["u", "v"],
            constant: Some(&constant),
        };
        let expr = parse("u(n-1)+2v(n)+A", &names, Angle::Rad).unwrap();
        assert!(expr.calls(0) && expr.calls(1) && expr.uses_variable(0));
        let value = expr.eval_with(&[5.0], &mut |index, args| [10.0, 100.0][index] + args[0]);
        assert_eq!(value, 14.0 + 210.0 + 2.0);
        assert_eq!(
            parse("B", &names, Angle::Rad),
            Err(Error::Unknown("B".into()))
        );
        assert_eq!(parse("2+", &names, Angle::Rad), Err(Error::Syntax));
        assert_eq!(parse("", &names, Angle::Rad), Err(Error::Empty));
        assert_eq!(value_of("3/4", Angle::Rad), Some(0.75));
        assert_eq!(value_of("2√9", Angle::Rad), Some(6.0));
        assert_eq!(value_of("x", Angle::Rad), None);
        assert_eq!(value_of("sin(90)", Angle::Deg), Some(1.0));
    }

    #[test]
    fn domains_and_exact_values() {
        for (text, unit) in [
            ("tan(990)", Angle::Deg),
            ("tan(-10710)", Angle::Deg),
            ("tan(100)", Angle::Grad),
        ] {
            assert_eq!(value_of(text, unit), None, "{text}");
        }
        for text in ["sin(180)", "cos(90)", "tan(180)", "cos(-270)", "sin(720)"] {
            assert_eq!(value_of(text, Angle::Deg), Some(0.0), "{text}");
        }
        assert!(eval("min(√x,2)", -1.0).is_nan() && eval("max(ln(x),0)", -1.0).is_nan());
        assert!(eval("logb(1,5)", 0.0).is_nan() && eval("logb(0,5)", 0.0).is_nan());
        assert!(eval("acosh(-7453687.3)", 0.0).is_nan());
        assert_eq!(
            eval("lcm(10000000019,10000000033)", 0.0),
            10000000019.0 * 10000000033.0
        );
        assert_eq!(eval("mod(2^54,7)", 0.0), 1.0);
        assert_eq!(eval("mod(-7,3)", 0.0), 2.0);
        assert_eq!(eval("mod(7,-3)", 0.0), -2.0);
        assert!(eval("comb(1022,511)", 0.0).is_finite());
        assert_eq!(eval("√(4)!", 0.0), 2.0);
        assert_eq!(eval("√(x)^2", 5.0).round(), 5.0);
        assert!(close(eval("x^(2/3)", -8.0), 4.0) && close(eval("x^(3/5)", -32.0), -8.0));
        assert!(eval("x^0.6667", -8.0).is_nan() && eval("x^0.5", -8.0).is_nan());
    }

    #[test]
    fn expands_stored_functions() {
        let body = |name: &str| match name {
            "f" => Some("2x".into()),
            "g" => Some("exp(x)+f(x)".into()),
            "h" => Some("h(x)+1".into()),
            _ => None,
        };
        let expand = |text| expand(text, &body);
        assert_eq!(expand("f(3)+1"), "(2(3))+1");
        assert_eq!(expand("xf(x+1)"), "x(2(x+1))");
        assert_eq!(expand("g(2)"), "(exp((2))+(2((2))))");
        assert_eq!(expand("exp(1)+sinh(2)+erf(x)"), "exp(1)+sinh(2)+erf(x)");
        assert_eq!(expand("p(2)+f"), "p(2)+f");
        assert_eq!(expand("h(1)"), "h(1)");
        assert_eq!(expand("f(3"), "f(3");
        assert_eq!(expand("f(f(1))-2E3"), "(2((2(1))))-2E3");
    }
}
