// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod algebra;
mod exact;
mod saved;

use algebra::{System, complex_text};
use alloc::{format, string::String, vec::Vec};
use graphite_plot::{CURVES, Plot, Window};
use graphite_ui::{Align, Font, Icon, Ui, color::*, enlarge, shared, text_size, wrap};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, Error, Expr, Names, format, parse};
use n0120_hardware::keyboard::Key;

librecalc_abi::app!(
    "apps.solver",
    main,
    graphite_ui::app_icon(Icon::Equal, ROSE_500)
);

const SHOWN: usize = 10;
const KEPT: usize = 15;
const LIMIT: usize = 100;
const LETTERS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
const UNKNOWNS: [&str; 3] = ["x", "y", "z"];
const TEMPLATES: [&str; 4] = [
    "ax^2+bx+c = 0",
    "ax^3+bx^2+cx+d = 0",
    "ax^4+bx^3+cx^2+dx+e = 0",
    "ax^5+bx^4+cx^3+dx^2+ex+f = 0",
];
const GRAPH: (i16, i16) = (300, 90);

const POLYNOMIAL: &[u8] = b"solver/polynomial";
const LINEAR: &[u8] = b"solver/linear";
const EQUATION: &[u8] = b"solver/equation";

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Modes,
    Degree,
    Polynomial,
    Size,
    Linear,
    Equation,
    Results,
}

struct Row {
    label: String,
    value: String,
    ans: Option<String>,
}

struct Graph {
    f: Expr,
    g: Option<Expr>,
    window: Window,
    solutions: Vec<(f64, f64)>,
}

impl Graph {
    fn eval(&self, x: f64) -> f64 {
        self.f.eval(&[x]) - self.g.as_ref().map_or(0.0, |g| g.eval(&[x]))
    }
}

#[derive(Default)]
struct Outcome {
    rows: Vec<Row>,
    message: Option<String>,
    graph: Option<Graph>,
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
    input: Screen,
    degree: usize,
    coefficients: [String; 6],
    size: usize,
    grid: [[String; 4]; 3],
    equation: String,
    x_min: String,
    x_max: String,
    changed: [bool; 3],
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

fn names<'a>(variables: &'a [&'a str], constant: &'a dyn Fn(&str) -> Option<f64>) -> Names<'a> {
    Names {
        variables,
        functions: &[],
        constant: Some(constant),
    }
}

fn number(text: &str, empty: f64) -> Option<f64> {
    if text.trim().is_empty() {
        return Some(empty);
    }
    let value = parse(text, &names(&[], &variable), angle()).ok()?.eval(&[]);
    value.is_finite().then_some(value)
}

fn error_text(s: Lang, error: Error) -> String {
    match error {
        Error::Empty => s.t("solver.empty").into(),
        Error::Syntax => s.t("solver.syntax").into(),
        Error::Unknown(name) => format!("{} {name}", s.t("solver.unknown")),
        Error::TooComplex => s.t("solver.too_complex").into(),
    }
}

fn invalid(s: Lang, what: &str) -> Outcome {
    Outcome::message(format!("{} {what}", s.t("solver.invalid")))
}

impl App {
    fn new() -> Self {
        let mut app = App {
            screen: Screen::Modes,
            input: Screen::Polynomial,
            degree: 2,
            coefficients: Default::default(),
            size: 2,
            grid: Default::default(),
            equation: String::new(),
            x_min: "-10".into(),
            x_max: "10".into(),
            changed: [false; 3],
            outcome: Outcome::default(),
            notice: None,
        };
        if let Some((degree, texts)) = saved::load(POLYNOMIAL) {
            app.degree = (degree as usize).clamp(2, 5);
            for (field, text) in app.coefficients.iter_mut().zip(texts) {
                *field = text;
            }
        }
        if let Some((size, texts)) = saved::load(LINEAR) {
            app.size = (size as usize).clamp(2, 3);
            for (field, text) in app.grid.iter_mut().flatten().zip(texts) {
                *field = text;
            }
        }
        if let Some((_, mut texts)) = saved::load(EQUATION).filter(|(_, texts)| texts.len() == 3) {
            app.x_max = texts.pop().unwrap_or_default();
            app.x_min = texts.pop().unwrap_or_default();
            app.equation = texts.pop().unwrap_or_default();
        }
        app
    }

    /// Writes the inputs that changed, when leaving their screen: not on every key, for the flash.
    fn save(&mut self) {
        if core::mem::take(&mut self.changed[0]) {
            let texts: Vec<&str> = self.coefficients.iter().map(String::as_str).collect();
            saved::save(POLYNOMIAL, self.degree as u8, &texts);
        }
        if core::mem::take(&mut self.changed[1]) {
            let texts: Vec<&str> = self.grid.iter().flatten().map(String::as_str).collect();
            saved::save(LINEAR, self.size as u8, &texts);
        }
        if core::mem::take(&mut self.changed[2]) {
            saved::save(EQUATION, 0, &[&self.equation, &self.x_min, &self.x_max]);
        }
    }

