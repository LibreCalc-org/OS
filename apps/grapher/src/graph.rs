// SPDX-License-Identifier: GPL-3.0-only

use crate::functions::{Functions, NAMES, number};
use crate::implicit::{Curve, trace};
use crate::picker;
use alloc::{format, string::String, vec::Vec};
use graphite_plot::{CURVES, Plot, Window};
use graphite_ui::{Align, Font, Ui, color::RED_500, text_size};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, format as show, solve};
use n0120_hardware::{
    Rect,
    keyboard::{InputMode, Key},
};

pub const WIDTH: i16 = 320;
pub const HEIGHT: i16 = 162;
const BAND: i16 = 18;
const DIGITS: usize = 6;

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    None,
    Calculate,
    Window,
    Intersect,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Root,
    Minimum,
    Maximum,
    Intersection,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Root => "grapher.root",
            Kind::Minimum => "grapher.minimum",
            Kind::Maximum => "grapher.maximum",
            Kind::Intersection => "grapher.intersection",
        }
    }
}

enum Outcome {
    Point(Kind, f64, f64),
    Integral(f64, f64, f64),
    Slope(f64, f64, f64),
    Missing,
}

struct Samples {
    window: Window,
    revision: u32,
    values: [Vec<f64>; 6],
    curves: [Option<Curve>; 6],
}

pub struct Graph {
    pub window: Window,
    trace: bool,
    selected: usize,
    cursor: f64,
    outcome: Option<Outcome>,
    analysis: Option<(Kind, usize)>,
    /// The direction (-1, 0, 1), radius and widenings of the search for the next result.
    search: Option<(i32, f64, u32)>,
    bound: Option<Option<f64>>,
    typed: String,
    menu: Menu,
    fields: [String; 4],
    edited: [bool; 4],
    refused: bool,
    samples: Samples,
}

fn standard() -> Window {
    let half = 10.0 * f64::from(HEIGHT) / f64::from(WIDTH);
    Window::new(-10.0, 10.0, -half, half)
}

impl Graph {
    pub fn new(window: Window) -> Self {
        Graph {
            window: if window.is_valid() {
                window
            } else {
                standard()
            },
            trace: true,
            selected: 0,
            cursor: f64::NAN,
            outcome: None,
            analysis: None,
            search: None,
            bound: None,
            typed: String::new(),
            menu: Menu::None,
            fields: Default::default(),
            edited: [false; 4],
            refused: false,
            samples: Samples {
                window: Window::default(),
                revision: u32::MAX,
                values: Default::default(),
                curves: Default::default(),
            },
        }
    }

    pub fn default_window() -> Window {
        standard()
    }

    fn tracing(&self, functions: &Functions) -> bool {
        self.trace && functions.plotted(self.selected)
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index;
    }

    pub fn enter(&mut self, functions: &Functions) {
        let list = functions.plotted_list();
        if !list.contains(&self.selected) {
            self.selected = list.first().copied().unwrap_or(0);
        }
        let Window { x_min, x_max, .. } = self.window;
        if !(self.cursor >= x_min && self.cursor <= x_max) {
            self.cursor = self.window.x_at(f64::from(WIDTH / 2), WIDTH);
        }
        (self.bound, self.outcome) = (None, None);
        (self.analysis, self.search) = (None, None);
    }

