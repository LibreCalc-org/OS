// SPDX-License-Identifier: GPL-3.0-only
//! The sequences u, v, w: what the user typed, compiled, and their terms.
//!
//! Recursive terms are kept in a cache per sequence and computed in increasing n, so `u(n)` in a
//! definition is a lookup. A term that is asked for while its own sequence is being extended
//! (a cycle, or a reference ahead such as `u(n+2)` in `u(n+1)=`) is NaN, as is an explicit term
//! that needs itself, and anything nested deeper than `MAX_DEPTH`.

use alloc::{rc::Rc, string::String, vec::Vec};
use graphite_ui::shared::expand;
use librecalc_numeric::{Angle, Error, Expr, Names, parse, value_of};

pub const NAMES: [&str; 3] = ["u", "v", "w"];
pub const MAX_TERMS: i64 = 2000;
const MAX_DEPTH: u8 = 8;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// u(n) = f(n)
    Explicit,
    /// u(n+1) = f(u(n), n)
    First,
    /// u(n+2) = f(u(n+1), u(n), n)
    Second,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Explicit, Kind::First, Kind::Second];

    pub fn order(self) -> usize {
        self as usize
    }
}

#[derive(Clone)]
pub struct Definition {
    pub kind: Kind,
    pub expr: String,
    pub initial: [String; 2],
    pub start: i64,
}

impl Default for Definition {
    fn default() -> Self {
        Definition {
            kind: Kind::Explicit,
            expr: String::new(),
            initial: [String::new(), String::new()],
            start: 0,
        }
    }
}

pub struct Sequences {
    pub definitions: [Definition; 3],
    pub errors: [[Option<Error>; 3]; 3],
    compiled: [Option<Rc<Expr>>; 3],
    pub circular: [bool; 3],
    defined: [bool; 3],
    initial: [[f64; 2]; 3],
    cache: [Vec<f64>; 3],
    busy: [bool; 3],
    /// The explicit terms being evaluated, to tell a cycle from a call at another n.
    evaluating: Vec<(usize, i64)>,
    depth: u8,
}

pub fn angle() -> Angle {
    Angle::from_setting(librecalc_abi::setting(librecalc_abi::setting::ANGLE_UNIT).unwrap_or(0))
}

fn shared(name: &str) -> Option<f64> {
    graphite_ui::shared::variable(name).and_then(|text| value_of(&text, angle()))
}

impl Sequences {
    pub fn new(definitions: [Definition; 3]) -> Self {
        let mut sequences = Sequences {
            definitions,
            errors: Default::default(),
            compiled: Default::default(),
            circular: [false; 3],
            defined: [false; 3],
            initial: [[f64::NAN; 2]; 3],
            cache: Default::default(),
            busy: [false; 3],
            evaluating: Vec::new(),
            depth: 0,
        };
        sequences.compile();
        sequences
    }

    pub fn compile(&mut self) {
        let angle = angle();
        let constant = shared;
        let names = Names {
            variables: &["n"],
            functions: &NAMES,
            constant: Some(&constant),
        };
        let constants = Names {
            constant: Some(&constant),
            ..Names::default()
        };
        for (index, definition) in self.definitions.iter().enumerate() {
            let errors = &mut self.errors[index];
            *errors = Default::default();
            self.cache[index].clear();
            let expr = parse(&expand(&definition.expr), &names, angle);
            self.circular[index] = definition.kind == Kind::Explicit
                && expr.as_ref().is_ok_and(|expr| expr.calls(index));
            self.defined[index] = expr.is_ok() && !self.circular[index];
            self.compiled[index] = expr
                .map_err(|error| errors[0] = Some(error))
                .ok()
                .map(Rc::new);
            if definition.expr.is_empty() {
                errors[0] = None;
                continue;
            }
            for term in 0..definition.kind.order() {
                match parse(&expand(&definition.initial[term]), &constants, angle) {
                    Ok(expr) => self.initial[index][term] = expr.eval(&[]),
                    Err(error) => {
                        errors[1 + term] = Some(error);
                        self.defined[index] = false;
                    }
                }
            }
        }
    }

    pub fn defined(&self) -> impl Iterator<Item = usize> + Clone + '_ {
        (0..3).filter(|&sequence| self.defined[sequence])
    }

    pub fn start(&self, sequence: usize) -> i64 {
        self.definitions[sequence].start
    }

    pub fn term(&mut self, sequence: usize, n: i64) -> f64 {
        let start = self.start(sequence);
        if !self.defined[sequence] || n < start || n - start >= MAX_TERMS || self.depth >= MAX_DEPTH
        {
            return f64::NAN;
        }
        let kind = self.definitions[sequence].kind;
        if kind == Kind::Explicit {
            if self.evaluating.contains(&(sequence, n)) {
                return f64::NAN;
            }
            self.evaluating.push((sequence, n));
            let value = self.evaluate(sequence, n);
            self.evaluating.pop();
            return value;
        }
        let offset = (n - start) as usize;
        if let Some(&value) = self.cache[sequence].get(offset) {
            return value;
        }
        if self.busy[sequence] {
            return f64::NAN;
        }
        self.busy[sequence] = true;
        if self.cache[sequence].is_empty() {
            let initial = self.initial[sequence];
            self.cache[sequence].extend_from_slice(&initial[..kind.order()]);
        }
        while self.cache[sequence].len() <= offset {
            let n = start + self.cache[sequence].len() as i64 - kind.order() as i64;
            let value = self.evaluate(sequence, n);
            self.cache[sequence].push(value);
        }
        self.busy[sequence] = false;
        self.cache[sequence][offset]
    }

    fn evaluate(&mut self, sequence: usize, n: i64) -> f64 {
        let Some(expr) = self.compiled[sequence].clone() else {
            return f64::NAN;
        };
        self.depth += 1;
        let value = expr.eval_with(&[n as f64], &mut |called, arguments| match *arguments {
            [index] if libm::fabs(index - libm::round(index)) < 1e-9 && libm::fabs(index) < 1e9 => {
                self.term(called, libm::round(index) as i64)
            }
            _ => f64::NAN,
        });
        self.depth -= 1;
        value
    }

    pub fn sum(&mut self, sequence: usize, from: i64, to: i64) -> f64 {
        if to < from || to - from >= MAX_TERMS {
            return f64::NAN;
        }
        (from..=to).map(|n| self.term(sequence, n)).sum()
    }
}
