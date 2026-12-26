// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

extern crate alloc;

mod engine;
mod saved;

use alloc::{format, string::String, vec::Vec};
use engine::{Kind, MAX_TERMS, NAMES, Sequences};
use graphite_plot::{CURVES, Plot, Window};
use graphite_ui::{Align, Font, Icon, Ui, color::*, text_size};
use librecalc_i18n::Lang;
use librecalc_numeric::{Error, format as show, value_of};
use n0120_hardware::keyboard::Key;
use saved::Saved;

librecalc_abi::app!(
    "apps.sequences",
    main,
    graphite_ui::app_icon(Icon::ListOrdered, VIOLET_500)
);

const COLORS: [u16; 3] = [CURVES[0], CURVES[1], CURVES[2]];
const GRAPH_HEIGHT: i16 = 158;
const TABLE_ROWS: i64 = 6;
const DEFAULT_END: i64 = 30;
/// Terms plotted per sequence at most, so the graph stays a few hundred commands.
const MAX_PLOTTED: i64 = 300;
const INSERTS: [&str; 7] = ["u(n)", "v(n)", "w(n)", "u(n+1)", "v(n+1)", "w(n+1)", "n"];

enum Dialog {
    None,
    Insert,
    Sum {
        sequence: usize,
        from: String,
        to: String,
    },
    End(String, bool),
}

enum Focused {
    Choice,
    Expression,
    Term,
}

struct App {
    sequences: Sequences,
    tabs: graphite_ui::Tabs,
    dirty: bool,
    focus: usize,
    end: i64,
    row: i64,
    top: i64,
    trace: (usize, i64),
    window: Option<Window>,
    dialog: Dialog,
}

fn main() -> u32 {
    let Saved { definitions, end } = saved::load().unwrap_or(Saved {
        definitions: Default::default(),
        end: DEFAULT_END,
    });
    let mut app = App {
        sequences: Sequences::new(definitions),
        tabs: graphite_ui::Tabs::default(),
        dirty: false,
        focus: 0,
        end,
        row: i64::MIN,
        top: i64::MIN,
        trace: (0, i64::MIN),
        window: None,
        dialog: Dialog::None,
    };
    graphite_ui::run(|ui| app.frame(ui))
}

fn message(s: Lang, error: &Error) -> String {
    match error {
        Error::Empty => s.t("sequences.missing").into(),
        Error::Syntax => s.t("sequences.syntax").into(),
        Error::Unknown(name) => s.t("sequences.unknown").replace("{name}", name),
        Error::TooComplex => s.t("sequences.complex").into(),
    }
}

fn fit(value: f64, width: i16, font: Font) -> String {
    let mut text = show(value, 1);
    for digits in (1..=9).rev() {
        let candidate = show(value, digits);
        if text_size(&candidate, font).width <= width {
            text = candidate;
            break;
        }
    }
    text
}

fn index_of(text: &str) -> Option<i64> {
    let value = value_of(text, engine::angle())?;
    (value.is_finite() && libm::fabs(value - libm::round(value)) < 1e-9 && libm::fabs(value) < 1e9)
        .then(|| libm::round(value) as i64)
}