    /// Handles the keys of the graph. True to go back to the tabs; `changed` is set when the
    /// window moved (to be saved).
    pub fn keys(&mut self, ui: &mut Ui, functions: &Functions, changed: &mut bool) -> bool {
        if self.menu != Menu::None {
            return false;
        }
        let before = self.window;
        let [left, right, up, down] =
            [Key::Left, Key::Right, Key::Up, Key::Down].map(|key| ui.take(key));
        let step = i32::from(right) - i32::from(left);
        // A held arrow speeds the cursor up: twice as far every 6 repeats, up to 16 pixels.
        let pixels = step << (ui.repeats() / 6).min(4);
        if self.search.is_some() {
            if ui.take(Key::Back) {
                (self.search, self.analysis) = (None, None);
            }
            return false;
        }
        if let Some(lower) = self.bound {
            if step != 0 {
                self.typed.clear();
                self.step(functions, pixels);
            }
            if ui.take(Key::Backspace) {
                self.typed.pop();
            }
            while let Some(text) = ui.typed(InputMode::Math) {
                self.typed.push_str(text);
                if let Some(x) = number(&self.typed) {
                    self.move_to(functions, x);
                }
            }
            if ui.take(Key::Back) {
                (self.bound, self.outcome) = (None, None);
                self.typed.clear();
            } else if ui.take(Key::OK) || ui.take(Key::EXE) {
                let x = if self.typed.is_empty() {
                    self.cursor
                } else {
                    let Some(x) = number(&self.typed) else {
                        return false;
                    };
                    x
                };
                self.typed.clear();
                self.move_to(functions, x);
                match lower {
                    None => self.bound = Some(Some(x)),
                    Some(a) => {
                        self.bound = None;
                        let value =
                            solve::integral(&mut |x| functions.eval(self.selected, x), a, x);
                        self.outcome = Some(Outcome::Integral(a, x, value));
                    }
                }
            }
            *changed |= self.window != before;
            return false;
        }
        if ui.take(Key::Back) {
            // Back puts a result away before it leaves the graph.
            let leave = self.analysis.is_none() && self.outcome.is_none();
            (self.analysis, self.outcome) = (None, None);
            return leave;
        }
        if ui.take(Key::Var) {
            self.open_window_menu();
        } else if ui.take(Key::OK) || ui.take(Key::EXE) || ui.take(Key::Toolbox) {
            self.menu = Menu::Calculate;
        }
        let zoom = if ui.take(Key::Plus) {
            Some(1.0 / 1.5)
        } else if ui.take(Key::Minus) {
            Some(1.5)
        } else {
            None
        };
        if self.tracing(functions) {
            if step != 0 {
                if let Some((kind, other)) = self.analysis {
                    self.calculate(kind, other, step);
                } else {
                    self.outcome = None;
                    self.step(functions, pixels);
                }
            }
            if up || down {
                let list = functions.plotted_list();
                let at = list
                    .iter()
                    .position(|&index| index == self.selected)
                    .unwrap_or(0);
                let next = if up { at + list.len() - 1 } else { at + 1 } % list.len();
                self.selected = list[next];
                self.outcome = None;
                self.analysis = None;
                self.follow(functions);
            }
            if let Some(factor) = zoom {
                let y = functions.eval(self.selected, self.cursor);
                let Window { y_min, y_max, .. } = self.window;
                let y = if y.is_finite() && y >= y_min && y <= y_max {
                    y
                } else {
                    0.5 * (y_min + y_max)
                };
                self.window.zoom(factor, self.cursor, y);
            }
        } else {
            let (dx, dy) = (
                step as f64 * 0.1,
                (i32::from(up) - i32::from(down)) as f64 * 0.1,
            );
            self.window.pan(dx, dy);
            if let Some(factor) = zoom {
                let Window {
                    x_min,
                    x_max,
                    y_min,
                    y_max,
                } = self.window;
                self.window
                    .zoom(factor, 0.5 * (x_min + x_max), 0.5 * (y_min + y_max));
            }
        }
        *changed |= self.window != before;
        false
    }

    fn step(&mut self, functions: &Functions, step: i32) {
        let column =
            libm::round(self.window.column(self.cursor, WIDTH)).clamp(-1.0, f64::from(WIDTH));
        self.cursor = self.window.x_at(column + f64::from(step), WIDTH);
        if self.cursor < self.window.x_min {
            self.window.pan(-0.25, 0.0);
        } else if self.cursor > self.window.x_max {
            self.window.pan(0.25, 0.0);
        }
        self.follow(functions);
    }

    fn move_to(&mut self, functions: &Functions, x: f64) {
        self.cursor = x;
        let Window { x_min, x_max, .. } = self.window;
        if !(x >= x_min && x <= x_max) {
            self.window
                .pan((x - 0.5 * (x_min + x_max)) / (x_max - x_min), 0.0);
        }
        self.follow(functions);
    }

