// SPDX-License-Identifier: GPL-3.0-only
//! Translates between Calcul's syntax and Eigenmath's.
//!
//! Calcul writes `ln`, `log` (base 10), `asin`, `√`, `π`, `e`, `sum(f, n, a, b)`... Eigenmath
//! writes `log` (natural), `arcsin`, `sqrt`, `pi`, `exp(1)`, `sum(n, a, b, f)`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use librecalc_math::{AngleMode, MathErr};

use crate::cas::run;

pub struct Request {
    pub expression: String,
    pub root: Option<String>,
    /// For solve() of a system: the unknowns, in the order of the values in the result.
    pub unknowns: Vec<String>,
    /// solve() gives a list of values, not a vector.
    pub list: bool,
    pub base_10: bool,
    /// Contains an inverse function converted to degrees or grads: with a decimal argument, its
    /// result is one too.
    pub converted: bool,
}

pub fn to_eigenmath(input: &str, angle: AngleMode) -> Result<Request, MathErr> {
    let mut translator = Translator::new(angle);
    let (expression, root) = match translator.equation_call(input)? {
        Some((expression, unknown)) => (expression, Some(unknown)),
        None => (translator.expression(input)?, None),
    };
    if !translator.brackets.is_empty() {
        return Err(MathErr::Syntax);
    }
    Ok(Request {
        expression,
        root,
        unknowns: translator.unknowns,
        list: translator.list,
        base_10: translator.base_10,
        converted: translator.converted,
    })
}

struct Translator<'a> {
    angle: AngleMode,
    unknowns: Vec<String>,
    list: bool,
    base_10: bool,
    converted: bool,
    /// The `[` still open: true for an index, `A[1]`, false for a vector or matrix, `[1,2]`,
    /// which Eigenmath writes `(1,2)`.
    brackets: Vec<bool>,
    /// The variables that belong to a call, like the A of deriv(A^2,A): not the stored ones.
    bound: Vec<&'a str>,
    depth: usize,
}

/// How deeply calls may nest, so that translating fits in an app's stack.
const MAX_DEPTH: usize = 32;

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Splits `(a, b, c)rest` into `["a", "b", "c"]` and `rest`.
fn split_call(text: &str) -> Result<(Vec<&str>, &str), MathErr> {
    let mut depth = 0;
    let mut args = Vec::new();
    let mut start = 1;
    for (index, c) in text.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    args.push(&text[start..index]);
                    if args.len() == 1 && args[0].trim().is_empty() {
                        args.clear();
                    }
                    return Ok((args, &text[index + 1..]));
                }
            }
            ',' if depth == 1 => {
                args.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    Err(MathErr::Syntax)
}

/// The exponent the EE key types after a number, `E3` or `E-3`, and the length of its text.
fn exponent(text: &str) -> Option<(String, usize)> {
    let after = text.strip_prefix('E').or_else(|| text.strip_prefix('ᴇ'))?;
    let (negative, digits) = match after.chars().next() {
        Some(sign @ ('-' | '−')) => (true, &after[sign.len_utf8()..]),
        Some('+') => (false, &after[1..]),
        _ => (false, after),
    };
    let count = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if count == 0 {
        return None;
    }
    let sign = if negative { "-" } else { "" };
    let length = text.len() - digits.len() + count;
    Some((format!("{sign}{}", &digits[..count]), length))
}

const FUNCTIONS: &[&str] = &[
    "Im",
    "Re",
    "abs",
    "acos",
    "acosh",
    "adj",
    "arccos",
    "arccosh",
    "arcsin",
    "arcsinh",
    "arctan",
    "arctanh",
    "arg",
    "asin",
    "asinh",
    "atan",
    "atanh",
    "binomial",
    "ceil",
    "ceiling",
    "comb",
    "conj",
    "cos",
    "cosh",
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
    "exp",
    "expand",
    "factor",
    "float",
    "floor",
    "frac",
    "gcd",
    "hadamard",
    "im",
    "imag",
    "int",
    "integral",
    "inv",
    "lcm",
    "lgamma",
    "lim",
    "ln",
    "log",
    "log10",
    "logb",
    "mag",
    "max",
    "min",
    "minor",
    "mod",
    "nCr",
    "nPr",
    "nroots",
    "numerator",
    "perm",
    "polar",
    "prod",
    "product",
    "rationalize",
    "re",
    "real",
    "rect",
    "root",
    "roots",
    "round",
    "sgn",
    "sign",
    "simplify",
    "sin",
    "sinh",
    "solve",
    "sqrt",
    "subst",
    "substitute",
    "sum",
    "tan",
    "tangent",
    "tangente",
    "tanh",
    "taylor",
    "tgamma",
    "trace",
    "transpose",
    "unit",
    "zero",
];

/// The name at the start of `text`, which starts with a letter, and whether it is called. As in
/// the numeric engine, letters side by side are a product, unless they are a function's name.
fn first_name(text: &str) -> (&str, bool) {
    let letters = text
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let length = match &text[..letters] {
        "log" if text[letters..].starts_with("10(") => letters + 2,
        _ => letters,
    };
    if text[length..].starts_with('(') && FUNCTIONS.contains(&&text[..length]) {
        return (&text[..length], true);
    }
    let constant = ["Ans", "ans", "pi", "PI"]
        .into_iter()
        .find(|name| text.starts_with(name));
    (&text[..constant.map_or(1, str::len)], false)
}