impl App {
    fn frame(&mut self, ui: &mut Ui) {
        let s = Lang::current();
        let open = !matches!(self.dialog, Dialog::None);
        let back = !open && ui.pressed(Key::Back);
        // Saved when the user moves on from what they typed, and before HOME closes the app.
        if self.dirty && (ui.leaving() || back || ui.focus != self.focus) {
            self.save();
        }
        self.focus = ui.focus;
        let inside = self.tabs.active;
        let (left, right) = if inside && !open {
            (ui.take(Key::Left), ui.take(Key::Right))
        } else {
            (false, false)
        };
        let up = inside
            && !open
            && match self.tabs.selected {
                0 => false,
                1 => self.first().is_some_and(|first| self.row > first),
                _ => true,
            }
            && ui.take(Key::Up);

        ui.status_bar(s.t("apps.sequences"));
        let labels = [
            s.t("sequences.list"),
            s.t("sequences.table"),
            s.t("sequences.graph"),
        ];
        ui.tabs(&labels, &mut self.tabs);
        let inside = self.tabs.active;

        match self.tabs.selected {
            0 => {
                let focused = self.list(ui, s, left, right);
                let hints: &[(&str, &str)] = if !inside {
                    &[
                        ("< >", s.t("sequences.switch")),
                        ("OK", s.t("sequences.open")),
                        ("Back", s.t("sequences.quit")),
                    ]
                } else {
                    match focused {
                        Focused::Expression => &[
                            ("x,n,t", "n"),
                            ("Toolbox", s.t("sequences.insert")),
                            ("Back", s.t("sequences.tabs")),
                        ],
                        Focused::Term => &[("Back", s.t("sequences.tabs"))],
                        Focused::Choice => &[
                            ("< >", s.t("sequences.change")),
                            ("Back", s.t("sequences.tabs")),
                        ],
                    }
                };
                ui.hints(hints);
            }
            1 => {
                self.table(ui, s, up);
                if self.tabs.active {
                    ui.hints(&[
                        ("^ v", s.t("sequences.scroll")),
                        ("Back", s.t("sequences.tabs")),
                    ]);
                } else {
                    ui.hints(&[
                        ("< >", s.t("sequences.switch")),
                        ("OK", s.t("sequences.open")),
                        ("Back", s.t("sequences.quit")),
                    ]);
                }
            }
            _ => self.graph(ui, s, left, right, up),
        }
        self.dialogs(ui, s);
    }

    fn save(&mut self) {
        self.dirty = false;
        saved::save(&Saved {
            definitions: self.sequences.definitions.clone(),
            end: self.end,
        });
    }

    fn changed(&mut self) {
        self.sequences.compile();
        self.dirty = true;
        self.window = None;
    }

    fn list(&mut self, ui: &mut Ui, s: Lang, left: bool, right: bool) -> Focused {
        let (secondary, focus) = (ui.theme.secondary, ui.focus);
        let kinds = s.list("sequences.kinds");
        let (mut changed, mut focused, mut dialog) = (false, Focused::Choice, None);
        let mut index = usize::from(!self.tabs.active);
        let sequences = &mut self.sequences;
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(6)
            .show(|ui| {
                for q in 0..3 {
                    let name = NAMES[q];
                    let errors = sequences.errors[q].clone();
                    let definition = &mut sequences.definitions[q];
                    let order = definition.kind.order();
                    ui.row()
                        .padding(4, 0)
                        .gap(8)
                        .align(Align::Center)
                        .show(|ui| {
                            ui.text(name).font(Font::TitleStrong).color(COLORS[q]);
                            let form = [
                                "u(n) = f(n)",
                                "u(n+1) = f(u(n), n)",
                                "u(n+2) = f(u(n+1), u(n), n)",
                            ];
                            ui.text(&form[order].replace('u', name))
                                .font(Font::Small)
                                .color(secondary);
                        });

                    let type_row =
                        ui.list_row(Icon::ListOrdered, s.t("sequences.type"), kinds[order]);
                    let step = usize::from(type_row.clicked || type_row.focused && right)
                        + 2 * usize::from(type_row.focused && left);
                    if step != 0 {
                        definition.kind = Kind::ALL[(order + step) % 3];
                        changed = true;
                    }
                    index += 1;

                    if focus == index {
                        focused = Focused::Expression;
                        if !ui.held(Key::ShiftOn) && ui.take(Key::XNT) {
                            ui.insert("n");
                        } else if !ui.held(Key::ShiftOn) && ui.take(Key::Toolbox) {
                            dialog = Some(Dialog::Insert);
                        }
                    }
                    let label = format!("{name}({})=", ["n", "n+1", "n+2"][order]);
                    ui.math_field(&label, s.t("sequences.expression"), &definition.expr)
                        .on_change(|text| {
                            definition.expr = text;
                            changed = true;
                        });
                    index += 1;
                    let problem = |ui: &mut Ui, error: &Option<Error>| {
                        if let Some(error) = error {
                            ui.text(&message(s, error)).font(Font::Small).color(RED_500);
                        }
                    };
                    problem(ui, &errors[0]);
                    if sequences.circular[q] {
                        ui.text(s.t("sequences.circular"))
                            .font(Font::Small)
                            .color(RED_500);
                    }

                    for term in 0..order {
                        let label = format!("{name}({})=", definition.start + term as i64);
                        ui.math_field(&label, s.t("sequences.initial"), &definition.initial[term])
                            .on_change(|text| {
                                definition.initial[term] = text;
                                changed = true;
                            });
                        if focus == index {
                            focused = Focused::Term;
                        }
                        index += 1;
                        problem(ui, &errors[1 + term]);
                    }

                    let start = definition.start;
                    let start_row =
                        ui.list_row(Icon::Ruler, s.t("sequences.start"), &format!("{start}"));
                    let next = match () {
                        _ if start_row.clicked => i64::from(start == 0),
                        _ if start_row.focused && right => start + 1,
                        _ if start_row.focused && left => start - 1,
                        _ => start,
                    };
                    if next != start {
                        definition.start = next.clamp(-99, 999);
                        changed = true;
                    }
                    index += 1;
                }
                ui.divider();
                if ui.list_row(Icon::Sigma, s.t("sequences.sum"), "").clicked {
                    let sequence = sequences.defined().next().unwrap_or(0);
                    let start = sequences.start(sequence);
                    dialog = Some(Dialog::Sum {
                        sequence,
                        from: format!("{start}"),
                        to: format!("{}", start + 9),
                    });
                }
            });
        if changed {
            self.changed();
        }
        if let Some(dialog) = dialog {
            self.dialog = dialog;
        }
        focused
    }