    fn follow(&mut self, functions: &Functions) {
        let y = functions.eval(self.selected, self.cursor);
        let Window { y_min, y_max, .. } = self.window;
        if y.is_finite() && !(y >= y_min && y <= y_max) {
            self.window
                .pan(0.0, (y - 0.5 * (y_min + y_max)) / (y_max - y_min));
        }
    }

    fn calculate(&mut self, kind: Kind, other: usize, direction: i32) {
        self.trace = true;
        (self.analysis, self.outcome) = (Some((kind, other)), None);
        self.search = Some((direction, 0.5 * (self.window.x_max - self.window.x_min), 0));
    }

    /// Searches around the cursor once per frame, twice as far each time, so Back can cancel.
    fn search_step(&mut self, functions: &Functions) {
        let (Some((kind, other)), Some((direction, radius, widened))) =
            (self.analysis, self.search.take())
        else {
            return;
        };
        let (selected, origin) = (self.selected, self.cursor);
        let tolerance = 1e-7 * (1.0 + libm::fabs(origin));
        let (x_min, x_max) = match direction {
            -1 => (origin - radius, origin + tolerance),
            1 => (origin - tolerance, origin + radius),
            _ => (origin - radius, origin + radius),
        };
        let mut f = |x: f64| functions.eval(selected, x);
        let samples = WIDTH as usize;
        let found: Vec<(f64, f64)> = match kind {
            Kind::Root => solve::roots(&mut f, x_min, x_max, samples, samples)
                .into_iter()
                .map(|x| (x, 0.0))
                .collect(),
            Kind::Minimum | Kind::Maximum => solve::extrema(
                &mut f,
                x_min,
                x_max,
                samples,
                kind == Kind::Maximum,
                samples,
            ),
            Kind::Intersection => {
                let mut difference =
                    |x: f64| functions.eval(selected, x) - functions.eval(other, x);
                solve::roots(&mut difference, x_min, x_max, samples, samples)
                    .into_iter()
                    .map(|x| (x, functions.eval(selected, x)))
                    .collect()
            }
        };
        let pick = found
            .iter()
            .filter(|&&(x, y)| {
                x.is_finite()
                    && y.is_finite()
                    && (direction == 0 || (x - origin) * f64::from(direction) > tolerance)
            })
            .min_by(|a, b| libm::fabs(a.0 - origin).total_cmp(&libm::fabs(b.0 - origin)));
        if let Some(&(x, y)) = pick {
            self.cursor = x;
            self.outcome = Some(Outcome::Point(kind, x, y));
            let Window {
                x_min,
                x_max,
                y_min,
                y_max,
            } = self.window;
            if !(x >= x_min && x <= x_max && y >= y_min && y <= y_max) {
                let (half_x, half_y) = ((x_max - x_min) / 2.0, (y_max - y_min) / 2.0);
                let window = Window::new(x - half_x, x + half_x, y - half_y, y + half_y);
                if window.is_valid() {
                    self.window = window;
                }
            }
        } else if widened < 24 && x_min.is_finite() && x_max.is_finite() {
            self.search = Some((direction, 2.0 * radius, widened + 1));
        } else {
            self.outcome = Some(Outcome::Missing);
        }
    }

    fn open_window_menu(&mut self) {
        let Window {
            x_min,
            x_max,
            y_min,
            y_max,
        } = self.window;
        self.fields = [x_min, x_max, y_min, y_max].map(|value| show(value, DIGITS));
        (self.edited, self.refused) = ([false; 4], false);
        self.menu = Menu::Window;
    }

    fn auto(&mut self, functions: &Functions) {
        let window = self.window;
        let list = functions.plotted_list();
        if list.is_empty() {
            self.window = standard();
            return;
        }
        let values = list.iter().flat_map(|&index| {
            (0..WIDTH)
                .map(move |column| functions.eval(index, window.x_at(f64::from(column), WIDTH)))
        });
        self.window.fit_y(values);
    }

    fn refresh(&mut self, functions: &Functions) {
        if self.samples.window == self.window && self.samples.revision == functions.revision {
            return;
        }
        let window = self.window;
        for (index, values) in self.samples.values.iter_mut().enumerate() {
            values.clear();
            if functions.plotted(index) {
                values
                    .extend((0..WIDTH).map(|column| {
                        functions.eval(index, window.x_at(f64::from(column), WIDTH))
                    }));
            }
        }
        for (index, curve) in self.samples.curves.iter_mut().enumerate() {
            *curve = functions
                .curve(index)
                .map(|relation| trace(&|x, y| functions.at(index, x, y), relation, &window));
        }
        (self.samples.window, self.samples.revision) = (window, functions.revision);
    }