#[cfg(any(target_os = "none", test))]
pub fn numeric_only(input: &str, assigned: &dyn Fn(&str) -> bool) -> Option<bool> {
    let mut calculus = false;
    is_numeric(input, assigned, &mut Vec::new(), &mut calculus).then_some(calculus)
}

#[cfg(any(target_os = "none", test))]
fn is_numeric<'a>(
    input: &'a str,
    assigned: &dyn Fn(&str) -> bool,
    bound: &mut Vec<&'a str>,
    calculus: &mut bool,
) -> bool {
    let mut check = |rest: &mut &'a str| {
        let c = rest.chars().next()?;
        if !c.is_ascii_alphanumeric() && c != '.' {
            *rest = &rest[c.len_utf8()..];
            return Some(());
        }
        if !c.is_ascii_alphabetic() {
            *rest = &rest[operand_length(rest).ok()?..];
            return Some(());
        }
        let (name, called) = first_name(rest);
        *rest = &rest[name.len()..];
        if !called {
            let known = matches!(name, "e" | "i" | "pi" | "PI" | "ans" | "Ans");
            return (known || bound.contains(&name) || assigned(name)).then_some(());
        }
        let (mut args, after) = split_call(rest).ok()?;
        *rest = after;
        let integral = matches!((name, args.len()), ("deriv", 3) | ("int" | "integral", 4));
        *calculus |= integral;
        if integral || matches!((name, args.len()), ("sum" | "prod" | "product", 4)) {
            bound.push(Some(args.remove(1).trim()).filter(|name| is_variable(name))?);
            let inside = is_numeric(args.remove(0), assigned, bound, calculus);
            bound.pop();
            inside.then_some(())?;
        }
        args.iter()
            .all(|arg| is_numeric(arg, assigned, bound, calculus))
            .then_some(())
    };
    let mut rest = input;
    while !rest.is_empty() {
        if check(&mut rest).is_none() {
            return false;
        }
    }
    true
}

fn operand_length(text: &str) -> Result<usize, MathErr> {
    let c = text.chars().next().ok_or(MathErr::Syntax)?;
    Ok(match c {
        '0'..='9' | '.' => {
            let digits = text
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(text.len());
            digits + exponent(&text[digits..]).map_or(0, |(_, length)| length)
        }
        '√' => c.len_utf8() + operand_length(&text[c.len_utf8()..])?,
        '(' => text.len() - split_call(text)?.1.len(),
        'π' => c.len_utf8(),
        _ if c.is_ascii_alphabetic() => match first_name(text) {
            (name, true) => text.len() - split_call(&text[name.len()..])?.1.len(),
            (name, false) => name.len(),
        },
        _ => return Err(MathErr::Syntax),
    })
}

fn variable_index(name: &str, count: usize) -> Option<usize> {
    Some(match (name, count) {
        (
            "deriv" | "diff" | "derivn" | "tangent" | "tangente" | "int" | "integral" | "nroots",
            _,
        )
        | ("subst" | "substitute" | "taylor" | "sum" | "prod" | "product" | "d" | "defint", _) => 1,
        _ => return None,
    })
}

impl<'a> Translator<'a> {
    fn new(angle: AngleMode) -> Self {
        Translator {
            angle,
            unknowns: Vec::new(),
            list: false,
            base_10: false,
            converted: false,
            brackets: Vec::new(),
            bound: Vec::new(),
            depth: 0,
        }
    }

    fn expression(&mut self, source: &'a str) -> Result<String, MathErr> {
        if self.depth >= MAX_DEPTH {
            return Err(MathErr::OutOfMemory);
        }
        self.depth += 1;
        let result = self.translate(source);
        self.depth -= 1;
        result
    }

    fn with_bound(&mut self, variable: &'a str, source: &'a str) -> Result<String, MathErr> {
        self.bound.push(variable);
        let result = self.expression(source);
        self.bound.pop();
        result
    }