    fn none(ui: &mut Ui, s: Lang) {
        let secondary = ui.theme.secondary;
        ui.column().grow(1).align(Align::Center).show(|ui| {
            ui.spacer();
            ui.text(s.t("sequences.none")).color(secondary);
            ui.spacer();
        });
    }

    fn first(&self) -> Option<i64> {
        self.sequences
            .defined()
            .map(|q| self.sequences.start(q))
            .min()
    }

    fn table(&mut self, ui: &mut Ui, s: Lang, up: bool) {
        let defined: Vec<usize> = self.sequences.defined().collect();
        let Some(first) = self.first() else {
            return Self::none(ui, s);
        };
        if self.tabs.active {
            if up {
                self.row -= 1;
            } else if ui.take(Key::Down) {
                self.row += 1;
            }
        }
        self.row = self.row.clamp(first, first + MAX_TERMS - 1);
        self.top = self
            .top
            .clamp(self.row - TABLE_ROWS + 1, self.row)
            .max(first);

        let theme = ui.theme;
        let index_width = 56;
        let width = (300 - index_width) / defined.len() as i16;
        let cell = |ui: &mut Ui, text: &str, width: i16, font: Font, color: u16| {
            ui.row().width(width).padding(6, 0).show(|ui| {
                ui.text(text).font(font).color(color);
            });
        };
        ui.column().grow(1).padding(10, 2).gap(2).show(|ui| {
            ui.row().height(20).align(Align::Center).show(|ui| {
                cell(ui, "n", index_width, Font::SmallStrong, theme.secondary);
                for &q in &defined {
                    cell(
                        ui,
                        &format!("{}(n)", NAMES[q]),
                        width,
                        Font::SmallStrong,
                        COLORS[q],
                    );
                }
            });
            for n in self.top..self.top + TABLE_ROWS {
                let mut line = ui.row().height(20).radius(6).align(Align::Center);
                if self.tabs.active && n == self.row {
                    line = line.background(theme.track);
                } else if n % 2 == 0 {
                    line = line.background(theme.surface);
                }
                let sequences = &mut self.sequences;
                line.show(|ui| {
                    cell(
                        ui,
                        &format!("{n}"),
                        index_width,
                        Font::SmallStrong,
                        theme.secondary,
                    );
                    for &q in &defined {
                        let value = fit(sequences.term(q, n), width - 12, Font::Body);
                        cell(ui, &value, width, Font::Body, theme.text);
                    }
                });
            }
        });
    }

