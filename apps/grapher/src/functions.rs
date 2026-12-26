// SPDX-License-Identifier: GPL-3.0-only

use alloc::{string::String, vec::Vec};
use librecalc_numeric::{Angle, Error, Expr, Names, parse};

pub const NAMES: [&str; 6] = ["f", "g", "h", "p", "q", "r"];

/// Calls nested deeper than this give NaN. Cycles are refused when parsing; this only bounds
/// the work of long chains.
const DEPTH: u32 = 8;

pub enum Problem {
    Syntax,
    Unknown(String),
    TooComplex,
    Circular,
    Undefined(usize),
}

impl Problem {
    pub fn of(error: Error) -> Option<Self> {
        match error {
            Error::Empty => None,
            Error::Syntax => Some(Problem::Syntax),
            Error::Unknown(name) => Some(Problem::Unknown(name)),
            Error::TooComplex => Some(Problem::TooComplex),
        }
    }
}

#[derive(Default)]
pub struct Function {
    pub text: String,
    pub visible: bool,
    expr: Option<Expr>,
    pub problem: Option<Problem>,
}

pub struct Functions {
    pub items: [Function; 6],
    pub revision: u32,
    angle: Angle,
}

pub fn angle() -> Angle {
    Angle::from_setting(librecalc_abi::setting(librecalc_abi::setting::ANGLE_UNIT).unwrap_or(0))
}

pub fn shared(name: &str) -> Option<f64> {
    graphite_ui::shared::variable(name).and_then(|text| librecalc_numeric::value_of(&text, angle()))
}

pub fn number(text: &str) -> Option<f64> {
    let names = Names {
        constant: Some(&shared),
        ..Names::default()
    };
    let value = parse(text, &names, angle()).ok()?.eval(&[]);
    value.is_finite().then_some(value)
}

impl Functions {
    pub fn new(saved: Vec<(String, bool)>, angle: Angle) -> Self {
        let mut functions = Functions {
            items: Default::default(),
            revision: 0,
            angle,
        };
        for (item, (text, visible)) in functions.items.iter_mut().zip(saved) {
            (item.text, item.visible) = (text, visible);
        }
        functions.compile();
        functions
    }

    pub fn set_text(&mut self, index: usize, text: String) {
        let item = &mut self.items[index];
        item.visible |= item.text.is_empty();
        item.text = text;
        self.compile();
    }

    pub fn toggle(&mut self, index: usize) {
        self.items[index].visible ^= true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn plotted(&self, index: usize) -> bool {
        self.items[index].visible && self.items[index].expr.is_some()
    }

    pub fn plotted_list(&self) -> Vec<usize> {
        (0..NAMES.len())
            .filter(|&index| self.plotted(index))
            .collect()
    }

    pub fn eval(&self, index: usize, x: f64) -> f64 {
        self.eval_at(index, x, 0)
    }

    fn eval_at(&self, index: usize, x: f64, depth: u32) -> f64 {
        match &self.items[index].expr {
            Some(expr) if depth <= DEPTH => {
                expr.eval_with(&[x], &mut |called, arguments| match arguments {
                    [argument] => self.eval_at(called, *argument, depth + 1),
                    _ => f64::NAN,
                })
            }
            _ => f64::NAN,
        }
    }

    fn compile(&mut self) {
        let names = Names {
            variables: &["x"],
            functions: &NAMES,
            constant: Some(&shared),
        };
        for item in &mut self.items {
            (item.expr, item.problem) = match parse(&item.text, &names, self.angle) {
                Ok(expr) => (Some(expr), None),
                Err(error) => (None, Problem::of(error)),
            };
        }
        let circular: Vec<usize> = (0..NAMES.len())
            .filter(|&index| self.reaches(index, index))
            .collect();
        for index in circular {
            self.items[index].expr = None;
            self.items[index].problem = Some(Problem::Circular);
        }
        while let Some((index, missing)) = (0..NAMES.len()).find_map(|index| {
            let expr = self.items[index].expr.as_ref()?;
            let missing =
                (0..NAMES.len()).find(|&at| expr.calls(at) && self.items[at].expr.is_none())?;
            Some((index, missing))
        }) {
            self.items[index].expr = None;
            self.items[index].problem = Some(Problem::Undefined(missing));
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn reaches(&self, from: usize, to: usize) -> bool {
        let mut seen = [false; NAMES.len()];
        let mut stack = alloc::vec![from];
        while let Some(at) = stack.pop() {
            let Some(expr) = &self.items[at].expr else {
                continue;
            };
            for next in 0..NAMES.len() {
                if expr.calls(next) {
                    if next == to {
                        return true;
                    }
                    if !seen[next] {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
        }
        false
    }
}