    fn translate(&mut self, source: &'a str) -> Result<String, MathErr> {
        let mut out = String::new();
        let mut rest = source;
        let mut indexable = false;
        while let Some(c) = rest.chars().next() {
            if c.is_ascii_alphabetic() {
                let (name, called) = first_name(rest);
                rest = &rest[name.len()..];
                if called {
                    let (args, after) = split_call(rest)?;
                    rest = after;
                    out.push_str(&self.call(name, &args)?);
                } else {
                    out.push_str(&format!(" {} ", self.name(name)));
                }
                indexable = called || !matches!(name, "e" | "i" | "pi" | "PI");
                continue;
            }
            rest = &rest[c.len_utf8()..];
            if c == ' ' {
                out.push(c);
                continue;
            }
            let after_operand = core::mem::take(&mut indexable);
            match c {
                '0'..='9' | '.' => {
                    let start = source.len() - rest.len() - 1;
                    let length = rest
                        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                        .unwrap_or(rest.len());
                    rest = &rest[length..];
                    let mantissa = &source[start..source.len() - rest.len()];
                    if mantissa == "." || mantissa.matches('.').count() > 1 {
                        return Err(MathErr::Syntax);
                    }
                    match exponent(rest) {
                        Some((exponent, length)) => {
                            out.push_str(&format!("({mantissa}*10^({exponent}))"));
                            rest = &rest[length..];
                        }
                        None => out.push_str(mantissa),
                    }
                }
                '√' => {
                    let (operand, after) = rest.split_at(operand_length(rest)?);
                    rest = after;
                    out.push_str(&format!(" sqrt({})", self.expression(operand)?));
                    indexable = true;
                }
                'π' => out.push_str(" pi "),
                '×' | '·' => out.push('*'),
                '÷' => out.push('/'),
                '-' | '−' | '+' => sign(&mut out, c != '+'),
                '²' => out.push_str("^2"),
                '(' if rest.trim_start().starts_with(')') => return Err(MathErr::Syntax),
                '[' => {
                    self.brackets.push(after_operand);
                    out.push(if after_operand { '[' } else { '(' });
                }
                ']' => {
                    out.push(match self.brackets.pop() {
                        Some(true) => ']',
                        Some(false) => ')',
                        None => return Err(MathErr::Syntax),
                    });
                    indexable = true;
                }
                // Eigenmath assigns with `=`: only solve() may contain one.
                '=' | '>' | '<' | '"' | ';' | '#' | '_' => return Err(MathErr::Syntax),
                c if c.is_ascii() => out.push(c),
                _ => return Err(MathErr::Syntax),
            }
        }
        Ok(out)
    }

    fn name(&self, name: &str) -> String {
        match name {
            "e" => "exp(1)".into(),
            "pi" | "PI" => "pi".into(),
            "ans" | "Ans" => "Ans".into(),
            _ if self.bound.contains(&name) => bound(name),
            // Names without a value stay symbols: Eigenmath returns them unevaluated.
            _ => name.into(),
        }
    }

