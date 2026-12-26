// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod algebra;
mod exact;
mod saved;

use algebra::{Search, System, complex_text, exact_text};
use alloc::{format, string::String, vec::Vec};
use core::cell::RefCell;
use graphite_plot::{CURVES, Plot, Window};
use graphite_ui::{Align, Font, Icon, Ui, color::*, shared, text_size, wrap};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, Error, Expr, Names, Notation, format, parse, round_decimals};
use n0120_hardware::keyboard::Key;

librecalc_abi::app!(
    "apps.solver",
    main,
    graphite_ui::app_icon(Icon::Equal, ROSE_500)
);

const SHOWN: usize = 10;
const KEPT: usize = 15;
const LIMIT: usize = 100;
const MOST: usize = 6;
const PARAMETERS: [&str; 6] = ["t", "k", "s", "r", "p", "q"];
const TEMPLATES: [&[&str]; 6] = [
    &["x^2+x+1=0"],
    &["x^3+x^2+x+1=0"],
    &["x+y=0", "3x+y+2=0"],
    &["x+y+z=0", "x+2y+3z=2", "2x+y-z=1"],
    &["x^2+y^2=25", "x*y=12"],
    &["e^x=x+2"],
];
const GRAPH: (i16, i16) = (300, 90);

const EQUATIONS: &[u8] = b"solver/equations";
const EQUATION: &[u8] = b"solver/equation";

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Equations,
    Interval,
    Results,
}

struct Row {
    label: String,
    value: String,
    ans: Option<String>,
}

struct Equation {
    f: Expr,
    g: Option<Expr>,
}

impl Equation {
    fn eval(&self, at: &[f64]) -> f64 {
        self.f.eval(at) - self.g.as_ref().map_or(0.0, |g| g.eval(at))
    }
}

struct Graph {
    equation: Equation,
    window: Window,
    solutions: Vec<(f64, f64)>,
}

#[derive(Default)]
struct Outcome {
    rows: Vec<Row>,
    message: Option<String>,
    graph: Option<Graph>,
    searched: bool,
}

impl Outcome {
    fn message(text: String) -> Self {
        Outcome {
            message: Some(text),
            ..Outcome::default()
        }
    }
}