    fn go(&mut self, ui: &mut Ui, screen: Screen, focus: usize) {
        self.screen = screen;
        self.notice = None;
        ui.set_focus(focus);
    }

    fn back(&mut self, ui: &mut Ui) {
        match self.screen {
            Screen::Modes => ui.exit(0),
            Screen::Degree => self.go(ui, Screen::Modes, 0),
            Screen::Size => self.go(ui, Screen::Modes, 1),
            Screen::Equation => {
                self.save();
                self.go(ui, Screen::Modes, 2);
            }
            Screen::Polynomial => {
                self.save();
                self.go(ui, Screen::Degree, self.degree - 2);
            }
            Screen::Linear => {
                self.save();
                self.go(ui, Screen::Size, self.size - 2);
            }
            Screen::Results => self.go(ui, self.input, 0),
        }
    }

    fn solve(&mut self, ui: &mut Ui, s: Lang) {
        self.save();
        self.outcome = match self.screen {
            Screen::Polynomial => self.polynomial(s),
            Screen::Linear => self.linear(s),
            _ => self.equation(s),
        };
        self.input = self.screen;
        self.go(ui, Screen::Results, 0);
    }

    fn polynomial(&self, s: Lang) -> Outcome {
        let mut c = Vec::new();
        for (text, letter) in self.coefficients.iter().zip(LETTERS).take(self.degree + 1) {
            match number(text, 0.0) {
                Some(value) => c.push(value),
                None => return invalid(s, letter),
            }
        }
        if c[0] == 0.0 {
            return Outcome::message(s.t("solver.leading_zero").into());
        }
        c.reverse();
        let names = s.list("solver.multiplicity");
        let rows: Vec<Row> = algebra::polynomial_roots(&c)
            .into_iter()
            .enumerate()
            .map(|(index, (z, count))| Row {
                label: match names.get(count).filter(|_| count > 1) {
                    Some(name) => format!("x{} ({name})", index + 1),
                    None => format!("x{}", index + 1),
                },
                value: complex_text(z, SHOWN),
                ans: Some(complex_text(z, KEPT)),
            })
            .collect();
        let distinct = rows.len();
        let mut rows = rows;
        if let [k, b, a] = c[..] {
            let delta = b * b - 4.0 * a * k;
            rows.push(Row {
                label: format!("Δ  {}", s.t("solver.discriminant")),
                value: format(delta, SHOWN),
                ans: Some(format(delta, KEPT)),
            });
        }
        let texts: Vec<&str> = self.coefficients[..=self.degree]
            .iter()
            .map(String::as_str)
            .collect();
        exact::prepare(angle_setting(), &["x"]);
        let exact = match exact::polynomial(&texts, distinct) {
            Some(exact::Polynomial::Roots(roots)) => Some(("solver.exact", roots)),
            Some(exact::Polynomial::Factored(factors)) => Some(("solver.factored", factors)),
            None => None,
        };
        if let Some((label, value)) = exact {
            rows.push(Row {
                label: s.t(label).into(),
                value,
                ans: None,
            });
        }
        Outcome {
            rows,
            ..Outcome::default()
        }
    }

    fn linear(&self, s: Lang) -> Outcome {
        let n = self.size;
        let (mut matrix, mut rhs) = (Vec::new(), Vec::new());
        for (row, fields) in self.grid.iter().enumerate().take(n) {
            let mut values = Vec::new();
            for (column, text) in fields[..n].iter().chain([&fields[3]]).enumerate() {
                let name = UNKNOWNS.get(column).filter(|_| column < n).unwrap_or(&"=");
                match number(text, 0.0) {
                    Some(value) => values.push(value),
                    None => return invalid(s, &format!("({}, {name})", row + 1)),
                }
            }
            rhs.push(values.pop().unwrap_or(0.0));
            matrix.push(values);
        }
        match algebra::linear_system(&matrix, &rhs) {
            System::Unique(x) => {
                let mut rows: Vec<Row> = x
                    .into_iter()
                    .zip(UNKNOWNS)
                    .map(|(value, name)| Row {
                        label: name.into(),
                        value: format(value, SHOWN),
                        ans: Some(format(value, KEPT)),
                    })
                    .collect();
                let texts: Vec<Vec<&str>> = self.grid[..n]
                    .iter()
                    .map(|fields| {
                        fields[..n]
                            .iter()
                            .chain([&fields[3]])
                            .map(String::as_str)
                            .collect()
                    })
                    .collect();
                exact::prepare(angle_setting(), &UNKNOWNS[..n]);
                if let Some(value) = exact::linear(&texts, &UNKNOWNS[..n]) {
                    rows.push(Row {
                        label: s.t("solver.exact").into(),
                        value,
                        ans: None,
                    });
                }
                Outcome {
                    rows,
                    ..Outcome::default()
                }
            }
            System::None => Outcome::message(s.t("solver.no_solution").into()),
            System::Infinite => Outcome::message(s.t("solver.infinite").into()),
        }
    }