    fn call(&mut self, name: &str, raw: &[&'a str]) -> Result<String, MathErr> {
        if let ("solve" | "roots", 4..) = (name, raw.len()) {
            return self.system(raw);
        }
        if let Some((equation, unknown)) = self.equation_of(name, raw)? {
            let roots = crate::solve::roots(&equation, &unknown)?;
            return Ok(format!("({})", roots.join(",")));
        }
        self.list |= name == "nroots";
        let variable = variable_index(name, raw.len())
            .and_then(|index| raw.get(index))
            .map(|variable| variable.trim())
            .filter(|variable| is_variable(variable));
        let args = raw
            .iter()
            .enumerate()
            .map(|(index, arg)| match variable {
                Some(variable) if index <= 1 => self.with_bound(variable, arg),
                _ => self.expression(arg),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let a = |index: usize| args[index].as_str();
        let per_turn = match self.angle {
            AngleMode::Rad => None,
            AngleMode::Deg => Some(180),
            AngleMode::Grad => Some(200),
        };
        if per_turn.is_some() {
            self.converted |= matches!(
                name,
                "asin" | "acos" | "atan" | "arcsin" | "arccos" | "arctan" | "arg"
            );
        }
        let whole = |index: usize| -> Option<i64> { run(a(index)).ok()?.parse().ok() };
        let inverse = |function: &str| match per_turn {
            None => format!("{function}({})", a(0)),
            Some(k) => format!("({function}({}) {k} / pi)", a(0)),
        };
        Ok(match (name, args.len()) {
            ("sin" | "cos" | "tan", 1) => match per_turn {
                None => format!("{name}({})", a(0)),
                Some(k) => format!("{name}(({}) pi / {k})", a(0)),
            },
            ("asin" | "arcsin", 1) => inverse("arcsin"),
            ("acos" | "arccos", 1) => inverse("arccos"),
            ("atan" | "arctan", 1) => inverse("arctan"),
            ("arg", 1) => inverse("arg"),
            ("asinh" | "arcsinh", 1) => format!("arcsinh({})", a(0)),
            ("acosh" | "arccosh", 1) => format!("arccosh({})", a(0)),
            ("atanh" | "arctanh", 1) => format!("arctanh({})", a(0)),
            ("ln", 1) => format!("log({})", a(0)),
            ("log" | "log10", 1) => {
                self.base_10 = true;
                format!("(log({}) / log(10))", a(0))
            }
            ("log", 2) => format!("(log({}) / log({}))", a(0), a(1)),
            ("logb", 2) => format!("(log({}) / log({}))", a(1), a(0)),
            ("root", 2) => format!("(({})^(1 / ({})))", a(1), a(0)),
            ("subst" | "substitute", 3) => format!("eval({},{},{})", a(0), a(1), a(2)),
            ("ceil", 1) => format!("ceiling({})", a(0)),
            ("re" | "Re", 1) => format!("real({})", a(0)),
            ("im" | "Im", 1) => format!("imag({})", a(0)),
            ("sign", 1) => format!("sgn({})", a(0)),
            ("comb" | "binomial" | "nCr" | "perm" | "nPr", 2) if matches!((whole(0), whole(1)), (Some(n), Some(k)) if n >= 0 && !(0..=n).contains(&k)) => {
                "0".into()
            }
            ("comb" | "nCr", 2) => format!("binomial({},{})", a(0), a(1)),
            ("perm" | "nPr", 2) => format!("(({0})! / (({0}) - ({1}))!)", a(0), a(1)),
            // Eigenmath's own mod() takes the sign of the dividend.
            ("mod", 2) => format!("(({0}) - ({1}) floor(({0}) / ({1})))", a(0), a(1)),
            ("round", 1) => format!("floor({} + 1/2)", a(0)),
            ("frac", 1) => format!("(({0}) - floor({0}))", a(0)),
            ("min", 2) => format!("test(({0}) < ({1}),{0},{1})", a(0), a(1)),
            ("max", 2) => format!("test(({0}) > ({1}),{0},{1})", a(0), a(1)),
            ("gcd" | "lcm", 1..) => {
                let (first, others) = args.split_first().unwrap();
                others
                    .iter()
                    .fold(format!("{name}({first},{first})"), |all, arg| {
                        format!("{name}({all},{arg})")
                    })
            }
            ("deriv" | "diff", 2) => format!("d({},{})", a(0), a(1)),
            ("deriv" | "diff", 3) => format!("eval(d({0},{1}),{1},{2})", a(0), a(1), a(2)),
            ("derivn", 3) => format!("d({},{},{})", a(0), a(1), a(2)),
            // The tangent line at x = a: f(a) + f'(a) (x - a).
            ("tangent" | "tangente", 3) => format!(
                "(eval({0},{1},{2}) + eval(d({0},{1}),{1},{2}) ({1} - ({2})))",
                a(0),
                a(1),
                a(2)
            ),
            ("trace", 1) => format!("contract({})", a(0)),
            ("int" | "integral", 2) => format!("integral({},{})", a(0), a(1)),
            ("int" | "integral", 4) => format!("defint({},{},{},{})", a(0), a(1), a(2), a(3)),
            ("sum", 4) => format!("sum({},{},{},{})", a(1), a(2), a(3), a(0)),
            ("prod" | "product", 4) => format!("product({},{},{},{})", a(1), a(2), a(3), a(0)),
            // Eigenmath expands products and powers by itself.
            ("expand", 1) => format!("({})", a(0)),
            (
                "sinh" | "cosh" | "tanh" | "exp" | "sqrt" | "abs" | "conj" | "floor" | "simplify"
                | "rationalize" | "float" | "det" | "inv" | "transpose" | "numerator"
                | "denominator" | "erf" | "erfc" | "tgamma" | "lgamma" | "polar" | "rect" | "mag"
                | "real" | "imag" | "sgn" | "ceiling" | "binomial" | "adj" | "unit",
                1,
            )
            | ("binomial" | "cross" | "zero", 2)
            | ("minor", 3)
            | ("dim", 1..=2)
            | ("dot" | "hadamard", 2..)
            | ("d" | "integral" | "nroots", 1..=2)
            | ("taylor", 3..=4)
            | ("defint", 4..) => format!("{name}({})", args.join(",")),
            ("lim" | "factor", _) => return Err(MathErr::UndefinedSymbol),
            _ => return Err(MathErr::InvalidArgCount),
        })
    }

    /// For solve(a = b, x), roots(p, x) or eigenval(m): what is 0 at a solution, and the unknown.
    fn equation_of(
        &mut self,
        name: &str,
        raw: &[&'a str],
    ) -> Result<Option<(String, String)>, MathErr> {
        let (equation, unknown) = match (name, raw) {
            ("eigenval" | "eigenvals", [matrix]) => {
                let m = self.expression(matrix)?;
                let polynomial = format!("det(({m}) - lceig unit(dim({m})))");
                return Ok(Some((polynomial, "lceig".into())));
            }
            ("solve" | "roots", [equation]) => (*equation, "x"),
            ("solve" | "roots", [equation, unknown]) => (*equation, unknown.trim()),
            ("solve" | "roots" | "eigenval" | "eigenvals", _) => {
                return Err(MathErr::InvalidArgCount);
            }
            _ => return Ok(None),
        };
        if !is_variable(unknown) {
            return Err(MathErr::Syntax);
        }
        self.bound.push(unknown);
        let equation = self.equation(equation);
        self.bound.pop();
        Ok(Some((equation?, bound(unknown))))
    }

    fn equation_call(&mut self, input: &'a str) -> Result<Option<(String, String)>, MathErr> {
        let input = input.trim();
        if !input.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return Ok(None);
        }
        let (name, true) = first_name(input) else {
            return Ok(None);
        };
        let (args, rest) = split_call(&input[name.len()..])?;
        if !rest.trim().is_empty() || args.len() >= 4 {
            return Ok(None);
        }
        let equation = self.equation_of(name, &args)?;
        self.list |= equation.is_some();
        Ok(equation)
    }

    /// `a = b` as `(a) - (b)`, which is 0 at a solution.
    fn equation(&mut self, equation: &'a str) -> Result<String, MathErr> {
        Ok(match equation.split_once('=') {
            Some((left, right)) => {
                format!(
                    "({}) - ({})",
                    self.expression(left)?,
                    self.expression(right)?
                )
            }
            None => self.expression(equation)?,
        })
    }

    /// solve(eq1, ..., eqn, x1, ..., xn): a system of n linear equations, solved exactly with
    /// the inverse of its matrix. Gives nothing when an equation isn't linear, and fails with
    /// "divide by zero" when the system has no single solution.
    fn system(&mut self, raw: &[&'a str]) -> Result<String, MathErr> {
        if !raw.len().is_multiple_of(2) {
            return Err(MathErr::InvalidArgCount);
        }
        let (equations, unknowns) = raw.split_at(raw.len() / 2);
        let unknowns: Vec<&str> = unknowns.iter().map(|x| x.trim()).collect();
        if !unknowns.iter().all(|x| is_variable(x)) {
            return Err(MathErr::Syntax);
        }
        let outer = self.bound.len();
        self.bound.extend(&unknowns);
        let equations = equations
            .iter()
            .map(|equation| self.equation(equation))
            .collect::<Result<Vec<_>, _>>();
        self.bound.truncate(outer);
        let equations = equations?;
        self.unknowns = unknowns.iter().map(|x| x.to_string()).collect();
        let unknowns: Vec<String> = unknowns.iter().map(|x| bound(x)).collect();
        let p = equations.join(",");
        let x = unknowns.join(",");
        let at_zero: String = unknowns.iter().map(|x| format!(",{x},0")).collect();
        Ok(format!(
            "lcsystemp = ({p})\n\
             lcsystema = d(lcsystemp,({x}))\n\
             test(d(lcsystema,({x})) == 0, dot(inv(lcsystema), -eval(lcsystemp{at_zero})), nil)"
        ))
    }
}

fn is_variable(name: &str) -> bool {
    matches!(name.as_bytes(), [letter] if letter.is_ascii_alphabetic())
}

const BOUND: &str = "bound";

/// What a variable that belongs to a call is named in Eigenmath: only capitals can be stored.
pub fn bound(name: &str) -> String {
    if name.starts_with(|c: char| c.is_ascii_uppercase()) {
        format!("{BOUND}{name}")
    } else {
        name.into()
    }
}

/// Writes a sign. Eigenmath takes one after an operator for an error, and `--` for a comment.
fn sign(out: &mut String, negative: bool) {
    let sign = if negative { '-' } else { '+' };
    let before = out.trim_end().chars().next_back();
    match before {
        Some('*' | '/') if negative => {
            let operator = if before == Some('*') { "*" } else { "/" };
            out.push_str("(-1)");
            out.push_str(operator);
        }
        Some('*' | '/') => {}
        Some(previous @ ('+' | '-')) => {
            out.truncate(out.trim_end().len() - 1);
            out.push(if (previous == '-') != negative {
                '-'
            } else {
                '+'
            });
        }
        _ => out.push(sign),
    }
}

/// A list of values, which solve() gives: `(-1,1)` stays as it is.
pub fn from_eigenmath_list(text: &str) -> String {
    match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) if matching_close(text) == Some(text.len() - 1) => {
            let values: Vec<String> = split_top_level(inner)
                .iter()
                .map(|v| from_eigenmath(v))
                .collect();
            format!("({})", values.join(","))
        }
        _ => from_eigenmath(text),
    }
}

/// `(a,b)`, the result of solve() for a system, as `x = a, y = b`.
pub fn from_eigenmath_system(text: &str, unknowns: &[String]) -> Result<String, MathErr> {
    let inner = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .ok_or(MathErr::DomainError)?;
    let values = split_top_level(inner);
    if values.len() != unknowns.len() {
        return Err(MathErr::DomainError);
    }
    let pairs: Vec<String> = unknowns
        .iter()
        .zip(values)
        .map(|(x, value)| format!("{x} = {}", from_eigenmath(value)))
        .collect();
    Ok(pairs.join(", "))
}

/// Splits `a,(b,c),d` at its top-level commas.
pub fn split_top_level(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (index, c) in text.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Eigenmath writes vectors and matrices `(1,2)`: the parentheses that hold several values and
/// don't follow a function name.
fn groups(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c != '(' {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let Some(close) = matching_close(rest) else {
            out.push_str(rest);
            break;
        };
        let parts: Vec<String> = split_top_level(&rest[1..close])
            .iter()
            .map(|p| groups(p))
            .collect();
        let function = out.ends_with(is_name);
        rest = &rest[close + 1..];
        if parts.len() > 1 && !function {
            out.push_str(&format!("[{}]", parts.join(",")));
        } else {
            out.push_str(&format!("({})", parts.join(",")));
        }
    }
    out
}

/// Turns Eigenmath's output into Calcul's notation: `2 3^(1/2)` becomes `2√3`, `pi` `π`,
/// `((1,2),(3,4))` `[[1,2],[3,4]]`...
pub fn from_eigenmath(text: &str) -> String {
    let text = roots_to_radicals(&log_10(&groups(text).replace("exp(1)", "e")));
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if is_name_start(c) {
            let length = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let name = match rest[..length].strip_suffix(UNIT) {
                Some(trig @ ("sin" | "cos" | "tan" | "arcsin" | "arccos" | "arctan")) => trig,
                _ => &rest[..length],
            };
            out.push_str(match name {
                "pi" => "π",
                "log" => "ln",
                "arcsin" => "asin",
                "arccos" => "acos",
                "arctan" => "atan",
                "arcsinh" => "asinh",
                "arccosh" => "acosh",
                "arctanh" => "atanh",
                "real" => "Re",
                "imag" => "Im",
                "sgn" => "sign",
                "ceiling" => "ceil",
                "integral" => "int",
                "derivative" => "deriv",
                "d" if rest[length..].starts_with('(') => "deriv",
                name => name.strip_prefix(BOUND).unwrap_or(name),
            });
            rest = &rest[length..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c != ' ' {
            out.push(c);
            continue;
        }
        // Eigenmath writes products as `a b`, and spaces around + - / =.
        let before = out.chars().last().unwrap_or(' ');
        let after = rest.chars().next().unwrap_or(' ');
        if "+-/=,([ ".contains(before) || "+-/=,)] ".contains(after) {
            out.push(' ');
        } else if is_coefficient(&out) && (after.is_alphabetic() || after == '√' || after == '(')
        {
            // 2x, 2√3, 2π, 2(x + 1)
        } else {
            out.push('·');
        }
    }
    out
}

fn log_10(text: &str) -> String {
    const SUM: &str = "log(2) + log(5)";
    let mut out = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(SUM) {
        let (before, after) = (&rest[..index], &rest[index + SUM.len()..]);
        out.push_str(before);
        rest = after;
        let starts = out.is_empty() || out.ends_with(['(', '[', ',']) || out.ends_with(" + ");
        let ends = after.is_empty()
            || after.starts_with([')', ']', ','])
            || after.starts_with(" + ")
            || after.starts_with(" - ");
        if !starts || !ends {
            out.push_str(SUM);
            continue;
        }
        let call = out
            .strip_suffix('(')
            .map(|before| before.ends_with(is_name));
        if after.starts_with(')') && call == Some(false) {
            out.pop();
            rest = &after[1..];
        }
        out.push_str("log(10)");
    }
    out.push_str(rest);
    out
}

pub fn arctan_of_quotient(text: &str, eval: &dyn Fn(&str) -> Result<String, MathErr>) -> String {
    const ARCTAN: &str = "arctan(";
    let mut out = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(ARCTAN) {
        let call = index + ARCTAN.len() - 1;
        out.push_str(&rest[..index]);
        let Ok((args, after)) = split_call(&rest[call..]) else {
            break;
        };
        let args: Vec<String> = args
            .iter()
            .map(|arg| arctan_of_quotient(arg, eval))
            .collect();
        rest = after;
        let [y, x] = args.as_slice() else {
            out.push_str(&format!("arctan({})", args.join(",")));
            continue;
        };
        let negative = |value: &str| {
            !has_variables(value)
                && eval(&format!("float({value})")).is_ok_and(|value| value.starts_with('-'))
        };
        let quotient = match x.trim() {
            "1" => y.clone(),
            _ => eval(&format!("({y})/({x})")).unwrap_or_else(|_| format!("({y})/({x})")),
        };
        out.push_str(&match (negative(x), negative(y)) {
            (false, _) => format!("arctan({quotient})"),
            (true, false) => format!("(arctan({quotient}) + pi)"),
            (true, true) => format!("(arctan({quotient}) - pi)"),
        });
    }
    out.push_str(rest);
    match out.strip_prefix('(') {
        Some(inner)
            if matching_close(&out) == Some(out.len() - 1)
                && split_top_level(&inner[..inner.len() - 1]).len() == 1 =>
        {
            inner[..inner.len() - 1].into()
        }
        _ => out,
    }
}

/// Marks the trigonometric functions of `in_angle_unit`, which Eigenmath doesn't know.
const UNIT: &str = "unit";

/// Rewrites the trigonometric functions of `text` (Eigenmath's notation, in radians) for angles
/// in degrees or grads, `per_turn` to a half turn, as functions Eigenmath keeps as they are:
/// once evaluated, `sin(1/18 pi)` is `sinunit(10)`. None when there are none.
pub fn in_angle_unit(text: &str, per_turn: u32) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let mut found = false;
    while let Some(c) = rest.chars().next() {
        if is_name_start(c) {
            let length = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let name = &rest[..length];
            rest = &rest[length..];
            let inverse = match name {
                "sin" | "cos" | "tan" => false,
                "arcsin" | "arccos" | "arctan" => true,
                _ => {
                    out.push_str(name);
                    continue;
                }
            };
            let (args, after) = split_call(rest).ok()?;
            let [arg] = args[..] else {
                return None;
            };
            let arg = in_angle_unit(arg, per_turn).unwrap_or_else(|| arg.into());
            rest = after;
            found = true;
            out.push_str(&if inverse {
                format!("({name}{UNIT}({arg}) pi / {per_turn})")
            } else {
                format!("{name}{UNIT}(({arg}) {per_turn} / pi)")
            });
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    found.then_some(out)
}

pub fn undefined(text: &str) -> bool {
    text.contains("log(0)")
        || text.contains("nan")
        || text.split("(-").skip(1).any(|rest| {
            rest.trim_start_matches(|c: char| c.is_ascii_digit())
                .starts_with(")!")
        })
}

pub fn has_decimal(text: &str) -> bool {
    text.contains('.')
}

pub fn mentions(text: &str, name: &str) -> bool {
    text.split(|c| !is_name(c)).any(|word| word == name)
}

/// True if `result` (Calcul's notation) still has free variables, like `2x + 1`: it has no
/// decimal value then.
pub fn has_variables(result: &str) -> bool {
    let mut rest = result;
    while let Some(c) = rest.chars().next() {
        if is_name_start(c) {
            let length = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let name = &rest[..length];
            rest = &rest[length..];
            if !rest.starts_with('(') && name != "e" && name != "i" {
                return true;
            }
            continue;
        }
        rest = &rest[c.len_utf8()..];
    }
    false
}

/// True if `text` ends with a number that starts a term, like the 2 of `x + 2`: not the 2 of
/// `1/2` (`1/2·i`, not `1/2i`), `√2` or `x^2`.
fn is_coefficient(text: &str) -> bool {
    let before = text.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    before.len() < text.len() && (before.is_empty() || before.ends_with([' ', '(', '[', ',', '-']))
}

/// Rewrites `base^(1/2)` as `√base`.
fn roots_to_radicals(text: &str) -> String {
    const HALF: &str = "^(1/2)";
    let mut out = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(HALF) {
        out.push_str(&rest[..index]);
        rest = &rest[index + HALF.len()..];
        let base = out.split_off(base_start(&out));
        out.push('√');
        let simple = base.chars().all(|c| is_name(c) || c == '.');
        if simple || (base.starts_with('(') && matching_close(&base) == Some(base.len() - 1)) {
            out.push_str(&base);
        } else {
            out.push_str(&format!("({base})"));
        }
    }
    out.push_str(rest);
    out
}

/// Where the operand that ends `text` starts: a number, a name, `(...)` or `name(...)`.
fn base_start(text: &str) -> usize {
    let mut start = text.len();
    if text.ends_with(')') {
        let mut depth = 0;
        for (index, c) in text.char_indices().rev() {
            match c {
                ')' => depth += 1,
                '(' => {
                    depth -= 1;
                    if depth == 0 {
                        start = index;
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    text[..start]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_name(c) || c == '.')
        .last()
        .map_or(start, |(index, _)| index)
}

fn matching_close(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (index, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

pub enum Point {
    Finite { eigenmath: String },
    Infinity { negative: bool },
}

pub struct Limit {
    pub function: String,
    pub base_10: bool,
    pub calcul: String,   // f as typed, for the numeric engine
    pub variable: String, // the same
    pub point: Point,
}

pub fn limit_call(input: &str, angle: AngleMode) -> Result<Option<Limit>, MathErr> {
    let Some(call) = input.trim().strip_prefix("lim") else {
        return Ok(None);
    };
    if !call.starts_with('(') {
        return Ok(None);
    }
    let (args, rest) = split_call(call)?;
    if !rest.trim().is_empty() {
        return Ok(None);
    }
    let [function, variable, point] = args.as_slice() else {
        return Err(MathErr::InvalidArgCount);
    };
    let variable = variable.trim();
    if !is_variable(variable) {
        return Err(MathErr::Syntax);
    }
    let point = point.trim();
    let (negative, magnitude) = match point.strip_prefix(['-', '−']) {
        Some(rest) => (true, rest.trim()),
        None => (false, point.strip_prefix('+').unwrap_or(point).trim()),
    };
    let point = if ["inf", "infinity", "oo", "∞"].contains(&magnitude) {
        Point::Infinity { negative }
    } else {
        Point::Finite {
            eigenmath: to_eigenmath(point, angle)?.expression,
        }
    };
    let function = function.trim();
    let mut translator = Translator::new(angle);
    let expression = translator.with_bound(variable, function)?;
    if !translator.brackets.is_empty() {
        return Err(MathErr::Syntax);
    }
    Ok(Some(Limit {
        function: expression,
        base_10: translator.base_10,
        calcul: function.to_string(),
        variable: variable.to_string(),
        point,
    }))
}

/// factor(p) or factor(p, x), at the top level, for a polynomial: `p` in Eigenmath's syntax,
/// and `x`. None for anything else, factor(n) for an integer too.
pub fn factor_call(input: &str, angle: AngleMode) -> Result<Option<(String, String)>, MathErr> {
    let input = input.trim();
    let Some(call) = input.strip_prefix("factor") else {
        return Ok(None);
    };
    if !call.starts_with('(') {
        return Ok(None);
    }
    let (args, rest) = split_call(call)?;
    if !rest.trim().is_empty() {
        return Ok(None); // factor(...) + 1: not handled
    }
    let x = match args.as_slice() {
        [_] => "x",
        [_, x] => x.trim(),
        _ => return Err(MathErr::InvalidArgCount),
    };
    if !is_variable(x) {
        return Err(MathErr::Syntax);
    }
    let polynomial = Translator::new(angle).with_bound(x, args[0])?;
    Ok(Some((polynomial, bound(x))))
}

/// factor(n) for an integer n below 10^12, which this Eigenmath version can't do: `2^3·3^2·5`.
pub fn factor_integer(input: &str) -> Option<String> {
    let argument = input
        .trim()
        .strip_prefix("factor(")?
        .strip_suffix(')')?
        .trim();
    if argument.is_empty() || !argument.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut n: u64 = argument.parse().ok()?;
    if n >= 1_000_000_000_000 {
        return None; // trial division would take too long
    }
    if n < 2 {
        return Some(n.to_string());
    }
    let mut out = String::new();
    let mut push = |prime: u64, power: u32| {
        if !out.is_empty() {
            out.push('·');
        }
        out.push_str(&prime.to_string());
        if power > 1 {
            out.push_str(&format!("^{power}"));
        }
    };
    let mut prime = 2;
    while prime * prime <= n {
        let mut power = 0;
        while n.is_multiple_of(prime) {
            n /= prime;
            power += 1;
        }
        if power > 0 {
            push(prime, power);
        }
        prime += if prime == 2 { 1 } else { 2 };
    }
    if n > 1 {
        push(n, 1);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_eigenmath_uses_calcul_notation() {
        assert_eq!(from_eigenmath("2 3^(1/2)"), "2√3");
        assert_eq!(from_eigenmath("pi"), "π");
        assert_eq!(from_eigenmath("((1,2),(3,4))"), "[[1,2],[3,4]]");
        assert_eq!(from_eigenmath("exp(1)"), "e");
        assert_eq!(from_eigenmath("log(x)"), "ln(x)");
        assert_eq!(from_eigenmath("arctan(x)"), "atan(x)");
    }

    #[test]
    fn exponents_are_powers_of_ten() {
        let translate = |input| to_eigenmath(input, AngleMode::Rad).unwrap().expression;
        assert_eq!(translate("2E3"), "(2*10^(3))");
        assert_eq!(translate("1.5E-3"), "(1.5*10^(-3))");
        assert_eq!(translate("2E−3+1"), "(2*10^(-3))+1");
        assert_eq!(translate("2E"), "2 E ");
        assert_eq!(translate("x2E3"), " x (2*10^(3))");
    }

    #[test]
    fn trigonometry_is_rewritten_in_the_angle_unit() {
        assert_eq!(
            in_angle_unit("sin(1/18 pi)", 180).as_deref(),
            Some("sinunit((1/18 pi) 180 / pi)")
        );
        assert_eq!(
            in_angle_unit("180 arcsin(1/3) / pi", 180).as_deref(),
            Some("180 (arcsinunit(1/3) pi / 180) / pi")
        );
        assert_eq!(
            in_angle_unit("cos(sin(x))", 200).as_deref(),
            Some("cosunit((sinunit((x) 200 / pi)) 200 / pi)")
        );
        assert_eq!(in_angle_unit("sinh(x) + xsin", 180), None);
        assert_eq!(
            from_eigenmath("arcsinunit(1/3) + xunit"),
            "asin(1/3) + xunit"
        );
    }

    #[test]
    fn numeric_only_refuses_symbolic_algebra() {
        for input in [
            "2+3",
            "√(8)/3",
            "2E3+π",
            "sin(e)",
            "A^2+Ans",
            "sum(n^2,n,1,5)",
            "factor(60)",
            "[[1,2],[3,4]]",
            "3.5e",
            "5*sum(k*A,k,1,3)",
        ] {
            assert_eq!(
                numeric_only(input, &|name| name == "A"),
                Some(false),
                "{input}"
            );
        }
        for input in [
            "int(x^2,x,0,2)",
            "deriv(x^3,x,A)",
            "1+int(int(x*y,y,0,x),x,0,1)",
            "2*deriv(e^x,x,0)",
        ] {
            assert_eq!(
                numeric_only(input, &|name| name == "A"),
                Some(true),
                "{input}"
            );
        }
        for input in [
            "x",
            "x-x",
            "B",
            "2x",
            "sinx",
            "int(x^2,x)",
            "deriv(x^2,x)",
            "int(t^2,t,0,x)",
            "int(x^2,x,0,x)",
            "deriv(x^2,x,x)",
            "derivn(x^4,x,2)",
            "solve(x^2=2,x)",
            "simplify((x+1)^2)",
            "expand((x+1)^2)",
            "factor(x^2-1)",
            "taylor(sin(x),x,3)",
            "tangent(x^2,x,1)",
            "lim(sin(x)/x,x,0)",
            "subst(x^2,x,3)",
            "int(x*y,x,0,1)",
            "√x",
            "sum(x,n,1,5)",
            "sin(",
            "int(x,x,0,1)+x",
        ] {
            assert_eq!(numeric_only(input, &|name| name == "A"), None, "{input}");
        }
    }

    #[test]
    fn has_variables_ignores_constants_and_functions() {
        assert!(has_variables("2x + 1"));
        assert!(has_variables("y"));
        assert!(!has_variables("1/2"));
        assert!(!has_variables("e + i"));
        assert!(!has_variables("sin(1)"));
        assert!(!has_variables("2√3"));
    }

    #[test]
    fn factor_integer_gives_prime_powers() {
        assert_eq!(factor_integer("factor(360)").as_deref(), Some("2^3·3^2·5"));
        assert_eq!(factor_integer("factor(97)").as_deref(), Some("97"));
        assert_eq!(factor_integer("factor(1)").as_deref(), Some("1"));
        assert_eq!(factor_integer("factor(x)"), None);
        assert_eq!(factor_integer("factor(1000000000000)"), None);
        assert_eq!(factor_integer("2+2"), None);
    }
}