struct App {
    screen: Screen,
    equations: Vec<String>,
    x_min: String,
    x_max: String,
    changed: bool,
    templates: bool,
    outcome: Outcome,
    notice: Option<(&'static str, usize)>,
}

fn angle_setting() -> u32 {
    librecalc_abi::setting(librecalc_abi::setting::ANGLE_UNIT).unwrap_or(0)
}

fn angle() -> Angle {
    Angle::from_setting(angle_setting())
}

fn variable(name: &str) -> Option<f64> {
    shared::variable(name).and_then(|text| librecalc_numeric::value_of(&text, angle()))
}

fn number(text: &str, empty: f64) -> Option<f64> {
    if text.trim().is_empty() {
        return Some(empty);
    }
    let names = Names {
        constant: Some(&variable),
        ..Names::default()
    };
    let value = parse(&shared::expand(text), &names, angle())
        .ok()?
        .eval(&[]);
    value.is_finite().then_some(value)
}

fn error_text(s: Lang, error: Error) -> String {
    match error {
        Error::Empty | Error::Syntax => s.t("solver.syntax").into(),
        Error::Unknown(name) => format!("{} {name}", s.t("solver.unknown")),
        Error::TooComplex => s.t("solver.too_complex").into(),
    }
}

fn found(label: String, value: f64) -> Row {
    Row {
        label,
        value: format(value, SHOWN),
        ans: Some(format(value, KEPT)),
    }
}

struct Problem {
    unknowns: Vec<String>,
    equations: Vec<Equation>,
    stored: Vec<String>,
}

fn read(s: Lang, texts: &[&str], use_stored: bool) -> Result<Problem, Outcome> {
    let mut unknowns: Vec<String> = Vec::new();
    let stored = RefCell::new(Vec::<String>::new());
    let constant = |name: &str| {
        let letter = name.len() == 1;
        if letter && !use_stored {
            return None;
        }
        let value = variable(name)?;
        if letter && !stored.borrow().iter().any(|known| known == name) {
            stored.borrow_mut().push(name.into());
        }
        Some(value)
    };
    loop {
        unknowns.sort_unstable();
        let result = {
            let variables: Vec<&str> = unknowns.iter().map(String::as_str).collect();
            let names = Names {
                variables: &variables,
                functions: &[],
                constant: Some(&constant),
            };
            let equation = |text: &&str| {
                let mut sides = text.split('=');
                let f = parse(sides.next().unwrap_or(""), &names, angle())?;
                let g = sides.next().map(|side| parse(side, &names, angle()));
                Ok(Equation {
                    f,
                    g: g.transpose()?,
                })
            };
            texts.iter().map(equation).collect::<Result<Vec<_>, _>>()
        };
        match result {
            Ok(equations) => {
                return Ok(Problem {
                    unknowns,
                    equations,
                    stored: stored.take(),
                });
            }
            Err(Error::Unknown(name))
                if matches!(name.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z']) && name != "i" =>
            {
                if unknowns.len() == MOST {
                    return Err(Outcome::message(s.t("solver.too_many").into()));
                }
                unknowns.push(name);
            }
            Err(error) => return Err(Outcome::message(error_text(s, error))),
        }
    }
}

impl App {
    fn new() -> Self {
        let mut app = App {
            screen: Screen::Equations,
            equations: Vec::new(),
            x_min: "-10".into(),
            x_max: "10".into(),
            changed: false,
            templates: false,
            outcome: Outcome::default(),
            notice: None,
        };
        let old = || {
            let (_, texts) = saved::load(EQUATION)?;
            let [equation, x_min, x_max] = <[String; 3]>::try_from(texts).ok()?;
            Some([x_min, x_max, equation].into())
        };
        let texts = saved::load(EQUATIONS).map(|(_, texts)| texts).or_else(old);
        if let Some(mut texts) = texts.filter(|texts: &Vec<String>| texts.len() >= 2) {
            app.equations = texts.split_off(2);
            app.equations.truncate(MOST);
            app.x_max = texts.pop().unwrap_or_default();
            app.x_min = texts.pop().unwrap_or_default();
        }
        app
    }

    /// Writes the inputs that changed, when leaving their screen: not on every key, for the flash.
    fn save(&mut self) {
        if core::mem::take(&mut self.changed) {
            let mut texts = Vec::from([self.x_min.as_str(), &self.x_max]);
            texts.extend(self.typed());
            saved::save(EQUATIONS, 0, &texts);
        }
    }

    fn typed(&self) -> impl Iterator<Item = &str> {
        let texts = self.equations.iter().map(|text| text.trim());
        texts.filter(|text| !text.is_empty())
    }

    fn go(&mut self, ui: &mut Ui, screen: Screen, focus: usize) {
        self.screen = screen;
        self.notice = None;
        ui.set_focus(focus);
    }

    fn solve(&mut self, ui: &mut Ui, s: Lang) {
        self.save();
        self.equations.retain(|text| !text.trim().is_empty());
        self.outcome = self.outcome(s).unwrap_or_else(|outcome| outcome);
        self.go(ui, Screen::Results, 0);
    }

    fn outcome(&self, s: Lang) -> Result<Outcome, Outcome> {
        let message = |key: &str| Outcome::message(s.t(key).into());
        let texts: Vec<String> = self.typed().map(shared::expand).collect();
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        if texts.is_empty() {
            return Err(message("solver.empty"));
        }
        if texts.iter().any(|text| text.matches('=').count() > 1) {
            return Err(message("solver.equals"));
        }
        let mut problem = read(s, &texts, true)?;
        if problem.unknowns.is_empty() && !problem.stored.is_empty() {
            problem = read(s, &texts, false)?;
        }
        let stored = core::mem::take(&mut problem.stored);
        let mut outcome = self.classify(s, &texts, problem)?;
        for name in stored {
            let value = shared::variable(&name).unwrap_or_default();
            outcome.rows.push(Row {
                label: format!("{name}  {}", s.t("solver.used")),
                value,
                ans: None,
            });
        }
        Ok(outcome)
    }

    fn classify(&self, s: Lang, texts: &[&str], problem: Problem) -> Result<Outcome, Outcome> {
        let message = |key: &str| Outcome::message(s.t(key).into());
        let Problem {
            unknowns,
            mut equations,
            ..
        } = problem;
        let (m, n) = (equations.len(), unknowns.len());
        if n == 0 {
            let holds = equations.iter().all(|f| libm::fabs(f.eval(&[])) <= 1e-12);
            return Ok(message(if holds {
                "solver.infinite"
            } else {
                "solver.no_solution"
            }));
        }
        let names: Vec<&str> = unknowns.iter().map(String::as_str).collect();
        let forms: Option<Vec<_>> = equations
            .iter()
            .map(|f| algebra::linear_form(&|at| f.eval(at), n))
            .collect();
        if let Some(forms) = forms {
            let (matrix, rhs): (Vec<_>, Vec<_>) = forms.into_iter().unzip();
            return Ok(linear(s, texts, &names, &matrix, &rhs));
        }
        if m == 1 && n == 1 {
            let equation = equations.remove(0);
            return match algebra::polynomial_form(&|at| equation.eval(at)) {
                Some(c) => Ok(polynomial(s, names[0], &c)),
                None => self.search(s, names[0], equation),
            };
        }
        if m < n || n > 3 {
            return Err(message("solver.underdetermined"));
        }
        let (low, high) = self.interval(s)?;
        let residuals: Vec<_> = equations.iter().map(|f| |at: &[f64]| f.eval(at)).collect();
        let residuals: Vec<_> = residuals
            .iter()
            .map(|f| f as &dyn Fn(&[f64]) -> f64)
            .collect();
        let (sets, _) = Search {
            equations: &residuals,
            unknowns: n,
            range: (low, high),
        }
        .solutions();
        let mut rows = Vec::new();
        for (index, set) in sets.iter().enumerate() {
            for (name, &value) in names.iter().zip(set) {
                let label = match sets.len() {
                    1 => (*name).into(),
                    _ => format!("{name}{}", index + 1),
                };
                rows.push(found(label, value));
            }
        }
        let lists = sets.iter().map(|set| {
            let set: Vec<String> = set.iter().map(|&x| format(x, KEPT)).collect();
            format!("[{}]", set.join(", "))
        });
        rows.extend(all(s, lists.collect()));
        Ok(Outcome {
            message: Some(
                s.t(if sets.is_empty() {
                    "solver.none_inside"
                } else {
                    "solver.searched"
                })
                .into(),
            ),
            rows,
            searched: true,
            ..Outcome::default()
        })
    }

    fn interval(&self, s: Lang) -> Result<(f64, f64), Outcome> {
        let (Some(low), Some(high)) = (number(&self.x_min, -10.0), number(&self.x_max, 10.0))
        else {
            let text = format!("{} min / max", s.t("solver.invalid"));
            return Err(Outcome {
                searched: true,
                ..Outcome::message(text)
            });
        };
        if low >= high {
            return Err(Outcome {
                searched: true,
                ..Outcome::message(s.t("solver.bad_interval").into())
            });
        }
        Ok((low, high))
    }

    fn search(&self, s: Lang, name: &str, equation: Equation) -> Result<Outcome, Outcome> {
        let (low, high) = self.interval(s)?;
        let eval = |x: f64| equation.eval(&[x]);
        let solutions = algebra::solutions(&mut { eval }, low, high, LIMIT);
        let mut window = Window::new(low, high, -1.0, 1.0);
        let samples = (0..GRAPH.0).map(|column| eval(window.x_at(f64::from(column), GRAPH.0)));
        let samples: Vec<f64> = samples.chain([0.0]).collect();
        window.fit_y(samples.into_iter());
        let mut rows: Vec<Row> = solutions
            .iter()
            .enumerate()
            .map(|(index, &(from, to))| {
                let label = format!("{name}{}", index + 1);
                if from == to {
                    return found(label, from);
                }
                let (from, to) = (format(from, SHOWN), format(to, SHOWN));
                Row {
                    label,
                    value: format!("{from} ≤ {name} ≤ {to}"),
                    ans: None,
                }
            })
            .collect();
        let points = solutions.iter().filter(|(from, to)| from == to);
        rows.extend(all(s, points.map(|&(x, _)| format(x, KEPT)).collect()));
        let message = match solutions[..] {
            [] => Some("solver.no_root"),
            [(from, to)] if (from, to) == (low, high) => Some("solver.always"),
            _ if solutions.len() >= LIMIT => Some("solver.more"),
            _ => None,
        };
        Ok(Outcome {
            rows,
            message: message.map(|key| s.t(key).into()),
            graph: Some(Graph {
                equation,
                window,
                solutions,
            }),
            searched: true,
        })
    }

    fn frame(&mut self, ui: &mut Ui) {
        let s = Lang::current();
        if ui.leaving() {
            self.save();
        }
        if ui.take(Key::Back) {
            match self.screen {
                Screen::Equations => {
                    self.save();
                    ui.exit(0);
                }
                Screen::Interval => self.go(ui, Screen::Results, 0),
                Screen::Results => self.go(ui, Screen::Equations, 0),
            }
        }
        if self.screen != Screen::Results && ui.take(Key::EXE) {
            self.solve(ui, s);
        }
        match self.screen {
            Screen::Equations => self.equations_input(ui, s),
            Screen::Interval => self.interval_input(ui, s),
            Screen::Results => self.results(ui, s),
        }
    }

    fn equations_input(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("apps.solver"));
        self.templates |= ui.take_command("#templates");
        ui.toolbox_extras(&[(s.t("solver.templates"), "#templates")]);
        let blank = self.equations.last().is_none_or(|text| !text.is_empty());
        if blank && self.equations.len() < MOST {
            self.equations.push(String::new());
        }
        let mut solve = false;
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(6)
            .show(|ui| {
                for (index, text) in self.equations.iter_mut().enumerate() {
                    let hint = if index == 0 {
                        "x^2=2^x"
                    } else {
                        s.t("solver.add")
                    };
                    ui.math_field("", hint, text).on_change(|typed| {
                        *text = typed;
                        self.changed = true;
                    });
                }
                solve = ui.button(s.t("solver.solve")).clicked;
            });
        if solve {
            self.solve(ui, s);
            return;
        }
        ui.hints(&[
            ("EXE", s.t("solver.solve")),
            ("Toolbox", s.t("calculation.toolbox")),
            ("Back", s.t("solver.hint_back")),
        ]);
        if self.templates {
            let labels: Vec<String> = TEMPLATES.iter().map(|lines| lines.join(",  ")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let Some(picked) = ui.menu(s.t("solver.templates"), &labels).0 else {
                return;
            };
            self.templates = false;
            if let Some(index) = picked {
                self.equations.retain(|text| !text.trim().is_empty());
                let lines = TEMPLATES[index].iter().map(|&line| line.into());
                self.equations.extend(lines);
                self.equations.truncate(MOST);
                self.changed = true;
            }
        }
    }

    fn interval_input(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.interval"));
        let mut solve = false;
        ui.column().grow(1).padding(10, 6).gap(6).show(|ui| {
            for (label, field, default) in [
                ("min =", &mut self.x_min, "-10"),
                ("max =", &mut self.x_max, "10"),
            ] {
                ui.math_field(label, default, field).on_change(|text| {
                    *field = text;
                    self.changed = true;
                });
            }
            solve = ui.button(s.t("solver.solve")).clicked;
        });
        if solve {
            self.solve(ui, s);
            return;
        }
        ui.hints(&[
            ("EXE", s.t("solver.solve")),
            ("Back", s.t("solver.hint_back")),
        ]);
    }

    fn results(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.solutions"));
        let theme = ui.theme;
        let focus = ui.focus;
        let (mut notice, mut interval) = (None, false);
        let outcome = &self.outcome;
        if let Some(graph) = &outcome.graph {
            ui.row().padding(10, 2).show(|ui| {
                let mut plot = Plot::new(GRAPH.0, GRAPH.1, graph.window, &theme);
                plot.curve(CURVES[5], &mut |x| graph.equation.eval(&[x]));
                for &(from, to) in &graph.solutions {
                    plot.dot(theme.accent, from, 0.0, 2);
                    if from != to {
                        plot.segment(theme.accent, (from, 0.0), (to, 0.0));
                        plot.dot(theme.accent, to, 0.0, 2);
                    }
                }
                if let Some(&(x, _)) = graph.solutions.get(focus) {
                    plot.cursor(theme.accent, x, 0.0);
                }
                ui.shapes(GRAPH.0, GRAPH.1, plot.finish());
            });
        }
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(6)
            .show(|ui| {
                if let Some(message) = &outcome.message {
                    ui.row()
                        .background(theme.surface)
                        .radius(10)
                        .padding(10, 8)
                        .gap(8)
                        .align(Align::Center)
                        .show(|ui| {
                            ui.icon(Icon::TriangleAlert).size(16).color(AMBER_600);
                            ui.column().show(|ui| {
                                for line in wrap(message, Font::Body, 256) {
                                    ui.text(&line).color(theme.secondary);
                                }
                            });
                        });
                }
                for (index, row) in outcome.rows.iter().enumerate() {
                    let response = ui
                        .row()
                        .focusable()
                        .background(theme.surface)
                        .radius(10)
                        .padding(10, 8)
                        .gap(10)
                        .align(Align::Center)
                        .show(|ui| {
                            ui.text(&row.label).color(theme.secondary);
                            ui.spacer();
                            let room = 260 - text_size(&row.label, Font::Body).width;
                            if text_size(&row.value, Font::BodyStrong).width <= room {
                                ui.text(&row.value).font(Font::BodyStrong);
                                return;
                            }
                            ui.column().align(Align::End).show(|ui| {
                                for line in wrap(&row.value, Font::BodyStrong, room) {
                                    ui.text(&line).font(Font::BodyStrong);
                                }
                            });
                        });
                    if response.focused && ui.take_copy() {
                        shared::copy(&row.value);
                        notice = Some(("solver.copied", index));
                    }
                    if let Some(ans) = row.ans.as_ref().filter(|_| response.clicked) {
                        shared::set_variable("Ans", ans);
                        notice = Some(("solver.stored", index));
                    }
                }
                if outcome.searched && ui.button(s.t("solver.interval")).clicked {
                    interval = true;
                }
            });
        if interval {
            self.go(ui, Screen::Interval, 0);
            return;
        }
        if notice.is_some() {
            self.notice = notice;
        }
        match self.notice.filter(|&(_, at)| at == focus) {
            Some((text, _)) => {
                ui.row()
                    .padding(12, 5)
                    .gap(6)
                    .align(Align::Center)
                    .show(|ui| {
                        ui.icon(Icon::Equal).size(16).color(theme.accent);
                        ui.text(s.t(text))
                            .font(Font::SmallStrong)
                            .color(theme.accent);
                    });
            }
            None if self
                .outcome
                .rows
                .get(focus)
                .is_some_and(|row| row.ans.is_some()) =>
            {
                ui.hints(&[
                    ("OK", s.t("solver.hint_ans")),
                    ("Back", s.t("solver.hint_back")),
                ]);
            }
            None => ui.hints(&[("Back", s.t("solver.hint_back"))]),
        }
    }
}

fn all(s: Lang, values: Vec<String>) -> Option<Row> {
    let list = format!("[{}]", values.join(", "));
    (values.len() > 1).then(|| Row {
        label: s.t("solver.all").into(),
        value: round_decimals(&list, SHOWN, Notation::Decimal),
        ans: Some(list),
    })
}

fn polynomial(s: Lang, name: &str, c: &[f64]) -> Outcome {
    let names = s.list("solver.multiplicity");
    let roots = algebra::polynomial_roots(c);
    let distinct = roots.len();
    let mut rows: Vec<Row> = Vec::new();
    for (index, &(z, count)) in roots.iter().enumerate() {
        rows.push(Row {
            label: match names.get(count).filter(|_| count > 1) {
                Some(times) => format!("{name}{} ({times})", index + 1),
                None => format!("{name}{}", index + 1),
            },
            value: complex_text(z, SHOWN),
            ans: Some(complex_text(z, KEPT)),
        });
    }
    if let [k, b, a] = *c {
        rows.push(found(
            format!("Δ  {}", s.t("solver.discriminant")),
            b * b - 4.0 * a * k,
        ));
    }
    let texts: Vec<String> = c.iter().rev().map(|&k| exact_text(k, KEPT)).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    exact::prepare(angle_setting(), &["x"]);
    let exact = match exact::polynomial(&texts, distinct) {
        Some(exact::Polynomial::Roots(roots)) => Some(("solver.exact", roots)),
        Some(exact::Polynomial::Factored(factors)) => {
            Some(("solver.factored", factors.replace('x', name)))
        }
        None => None,
    };
    rows.extend(exact.map(|(label, value)| Row {
        label: s.t(label).into(),
        value,
        ans: None,
    }));
    let values = roots.iter().map(|&(z, _)| complex_text(z, KEPT));
    rows.extend(all(s, values.collect()));
    Outcome {
        rows,
        ..Outcome::default()
    }
}

fn linear(s: Lang, texts: &[&str], names: &[&str], matrix: &[Vec<f64>], rhs: &[f64]) -> Outcome {
    let x = match algebra::linear_system(matrix, rhs) {
        System::Unique(x) => x,
        System::None => return Outcome::message(s.t("solver.no_solution").into()),
        System::Infinite(x) => {
            let parameters = PARAMETERS.iter().filter(|name| !names.contains(name));
            let parameters: Vec<&&str> = parameters.collect();
            let rows = x.iter().zip(names).map(|(terms, name)| Row {
                label: (*name).into(),
                value: parametric(terms, &parameters),
                ans: None,
            });
            return Outcome {
                rows: rows.collect(),
                message: Some(s.t("solver.infinite").into()),
                ..Outcome::default()
            };
        }
    };
    let pairs = x.into_iter().zip(names);
    let mut rows: Vec<Row> = pairs
        .map(|(value, name)| found((*name).into(), value))
        .collect();
    exact::prepare(angle_setting(), names);
    let exact = (texts.len() == names.len()).then(|| exact::system(texts, names));
    rows.extend(exact.flatten().map(|value| Row {
        label: s.t("solver.exact").into(),
        value,
        ans: None,
    }));
    Outcome {
        rows,
        ..Outcome::default()
    }
}

fn parametric(terms: &[f64], parameters: &[&&str]) -> String {
    let mut out = String::new();
    for (index, &k) in terms.iter().enumerate().filter(|term| *term.1 != 0.0) {
        let name = index.checked_sub(1).and_then(|at| parameters.get(at));
        let size = libm::fabs(k);
        out += match (k < 0.0, out.is_empty()) {
            (true, _) => "-",
            (false, true) => "",
            (false, false) => "+",
        };
        let size = match name {
            Some(_) if size == 1.0 => String::new(),
            Some(_) if algebra::ratio(size).is_some_and(|(_, q)| q > 1.0) => {
                format!("({})", exact_text(size, SHOWN))
            }
            _ => exact_text(size, SHOWN),
        };
        out += &size;
        out += name.map_or("", |name| name);
    }
    if out.is_empty() { "0".into() } else { out }
}

fn main() -> u32 {
    let mut app = App::new();
    graphite_ui::run(|ui| app.frame(ui))
}