    fn graph(&mut self, ui: &mut Ui, s: Lang, left: bool, right: bool, up: bool) {
        let defined: Vec<usize> = self.sequences.defined().collect();
        if defined.is_empty() {
            Self::none(ui, s);
            return if self.tabs.active {
                ui.hints(&[("Back", s.t("sequences.tabs"))]);
            } else {
                ui.hints(&[
                    ("< >", s.t("sequences.switch")),
                    ("Back", s.t("sequences.quit")),
                ]);
            };
        }
        let (mut q, mut n) = self.trace;
        let mut at = defined.iter().position(|&d| d == q).unwrap_or(0);
        if self.tabs.active {
            n += i64::from(right) - i64::from(left);
            if ui.take(Key::Down) {
                at = (at + 1) % defined.len();
            } else if up {
                at = (at + defined.len() - 1) % defined.len();
            } else if ui.take(Key::OK) || ui.take(Key::EXE) {
                self.dialog = Dialog::End(format!("{}", self.end), false);
            }
        }
        q = defined[at];
        let last = |sequences: &Sequences, q: usize, end: i64| {
            let start = sequences.start(q);
            if end > start {
                end.min(start + MAX_TERMS - 1)
            } else {
                start + DEFAULT_END
            }
        };
        n = n.clamp(self.sequences.start(q), last(&self.sequences, q, self.end));
        self.trace = (q, n);
        let value = self.sequences.term(q, n);

        let mut points = Vec::new();
        for &d in &defined {
            let (from, to) = (self.sequences.start(d), last(&self.sequences, d, self.end));
            // An odd step, or an alternating sequence would show only one of its halves.
            let step = (to - from - 1) / MAX_PLOTTED;
            let step = if step == 0 { 1 } else { (step + 1) | 1 };
            for k in (from..=to).step_by(step as usize) {
                let y = self.sequences.term(d, k);
                if y.is_finite() {
                    points.push((d, k as f64, y));
                }
            }
        }
        let mut window = *self.window.get_or_insert_with(|| {
            let mut window = Window::default();
            window.fit(points.iter().map(|p| (p.1, p.2)));
            window
        });
        if self.tabs.active {
            let (x, y) = if value.is_finite() {
                (n as f64, value)
            } else {
                (
                    0.5 * (window.x_min + window.x_max),
                    0.5 * (window.y_min + window.y_max),
                )
            };
            if ui.take(Key::Plus) {
                window.zoom(1.0 / 1.5, x, y);
            } else if ui.take(Key::Minus) {
                window.zoom(1.5, x, y);
            }
            let (x, width) = (n as f64, window.x_max - window.x_min);
            if x < window.x_min || x > window.x_max {
                window.pan((x - 0.5 * (window.x_min + window.x_max)) / width, 0.0);
            }
            let height = window.y_max - window.y_min;
            if value.is_finite() && (value < window.y_min || value > window.y_max) {
                window.pan(0.0, (value - 0.5 * (window.y_min + window.y_max)) / height);
            }
            self.window = Some(window);
        }

        let theme = ui.theme;
        let mut plot = Plot::new(320, GRAPH_HEIGHT, window, &theme);
        let mut previous = None;
        for &(d, x, y) in &points {
            // One dot per pixel: dense terms stay a few hundred commands.
            let (column, row) = plot.pixel(x, y);
            let pixel = Some((d, libm::round(column) as i32, libm::round(row) as i32));
            if pixel != previous {
                plot.dot(COLORS[d], x, y, 2);
                previous = pixel;
            }
        }
        if self.tabs.active && value.is_finite() {
            plot.cursor(COLORS[q], n as f64, value);
        }
        ui.shapes(320, GRAPH_HEIGHT, plot.finish());

        ui.row()
            .padding(12, 0)
            .gap(4)
            .align(Align::Center)
            .show(|ui| {
                let text = format!("{}({n}) = {}", NAMES[q], fit(value, 120, Font::BodyStrong));
                ui.text(&text).font(Font::BodyStrong).color(COLORS[q]);
                ui.spacer();
                let hints: &[(&str, &str)] = if self.tabs.active {
                    &[
                        ("+ -", s.t("sequences.zoom")),
                        ("OK", s.t("sequences.last")),
                    ]
                } else {
                    &[("OK", s.t("sequences.trace"))]
                };
                ui.hints(hints);
            });
    }