    pub fn show(&mut self, ui: &mut Ui, functions: &Functions, inside: bool, changed: &mut bool) {
        let s = Lang::current();
        let before = self.window;
        self.search_step(functions);
        if self.search.is_some() {
            ui.repaint_after(1);
        }
        self.refresh(functions);
        let window = self.window;
        let samples = &self.samples.values;
        let sample = |index: usize, x: f64| {
            let column = window.column(x, WIDTH);
            let rounded = libm::round(column);
            match samples[index].get(rounded as usize) {
                Some(&value) if rounded >= 0.0 && libm::fabs(column - rounded) < 1e-6 => value,
                _ => functions.eval(index, x),
            }
        };
        let selected = self.selected;
        let color = CURVES[selected];
        let mut plot = Plot::new(WIDTH, HEIGHT, window, &ui.theme);
        let list = functions.plotted_list();
        let shade = match (&self.outcome, self.bound) {
            (Some(Outcome::Integral(a, b, _)), _) => Some((*a, *b)),
            (_, Some(Some(a))) if inside => Some((a, self.cursor)),
            _ => None,
        };
        if let Some((a, b)) = shade {
            plot.fill_under(color, 120, &mut |x| sample(selected, x), a.min(b), a.max(b));
            plot.vertical(color, a);
        }
        for (curve, color) in self.samples.curves.iter().zip(CURVES) {
            if let Some(curve) = curve {
                curve.draw(&mut plot, color);
            }
        }
        for &index in &list {
            plot.curve(CURVES[index], &mut |x| sample(index, x));
        }
        match self.outcome {
            Some(Outcome::Point(_, x, y)) => plot.dot(color, x, y, 3),
            Some(Outcome::Slope(x, y, slope)) => {
                let at = |t: f64| (t, y + slope * (t - x));
                plot.segment(ui.theme.secondary, at(window.x_min), at(window.x_max));
            }
            _ => {}
        }
        let tracing = inside && self.tracing(functions);
        let y = sample(selected, self.cursor);
        if tracing {
            plot.cursor(color, self.cursor, y);
        }
        if list.is_empty() && self.samples.curves.iter().all(Option::is_none) {
            let text = s.t("grapher.nothing");
            let size = text_size(text, Font::Small);
            plot.text_at(
                text,
                (WIDTH - size.width) / 2,
                HEIGHT / 3,
                Font::Small,
                plot.colors.text,
            );
        }

        let (text_color, secondary) = (ui.theme.text, ui.theme.secondary);
        let name = format!("{}(x)", NAMES[selected]);
        let at = |x: f64, y: f64| format!("x={}  y={}", show(x, DIGITS), show(y, DIGITS));
        let parts: Vec<(String, u16)> = if self.search.is_some() {
            [(s.t("grapher.searching").into(), ui.theme.accent)].into()
        } else if !tracing {
            let Window {
                x_min,
                x_max,
                y_min,
                y_max,
            } = window;
            let range = |a: f64, b: f64| format!("{} .. {}", show(a, 4), show(b, 4));
            let mode = if inside { s.t("grapher.navigate") } else { "" };
            [
                (mode.into(), ui.theme.accent),
                (format!("x: {}", range(x_min, x_max)), secondary),
                (format!("y: {}", range(y_min, y_max)), secondary),
            ]
            .into()
        } else if let Some(lower) = self.bound {
            let label = s.t(if lower.is_none() {
                "grapher.lower"
            } else {
                "grapher.upper"
            });
            let value = if self.typed.is_empty() {
                show(self.cursor, DIGITS)
            } else {
                format!("{}|", self.typed)
            };
            [
                (format!("∫ {name}"), color),
                (label.into(), secondary),
                (
                    format!("x={value}"),
                    if self.typed.is_empty() || number(&self.typed).is_some() {
                        text_color
                    } else {
                        RED_500
                    },
                ),
            ]
            .into()
        } else {
            match self.outcome {
                Some(Outcome::Point(kind, x, y)) => {
                    [(s.t(kind.key()).into(), color), (at(x, y), text_color)].into()
                }
                Some(Outcome::Integral(a, b, value)) => [
                    (format!("∫ {name}"), color),
                    (
                        format!("{} → {}", show(a, DIGITS), show(b, DIGITS)),
                        secondary,
                    ),
                    (format!("= {}", show(value, DIGITS)), text_color),
                ]
                .into(),
                Some(Outcome::Slope(x, _, slope)) => [
                    (format!("{}'({})", NAMES[selected], show(x, DIGITS)), color),
                    (format!("= {}", show(slope, DIGITS)), text_color),
                ]
                .into(),
                Some(Outcome::Missing) => [(s.t("grapher.not_found").into(), RED_500)].into(),
                None => [
                    (format!("{} {name}", s.t("grapher.trace")), color),
                    (at(self.cursor, y), text_color),
                ]
                .into(),
            }
        };
        let top = HEIGHT - BAND;
        let background = ui.theme.surface;
        plot.rect(
            Rect {
                x: 0,
                y: top,
                width: WIDTH,
                height: BAND,
            },
            background,
            235,
        );
        let mut x = 8;
        for (text, color) in parts.iter().filter(|part| !part.0.is_empty()) {
            let size = text_size(text, Font::Small);
            plot.text_at(text, x, top + (BAND - size.height) / 2, Font::Small, *color);
            x += size.width + 8;
        }
        ui.shapes(WIDTH, HEIGHT, plot.finish());
        *changed |= self.window != before;
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.search.is_some() {
            [("Back", "grapher.cancel")].into()
        } else if self.analysis.is_some() {
            [
                ("←→", "grapher.results"),
                ("+-", "grapher.zoom"),
                ("Back", "grapher.trace"),
            ]
            .into()
        } else if self.bound.is_some() {
            [
                ("←→", "grapher.move"),
                ("OK", "grapher.confirm"),
                ("Back", "grapher.cancel"),
            ]
            .into()
        } else {
            [
                ("Toolbox", "grapher.tools"),
                ("+-", "grapher.zoom"),
                ("Back", "grapher.back_tabs"),
            ]
            .into()
        }
    }