    fn equation(&self, s: Lang) -> Outcome {
        let (Some(low), Some(high)) = (number(&self.x_min, -10.0), number(&self.x_max, 10.0))
        else {
            return invalid(s, "x min / x max");
        };
        if low >= high {
            return Outcome::message(s.t("solver.bad_interval").into());
        }
        let sides: Vec<&str> = self.equation.split('=').collect();
        if sides.len() > 2 {
            return Outcome::message(s.t("solver.equals").into());
        }
        let names = names(&["x"], &variable);
        let parsed = |text: &str| parse(text, &names, angle());
        let (f, g) = match (
            parsed(sides[0]),
            sides.get(1).map(|side| parsed(side)).transpose(),
        ) {
            (Ok(f), Ok(g)) => (f, g),
            (Err(error), _) | (_, Err(error)) => return Outcome::message(error_text(s, error)),
        };
        let mut graph = Graph {
            f,
            g,
            window: Window::new(low, high, -1.0, 1.0),
            solutions: Vec::new(),
        };
        graph.solutions = algebra::solutions(&mut |x| graph.eval(x), low, high, LIMIT);
        let samples =
            (0..GRAPH.0).map(|column| graph.eval(graph.window.x_at(f64::from(column), GRAPH.0)));
        let mut window = graph.window;
        window.fit_y(samples.chain([0.0]));
        graph.window = window;
        let rows = graph
            .solutions
            .iter()
            .enumerate()
            .map(|(index, &(from, to))| Row {
                label: format!("x{}", index + 1),
                value: if from == to {
                    format(from, SHOWN)
                } else {
                    format!("{} ≤ x ≤ {}", format(from, SHOWN), format(to, SHOWN))
                },
                ans: (from == to).then(|| format(from, KEPT)),
            })
            .collect();
        let message = match graph.solutions[..] {
            [] => Some("solver.no_root"),
            [(from, to)] if (from, to) == (low, high) => Some("solver.always"),
            _ if graph.solutions.len() >= LIMIT => Some("solver.more"),
            _ => None,
        };
        let message = message.map(|key| s.t(key).into());
        Outcome {
            rows,
            message,
            graph: Some(graph),
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let s = Lang::current();
        if ui.leaving() {
            self.save();
        }
        if ui.take(Key::Back) {
            self.back(ui);
        }
        let input = matches!(
            self.screen,
            Screen::Polynomial | Screen::Linear | Screen::Equation
        );
        if input && ui.take(Key::EXE) {
            self.solve(ui, s);
        }
        match self.screen {
            Screen::Modes => self.modes(ui, s),
            Screen::Degree => self.degree(ui, s),
            Screen::Size => self.size(ui, s),
            Screen::Polynomial => self.polynomial_input(ui, s),
            Screen::Linear => self.linear_input(ui, s),
            Screen::Equation => self.equation_input(ui, s),
            Screen::Results => self.results(ui, s),
        }
        if input {
            ui.hints(&[
                ("EXE", s.t("solver.solve")),
                ("Back", s.t("solver.hint_back")),
            ]);
        }
    }

    fn modes(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("apps.solver"));
        let mut picked = None;
        ui.column().grow(1).padding(10, 6).gap(6).show(|ui| {
            let modes = [
                (
                    Icon::Sigma,
                    "solver.polynomial",
                    "solver.polynomial_info",
                    Screen::Degree,
                ),
                (
                    Icon::Pencil,
                    "solver.linear",
                    "solver.linear_info",
                    Screen::Size,
                ),
                (
                    Icon::Equal,
                    "solver.equation",
                    "solver.equation_info",
                    Screen::Equation,
                ),
            ];
            for (icon, label, info, screen) in modes {
                ui.list_row(icon, s.t(label), s.t(info))
                    .on_click(|| picked = Some(screen));
            }
        });
        if let Some(screen) = picked {
            self.go(ui, screen, 0);
        }
    }

