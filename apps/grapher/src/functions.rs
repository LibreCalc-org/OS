// SPDX-License-Identifier: GPL-3.0-only

use crate::implicit::Relation;
use alloc::{format, string::String, vec::Vec};
use graphite_ui::shared::explicit;
use librecalc_numeric::{Angle, Error, Expr, Names, parse};

pub const NAMES: [&str; 6] = graphite_ui::shared::FUNCTIONS;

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
    implicit: Option<(Expr, Option<Expr>, Relation)>,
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
    let text = graphite_ui::shared::expand(text);
    let value = parse(&text, &names, angle()).ok()?.eval(&[]);
    value.is_finite().then_some(value)
}

fn implicit(
    text: &str,
    read: &dyn Fn(&str) -> Result<Expr, Error>,
) -> Result<(Expr, Option<Expr>, Relation), Error> {
    let Some(at) = text.find(['=', '<', '>']) else {
        let expr = read(text)?;
        if expr.uses_variable(0) {
            return Ok((expr, None, Relation::Equal));
        }
        return Ok((read("x")?, Some(expr), Relation::Equal));
    };
    let relation = match &text[at..=at] {
        "<" => Relation::Below,
        ">" => Relation::Above,
        _ => Relation::Equal,
    };
    let side = |text| {
        read(text).map_err(|error| match error {
            Error::Empty => Error::Syntax,
            error => error,
        })
    };
    Ok((side(&text[..at])?, Some(side(&text[at + 1..])?), relation))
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

    pub fn curve(&self, index: usize) -> Option<Relation> {
        let item = &self.items[index];
        let curve = item.implicit.as_ref().filter(|_| item.visible);
        curve.map(|curve| curve.2)
    }

    pub fn at(&self, index: usize, x: f64, y: f64) -> f64 {
        let Some((left, right, _)) = &self.items[index].implicit else {
            return f64::NAN;
        };
        let value = |expr: &Expr| {
            expr.eval_with(&[x, y], &mut |called, arguments| match arguments {
                [argument] => self.eval_at(called, *argument, 1),
                _ => f64::NAN,
            })
        };
        value(left) - right.as_ref().map_or(0.0, value)
    }

    pub fn label(&self, index: usize) -> String {
        let item = &self.items[index];
        if item.text.contains(['=', '<', '>']) || item.problem.is_some() || item.text.is_empty() {
            return String::new();
        }
        match &item.implicit {
            Some((_, Some(_), _)) => "x=".into(),
            Some(_) => "0=".into(),
            None => format!("{}(x)=", NAMES[index]),
        }
    }

    pub fn title(&self, index: usize) -> String {
        let named = self.items[index].implicit.is_none();
        if named {
            format!("{}(x)", NAMES[index])
        } else {
            self.items[index].text.clone()
        }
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
            variables: &["x", "y"],
            functions: &NAMES,
            constant: Some(&shared),
        };
        for item in &mut self.items {
            (item.expr, item.implicit, item.problem) = (None, None, None);
            let read = |text: &str| parse(text, &names, self.angle);
            let result = if let Some(text) = explicit(&item.text) {
                read(text).map(|expr| item.expr = Some(expr))
            } else {
                implicit(&item.text, &read).map(|curve| item.implicit = Some(curve))
            };
            item.problem = result.err().and_then(Problem::of);
        }
        let circular: Vec<usize> = (0..NAMES.len())
            .filter(|&index| self.reaches(index, index))
            .collect();
        for index in circular {
            self.items[index].expr = None;
            self.items[index].problem = Some(Problem::Circular);
        }
        while let Some((index, missing)) = (0..NAMES.len()).find_map(|index| {
            let item = &self.items[index];
            let curve = item.implicit.as_ref();
            let sides = [
                item.expr.as_ref(),
                curve.map(|curve| &curve.0),
                curve.and_then(|curve| curve.1.as_ref()),
            ];
            let calls = |at: usize| sides.iter().flatten().any(|expr| expr.calls(at));
            let missing =
                (0..NAMES.len()).find(|&at| calls(at) && self.items[at].expr.is_none())?;
            Some((index, missing))
        }) {
            self.items[index].expr = None;
            self.items[index].implicit = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_form_is_understood() {
        let texts = ["2x+1", "y=x^2", "x^2+y^2=9", "x=3", "y^2", "y<f(x)"];
        let saved = texts.map(|text| (text.into(), true)).into();
        let functions = Functions::new(saved, Angle::Rad);
        assert_eq!(functions.plotted_list(), [0, 1]);
        assert_eq!(functions.eval(1, 3.0), 9.0);
        assert!(functions.curve(2) == Some(Relation::Equal));
        assert_eq!(functions.at(2, 3.0, 0.0), 0.0);
        assert_eq!(functions.at(3, 3.0, 7.0), 0.0);
        assert_eq!(functions.at(4, 4.0, 2.0), 0.0);
        assert!(functions.curve(5) == Some(Relation::Below));
        assert_eq!(functions.at(5, 1.0, 0.0), -3.0);
        let labels: Vec<String> = (0..6).map(|index| functions.label(index)).collect();
        assert_eq!(labels, ["f(x)=", "", "", "", "x=", ""]);
    }

    #[test]
    fn problems_are_reported() {
        let texts = ["2x+", "h(x)", "", "x=", "z=1", "x*y"];
        let saved = texts.map(|text| (text.into(), true)).into();
        let functions = Functions::new(saved, Angle::Rad);
        let problem = |index: usize| functions.items[index].problem.as_ref();
        assert!(matches!(problem(0), Some(Problem::Syntax)));
        assert!(matches!(problem(1), Some(Problem::Undefined(2))));
        assert!(problem(2).is_none() && functions.label(2).is_empty());
        assert!(matches!(problem(3), Some(Problem::Syntax)));
        assert!(matches!(problem(4), Some(Problem::Unknown(name)) if name == "z"));
        assert_eq!(functions.label(5), "0=");
    }
}