    pub fn menus(&mut self, ui: &mut Ui, functions: &Functions, angle: Angle, changed: &mut bool) {
        let s = Lang::current();
        let before = self.window;
        match self.menu {
            Menu::None => {}
            Menu::Calculate => {
                let mode = s.t(if self.trace {
                    "grapher.navigate"
                } else {
                    "grapher.trace"
                });
                let keys = [
                    "grapher.root",
                    "grapher.minimum",
                    "grapher.maximum",
                    "grapher.intersection",
                    "grapher.integral",
                    "grapher.derivative",
                ];
                let mut items: Vec<&str> = keys.iter().map(|key| s.t(key)).collect();
                items.extend([mode, s.t("grapher.window")]);
                if !functions.plotted(self.selected) {
                    items.drain(..keys.len());
                }
                let offset = if functions.plotted(self.selected) {
                    0
                } else {
                    keys.len()
                };
                if let Some(picked) = picker(ui, s.t("grapher.tools"), &items, 2) {
                    self.menu = Menu::None;
                    if let Some(picked) = picked {
                        self.pick(functions, picked + offset);
                        // A menu opened from this one starts at its first item.
                        ui.set_focus(0);
                    }
                }
            }
            Menu::Intersect => {
                let others: Vec<usize> = functions
                    .plotted_list()
                    .into_iter()
                    .filter(|&index| index != self.selected)
                    .collect();
                let names: Vec<String> = others
                    .iter()
                    .map(|&index| format!("{}(x)", NAMES[index]))
                    .collect();
                let items: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(picked) = picker(ui, s.t("grapher.intersect_with"), &items, 3) {
                    self.menu = Menu::None;
                    if let Some(picked) = picked {
                        self.calculate(Kind::Intersection, others[picked], 0);
                    }
                }
            }
            Menu::Window => self.window_menu(ui, functions, angle),
        }
        *changed |= self.window != before;
    }