    fn dialogs(&mut self, ui: &mut Ui, s: Lang) {
        let (surface, track) = (ui.theme.surface, ui.theme.track);
        let mut close = false;
        let panel = |ui: &mut Ui, width: i16, content: &mut dyn FnMut(&mut Ui)| {
            ui.overlay(Align::Center)
                .width(width)
                .background(surface)
                .radius(16)
                .padding(14, 12)
                .gap(8)
                .show(|ui| {
                    ui.theme.surface = track;
                    content(ui);
                });
            ui.theme.surface = surface;
        };
        match &mut self.dialog {
            Dialog::None => {}
            Dialog::Insert => {
                let mut picked = None;
                panel(ui, 300, &mut |ui| {
                    ui.text(s.t("sequences.insert")).font(Font::TitleStrong);
                    ui.grid(3).gap(6).show(|ui| {
                        for item in INSERTS {
                            ui.button(item).on_click(|| picked = Some(item));
                        }
                    });
                    close = ui.take(Key::Back) || ui.take(Key::Toolbox);
                });
                if let Some(item) = picked {
                    ui.insert(item);
                    close = true;
                }
            }
            Dialog::Sum { sequence, from, to } => {
                let sequences = &mut self.sequences;
                panel(ui, 290, &mut |ui| {
                    ui.text(s.t("sequences.sum")).font(Font::TitleStrong);
                    let defined: Vec<usize> = sequences.defined().collect();
                    if defined.is_empty() {
                        let secondary = ui.theme.secondary;
                        ui.text(s.t("sequences.none")).color(secondary);
                    } else {
                        let row = ui.list_row(
                            Icon::ListOrdered,
                            s.t("sequences.sequence"),
                            NAMES[*sequence],
                        );
                        let at = defined.iter().position(|d| d == sequence).unwrap_or(0);
                        let step = usize::from(row.clicked || row.focused && ui.take(Key::Right))
                            + (defined.len() - 1) * usize::from(row.focused && ui.take(Key::Left));
                        *sequence = defined[(at + step) % defined.len()];
                        let start = sequences.start(*sequence);
                        if step != 0 && index_of(from).is_some_and(|from| from < start) {
                            (*from, *to) = (format!("{start}"), format!("{}", start + 9));
                        }
                        ui.math_field("n1 =", "", from)
                            .on_change(|text| *from = text);
                        ui.math_field("n2 =", "", to).on_change(|text| *to = text);
                        let sum = match (index_of(from), index_of(to)) {
                            (Some(from), Some(to)) => sequences.sum(*sequence, from, to),
                            _ => f64::NAN,
                        };
                        let text = format!(
                            "∑ {}(n) = {}",
                            NAMES[*sequence],
                            fit(sum, 180, Font::BodyStrong)
                        );
                        ui.text(&text)
                            .font(Font::BodyStrong)
                            .color(COLORS[*sequence]);
                    }
                    close = ui.take(Key::Back);
                });
            }
            Dialog::End(text, refused) => {
                let mut apply = false;
                let first = self
                    .sequences
                    .defined()
                    .map(|q| self.sequences.start(q))
                    .min();
                let range = first.unwrap_or(0) + 1..=first.unwrap_or(0) + MAX_TERMS - 1;
                panel(ui, 240, &mut |ui| {
                    ui.text(s.t("sequences.last")).font(Font::TitleStrong);
                    ui.math_field("n =", "", text)
                        .on_change(|next| (*text, *refused) = (next, false));
                    if *refused {
                        let message = s
                            .t("sequences.range")
                            .replace("{from}", &format!("{}", range.start()))
                            .replace("{to}", &format!("{}", range.end()));
                        ui.text(&message).font(Font::Small).color(RED_500);
                    }
                    apply = ui.take(Key::OK) || ui.take(Key::EXE);
                    close = ui.take(Key::Back);
                });
                match index_of(text).filter(|end| range.contains(end)) {
                    Some(end) if apply => {
                        self.end = end;
                        self.window = None;
                        self.dirty = true;
                        close = true;
                    }
                    _ => *refused |= apply,
                }
            }
        }
        if close {
            self.dialog = Dialog::None;
        }
    }
}