    fn degree(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.degree"));
        let mut picked = None;
        ui.column().grow(1).padding(10, 6).gap(6).show(|ui| {
            for (index, label) in s.list("solver.degrees").iter().enumerate() {
                let power = format!("x^{}", index + 2);
                ui.list_row(Icon::Sigma, label, &power)
                    .on_click(|| picked = Some(index + 2));
            }
        });
        if let Some(degree) = picked {
            self.changed[0] |= degree != self.degree;
            self.degree = degree;
            self.go(ui, Screen::Polynomial, 0);
        }
    }

    fn size(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.unknowns"));
        let mut picked = None;
        ui.column().grow(1).padding(10, 6).gap(6).show(|ui| {
            for (index, label) in s.list("solver.sizes").iter().enumerate() {
                let unknowns = UNKNOWNS[..index + 2].join(", ");
                ui.list_row(Icon::Pencil, label, &unknowns)
                    .on_click(|| picked = Some(index + 2));
            }
        });
        if let Some(size) = picked {
            self.changed[1] |= size != self.size;
            self.size = size;
            self.go(ui, Screen::Linear, 0);
        }
    }

    fn polynomial_input(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.polynomial"));
        let secondary = ui.theme.secondary;
        let mut solve = false;
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(6)
            .show(|ui| {
                ui.text(TEMPLATES[self.degree - 2])
                    .font(Font::BodyStrong)
                    .color(secondary);
                let fields = self
                    .coefficients
                    .iter_mut()
                    .zip(LETTERS)
                    .take(self.degree + 1);
                for (field, letter) in fields {
                    let label = format!("{letter} =");
                    ui.math_field(&label, "0", field).on_change(|text| {
                        *field = text;
                        self.changed[0] = true;
                    });
                }
                solve = ui.button(s.t("solver.solve")).clicked;
            });
        if solve {
            self.solve(ui, s);
        }
    }

    fn linear_input(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.linear"));
        let n = self.size;
        let secondary = ui.theme.secondary;
        let width = if n == 2 { 86 } else { 64 };
        let mut solve = false;
        ui.column()
            .scroll()
            .grow(1)
            .padding(6, 4)
            .gap(6)
            .show(|ui| {
                for fields in self.grid.iter_mut().take(n) {
                    ui.row().gap(3).align(Align::Center).show(|ui| {
                        for (column, field) in fields.iter_mut().enumerate() {
                            if (n..3).contains(&column) {
                                continue;
                            }
                            if column == 3 {
                                ui.text("=").font(Font::BodyStrong).color(secondary);
                            }
                            ui.column().width(width).show(|ui| {
                                ui.math_field("", "0", field).on_change(|text| {
                                    *field = text;
                                    self.changed[1] = true;
                                });
                            });
                            if let Some(unknown) = UNKNOWNS.get(column).filter(|_| column < n) {
                                ui.text(unknown).font(Font::BodyStrong).color(secondary);
                            }
                        }
                    });
                }
                solve = ui.button(s.t("solver.solve")).clicked;
            });
        if solve {
            self.solve(ui, s);
        }
    }

    fn equation_input(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.equation"));
        let secondary = ui.theme.secondary;
        let mut solve = false;
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(6)
            .show(|ui| {
                ui.math_field("", "x^2=2^x", &self.equation)
                    .on_change(|text| {
                        self.equation = text;
                        self.changed[2] = true;
                    });
                ui.text(s.t("solver.equals_key"))
                    .font(Font::Small)
                    .color(secondary);
                ui.text(s.t("solver.interval"))
                    .font(Font::SmallStrong)
                    .color(secondary);
                ui.row().gap(6).show(|ui| {
                    for (label, field, default) in [
                        ("x min", &mut self.x_min, "-10"),
                        ("x max", &mut self.x_max, "10"),
                    ] {
                        ui.column().grow(1).show(|ui| {
                            ui.math_field(label, default, field).on_change(|text| {
                                *field = text;
                                self.changed[2] = true;
                            });
                        });
                    }
                });
                solve = ui.button(s.t("solver.solve")).clicked;
            });
        if solve {
            self.solve(ui, s);
        }
    }

    fn results(&mut self, ui: &mut Ui, s: Lang) {
        ui.status_bar(s.t("solver.solutions"));
        let theme = ui.theme;
        let focus = ui.focus;
        let mut notice = None;
        let outcome = &self.outcome;
        if let Some(graph) = &outcome.graph {
            ui.row().padding(10, 2).show(|ui| {
                let mut plot = Plot::new(GRAPH.0, GRAPH.1, graph.window, &theme);
                plot.curve(CURVES[5], &mut |x| graph.eval(x));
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
                            let room = 260 - text_size(&row.label, enlarge(Font::Body)).width;
                            if text_size(&row.value, enlarge(Font::BodyStrong)).width <= room {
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
            });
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

fn main() -> u32 {
    let mut app = App::new();
    graphite_ui::run(|ui| app.frame(ui))
}