    fn pick(&mut self, functions: &Functions, item: usize) {
        self.outcome = None;
        self.analysis = None;
        self.trace |= item < 6;
        match item {
            0 => self.calculate(Kind::Root, 0, 0),
            1 => self.calculate(Kind::Minimum, 0, 0),
            2 => self.calculate(Kind::Maximum, 0, 0),
            3 => {
                let others: Vec<usize> = functions
                    .plotted_list()
                    .into_iter()
                    .filter(|&index| index != self.selected)
                    .collect();
                match others[..] {
                    [] => self.outcome = Some(Outcome::Missing),
                    [other] => self.calculate(Kind::Intersection, other, 0),
                    _ => self.menu = Menu::Intersect,
                }
            }
            4 => self.bound = Some(None),
            5 => {
                let mut f = |x: f64| functions.eval(self.selected, x);
                let slope = solve::derivative(&mut f, self.cursor);
                self.outcome = Some(Outcome::Slope(self.cursor, f(self.cursor), slope));
            }
            6 => {
                self.trace = !self.trace;
                self.enter(functions);
            }
            _ => self.open_window_menu(),
        }
    }

    fn window_menu(&mut self, ui: &mut Ui, functions: &Functions, angle: Angle) {
        let s = Lang::current();
        let (surface, track, secondary) = (ui.theme.surface, ui.theme.track, ui.theme.secondary);
        let labels = ["x min=", "x max=", "y min=", "y max="];
        let presets = [
            s.t("grapher.auto"),
            s.t("grapher.standard"),
            s.t("grapher.trig"),
        ];
        let (mut preset, mut edited, mut back, mut confirm) = (None, None, false, false);
        let (fields, refused) = (&self.fields, self.refused);
        ui.overlay(Align::End)
            .background(surface)
            .radius(16)
            .padding(14, 12)
            .gap(8)
            .show(|ui| {
                ui.theme.surface = track;
                ui.text(s.t("grapher.window"))
                    .font(Font::SmallStrong)
                    .color(secondary);
                ui.grid(3).gap(6).show(|ui| {
                    for (index, label) in presets.iter().enumerate() {
                        ui.button(label).on_click(|| preset = Some(index));
                    }
                });
                ui.grid(2).gap(6).show(|ui| {
                    for (index, label) in labels.iter().enumerate() {
                        ui.math_field(label, "", &fields[index])
                            .on_change(|text| edited = Some((index, text)));
                    }
                });
                if refused {
                    ui.text(s.t("grapher.window_refused"))
                        .font(Font::Small)
                        .color(RED_500);
                }
                back = ui.take(Key::Back);
                confirm = ui.take(Key::Var) || ui.take(Key::OK) || ui.take(Key::EXE);
            });
        ui.theme.surface = surface;
        if let Some((index, text)) = edited {
            self.fields[index] = text;
            (self.edited[index], self.refused) = (true, false);
        }
        if preset.is_none() && (back || confirm) {
            // The fields round the limits: those that weren't changed stay as they are.
            let Window {
                x_min,
                x_max,
                y_min,
                y_max,
            } = self.window;
            let mut limits = [x_min, x_max, y_min, y_max];
            for (index, limit) in limits.iter_mut().enumerate() {
                if self.edited[index] {
                    *limit = number(&self.fields[index]).unwrap_or(f64::NAN);
                }
            }
            let [x_min, x_max, y_min, y_max] = limits;
            let window = Window::new(x_min, x_max, y_min, y_max);
            if window.is_valid() {
                self.window = window;
            } else if confirm {
                self.refused = true;
                return;
            }
        }
        if let Some(preset) = preset {
            match preset {
                0 => self.auto(functions),
                1 => self.window = standard(),
                _ => {
                    let turn = match angle {
                        Angle::Rad => 2.0 * core::f64::consts::PI,
                        Angle::Deg => 360.0,
                        Angle::Grad => 400.0,
                    };
                    self.window = Window::new(-turn, turn, -1.6, 1.6);
                }
            }
        }
        if back || confirm || preset.is_some() {
            self.menu = Menu::None;
            self.enter(functions);
        }
    }
}
