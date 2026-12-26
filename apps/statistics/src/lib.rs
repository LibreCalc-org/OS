// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod analysis;
mod graphs;
mod saved;

use alloc::{format, string::String, vec::Vec};
use analysis::{Error, Fit, Model, OneVar, TwoVar};
use graphite_plot::CURVES;
use graphite_ui::{Align, Command, Font, Icon, Shape, Ui, color::*, shared, text_size};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, Names, format as show, parse, value_of};
use n0120_hardware::{
    Rect,
    keyboard::{InputMode, Key},
};
use saved::Series;

librecalc_abi::app!(
    "apps.statistics",
    main,
    graphite_ui::app_icon(Icon::ChartScatter, SKY_500)
);

const ROWS: usize = 100;
const INDEX_WIDTH: i16 = 24;
const CELL_WIDTH: i16 = 48;

fn visible() -> usize {
    if graphite_ui::large_text() { 8 } else { 12 }
}

fn row_height() -> i16 {
    if graphite_ui::large_text() { 17 } else { 12 }
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    None,
    DataTools,
    Fill,
    GraphTools,
    Bins,
    Model,
}

#[derive(Clone, Copy, PartialEq)]
enum Graph {
    Histogram,
    Box,
    Scatter,
}

struct Analysis {
    one: Result<OneVar, Error>,
    // A negative N/Y can't be a frequency: the statistics of X then count each value once.
    counted: bool,
    weighted: Vec<(f64, f64)>,
    points: Vec<(f64, f64)>,
    two: Result<TwoVar, Error>,
    fit: Result<Fit, Error>,
}

impl Analysis {
    fn of(rows: &[[f64; 2]], model: Model) -> Self {
        let points = analysis::points(rows);
        let mut one = analysis::one_var(rows);
        let mut weighted = analysis::weighted(rows);
        let counted = !matches!(one, Err(Error::Frequency));
        if !counted {
            let alone: Vec<[f64; 2]> = rows.iter().map(|row| [row[0], f64::NAN]).collect();
            (one, weighted) = (analysis::one_var(&alone), analysis::weighted(&alone));
        }
        let mut fit = analysis::fit(model, &points);
        if matches!(fit, Err(Error::Empty)) && one.is_ok() {
            fit = Err(Error::NoY);
        }
        Analysis {
            one,
            counted,
            weighted: weighted.unwrap_or_default(),
            two: analysis::two_var(&points),
            fit,
            points,
        }
    }
}

struct App {
    series: [Series; 3],
    models: [Model; 3],
    analysis: Vec<Analysis>,
    tabs: graphite_ui::Tabs,
    selected: usize,
    row: usize,
    column: usize,
    top: usize,
    edit: Option<String>,
    invalid: bool,
    full: bool,
    graph: Graph,
    trace: usize,
    bins: [Option<f64>; 2],
    form: [String; 2],
    form_error: Option<&'static str>,
    predict: [String; 2],
    menu: Menu,
}

fn main() -> u32 {
    let (series, models) = saved::load().unwrap_or_default();
    let mut app = App {
        analysis: Vec::new(),
        series,
        models,
        tabs: graphite_ui::Tabs {
            selected: 0,
            active: true,
        },
        selected: 0,
        row: 0,
        column: 0,
        top: 0,
        edit: None,
        invalid: false,
        full: false,
        graph: Graph::Histogram,
        trace: 0,
        bins: [None; 2],
        form: Default::default(),
        form_error: None,
        predict: Default::default(),
        menu: Menu::None,
    };
    app.refresh();
    graphite_ui::run(|ui| app.frame(ui))
}

fn cell_text(value: f64) -> String {
    if value.is_nan() {
        String::new()
    } else {
        show(value, 10)
    }
}

fn angle() -> Angle {
    Angle::from_setting(librecalc_abi::setting(librecalc_abi::setting::ANGLE_UNIT).unwrap_or(0))
}

impl App {
    fn refresh(&mut self) {
        self.analysis = (0..3)
            .map(|s| Analysis::of(&self.series[s], self.models[s]))
            .collect();
    }

    fn changed(&mut self) {
        saved::save(&self.series, &self.models);
        self.refresh();
    }

    fn select(&mut self, series: usize) {
        self.selected = series;
        self.column = series * 2 + self.column % 2;
        self.row = self.row.min(self.last_row(self.column));
        self.trace = 0;
    }

    fn frame(&mut self, ui: &mut Ui) {
        let s = Lang::current();
        if self.menu == Menu::None {
            self.keys(ui);
        }
        ui.status_bar(s.t("apps.statistics"));
        let tabs = s.list("statistics.tabs");
        if ui.tabs(tabs, &mut self.tabs).0.is_some() {
            self.trace = 0;
        }
        match self.tabs.selected {
            0 => self.data(ui, s),
            1 => self.stats(ui, s),
            2 => graphs::screen(self, ui, s),
            _ => self.regression(ui, s),
        }
        self.hints(ui, s);
        self.menus(ui, s);
    }

    fn keys(&mut self, ui: &mut Ui) {
        if !self.tabs.active {
            return;
        }
        let series = self.selected;
        match self.tabs.selected {
            0 => self.data_keys(ui),
            2 => {
                if ui.take(Key::Back) {
                    self.tabs.active = false;
                } else if ui.take(Key::Toolbox) {
                    self.menu = Menu::GraphTools;
                } else if ui.take(Key::Left) {
                    self.trace = self.trace.saturating_sub(1);
                } else if ui.take(Key::Right) {
                    self.trace += 1;
                } else if ui.take(Key::Up) {
                    self.select((series + 2) % 3);
                } else if ui.take(Key::Down) {
                    self.select((series + 1) % 3);
                }
            }
            _ => {
                if ui.take(Key::Back) || ui.focus == 0 && ui.take(Key::Up) {
                    self.tabs.active = false;
                } else if ui.take(Key::Left) {
                    self.select((series + 2) % 3);
                } else if ui.take(Key::Right) {
                    self.select((series + 1) % 3);
                } else if self.tabs.selected == 3 && !ui.held(Key::ShiftOn) && ui.take(Key::Toolbox)
                {
                    self.menu = Menu::Model;
                }
            }
        }
    }

    fn last_row(&self, column: usize) -> usize {
        self.series[column / 2].len().min(ROWS - 1)
    }

    fn is_full(&self) -> bool {
        self.full && self.edit.is_none() && self.row + 1 == ROWS
    }

    fn commit(&mut self) -> bool {
        let Some(text) = self.edit.take() else {
            return true;
        };
        let (rows, side) = (&mut self.series[self.column / 2], self.column % 2);
        if text == cell_text(rows.get(self.row).map_or(f64::NAN, |row| row[side])) {
            return true;
        }
        self.full = self.row + 1 == ROWS;
        if text.trim().is_empty() {
            if analysis::clear_cell(rows, self.row, side) {
                self.changed();
            }
            return true;
        }
        let Some(value) = value_of(&text, angle()) else {
            (self.edit, self.invalid) = (Some(text), true);
            return false;
        };
        if self.row < rows.len() {
            rows[self.row][side] = value;
        } else if rows.len() < ROWS {
            let mut row = [f64::NAN; 2];
            row[side] = value;
            rows.push(row);
        }
        self.changed();
        true
    }

    fn data_keys(&mut self, ui: &mut Ui) {
        let (series, side) = (self.column / 2, self.column % 2);
        let current = self.series[series]
            .get(self.row)
            .map_or(f64::NAN, |row| row[side]);
        if ui.take_copy() {
            shared::copy(self.edit.as_deref().unwrap_or(&cell_text(current)));
        } else if let Some(pasted) = ui.take_paste() {
            self.edit.get_or_insert_default().push_str(&pasted);
        } else if ui.take(Key::Back) {
            match self.edit.take() {
                Some(_) => self.invalid = false,
                None => self.tabs.active = false,
            }
        } else if ui.take(Key::OK) || ui.take(Key::EXE) && !self.is_full() {
            if self.edit.is_none() {
                self.edit = Some(cell_text(current));
            } else if self.commit() {
                self.invalid = false;
                self.row = (self.row + 1).min(self.last_row(self.column));
            }
        } else if ui.take(Key::Toolbox) {
            if self.commit() {
                (self.menu, self.invalid) = (Menu::DataTools, false);
            }
        } else if ui.take(Key::Backspace) {
            let text = self.edit.get_or_insert_with(|| cell_text(current));
            if ui.held(Key::ShiftOn) {
                text.clear();
            } else {
                let functions = [
                    "arcsin(", "arccos(", "arctan(", "sin(", "cos(", "tan(", "ln(", "log(", "exp(",
                    "root(", "10^",
                ];
                match functions.iter().find(|f| text.ends_with(*f)) {
                    Some(f) => text.truncate(text.len() - f.len()),
                    None => _ = text.pop(),
                }
            }
            self.invalid = false;
        } else if let Some(arrow) = [Key::Up, Key::Down, Key::Left, Key::Right]
            .into_iter()
            .find(|&key| ui.take(key))
        {
            if !self.commit() {
                return;
            }
            self.invalid = false;
            self.full &= matches!(arrow, Key::Down);
            match arrow {
                Key::Up if self.row == 0 => self.tabs.active = false,
                Key::Up => self.row -= 1,
                Key::Down => self.row = (self.row + 1).min(self.last_row(self.column)),
                Key::Left => self.column = self.column.saturating_sub(1),
                _ => self.column = (self.column + 1).min(5),
            }
            self.row = self.row.min(self.last_row(self.column));
            self.selected = self.column / 2;
        } else {
            // Typing goes on in the next row, and the last one has none: it would be overwritten.
            while let Some(typed) = ui.typed(InputMode::Math).filter(|_| !self.is_full()) {
                self.edit.get_or_insert_default().push_str(typed);
                self.invalid = false;
            }
        }
    }

    fn data(&mut self, ui: &mut Ui, s: Lang) {
        let theme = ui.theme;
        if self.row < self.top {
            self.top = self.row;
        } else if self.row >= self.top + visible() {
            self.top = self.row + 1 - visible();
        }
        let mut commands = Vec::new();
        let width = INDEX_WIDTH + 6 * CELL_WIDTH;
        let fill = |commands: &mut Vec<Command>, rect: Rect, color: u16, alpha: u8| {
            commands.push(Command {
                rect,
                clip: rect,
                color,
                shape: Shape::Fill { radius: 0, alpha },
            });
        };
        let text = |commands: &mut Vec<Command>,
                    text: &str,
                    x: i16,
                    y: i16,
                    w: i16,
                    color: u16,
                    font: Font| {
            let larger = graphite_ui::large_text()
                && text_size(text, Font::TitleStrong).width <= w - 4;
            let font = if larger { Font::TitleStrong } else { font };
            let size = text_size(text, font);
            let rect = Rect {
                x: x + w - size.width - 3,
                y,
                width: size.width,
                height: size.height,
            };
            let clip = Rect {
                x,
                y,
                width: w,
                height: row_height() + 2,
            };
            commands.push(Command {
                rect,
                clip,
                color,
                shape: Shape::Text(text.into(), font),
            });
        };
        fill(
            &mut commands,
            Rect {
                x: 0,
                y: 0,
                width,
                height: row_height() + 2,
            },
            theme.surface,
            255,
        );
        let second = s.t("statistics.second");
        for column in 0..6 {
            let x = INDEX_WIDTH + column as i16 * CELL_WIDTH;
            let label = if column % 2 == 0 {
                format!("X{}", column / 2 + 1)
            } else {
                format!("{second}{}", column / 2 + 1)
            };
            text(
                &mut commands,
                &label,
                x,
                0,
                CELL_WIDTH,
                CURVES[column / 2],
                Font::SmallStrong,
            );
            if column % 2 == 0 {
                fill(
                    &mut commands,
                    Rect {
                        x,
                        y: 0,
                        width: 1,
                        height: row_height() * (visible() as i16 + 1) + 2,
                    },
                    theme.track,
                    255,
                );
            }
        }
        for line in 0..visible() {
            let row = self.top + line;
            let y = (line as i16 + 1) * row_height() + 2;
            text(
                &mut commands,
                &format!("{}", row + 1),
                0,
                y,
                INDEX_WIDTH,
                theme.secondary,
                Font::Small,
            );
            for column in 0..6 {
                let x = INDEX_WIDTH + column as i16 * CELL_WIDTH;
                let cursor = row == self.row && column == self.column;
                if cursor {
                    let rect = Rect {
                        x: x + 1,
                        y,
                        width: CELL_WIDTH - 1,
                        height: row_height(),
                    };
                    fill(
                        &mut commands,
                        rect,
                        theme.focus,
                        theme.focus_alpha.saturating_mul(2),
                    );
                }
                let value = self.series[column / 2]
                    .get(row)
                    .map_or(f64::NAN, |r| r[column % 2]);
                let (shown, color) = match &self.edit {
                    Some(typed) if cursor => (typed.clone(), theme.accent),
                    _ => (
                        fitted(value),
                        if cursor { theme.focus_text } else { theme.text },
                    ),
                };
                text(&mut commands, &shown, x, y, CELL_WIDTH, color, Font::Small);
            }
        }
        ui.row()
            .padding(2, 2)
            .show(|ui| _ = ui.shapes(width, row_height() * (visible() as i16 + 1) + 4, commands));
        ui.spacer();
        if let Some(typed) = &self.edit {
            let name = if self.column % 2 == 0 { "X" } else { second };
            let label = format!("{name}{}[{}] =", self.column / 2 + 1, self.row + 1);
            let (accent, secondary) = (theme.accent, theme.secondary);
            ui.row()
                .padding(12, 4)
                .gap(6)
                .align(Align::Center)
                .show(|ui| {
                    ui.text(&label).font(Font::Small).color(secondary);
                    ui.text(typed).font(Font::SmallStrong);
                    ui.column().width(1).height(13).background(accent);
                    ui.spacer();
                    if self.invalid {
                        ui.text(s.t("statistics.invalid"))
                            .font(Font::SmallStrong)
                            .color(RED_500);
                    }
                });
        } else if self.is_full() {
            let secondary = theme.secondary;
            ui.row().padding(12, 4).show(|ui| {
                ui.text(s.t("statistics.full"))
                    .font(Font::Small)
                    .color(secondary);
            });
        }
    }

    fn series_header(&self, ui: &mut Ui, s: Lang) {
        let color = CURVES[self.selected];
        let label = format!("« {} {} »", s.t("statistics.series"), self.selected + 1);
        ui.row().padding(14, 2).align(Align::Center).show(|ui| {
            ui.text(&label).font(Font::SmallStrong).color(color);
        });
    }

    fn stats(&mut self, ui: &mut Ui, s: Lang) {
        self.series_header(ui, s);
        let analysis = &self.analysis[self.selected];
        let one = match analysis.one {
            Ok(one) => one,
            Err(error) => return message(ui, s, error),
        };
        let counted = analysis.counted;
        let mut rows: Vec<(&str, f64)> = s
            .list("statistics.one_var")
            .iter()
            .copied()
            .zip([
                one.count,
                one.mean,
                one.sum,
                one.squares,
                one.sigma,
                one.sample,
                one.variance,
                one.min,
                one.q1,
                one.median,
                one.q3,
                one.max,
                one.max - one.min,
                one.q3 - one.q1,
            ])
            .collect();
        if let Ok(two) = analysis.two {
            let values = [two.covariance, two.r, two.r * two.r];
            rows.extend(s.list("statistics.two_var").iter().copied().zip(values));
        }
        ui.column()
            .scroll()
            .grow(1)
            .padding(8, 0)
            .gap(1)
            .show(|ui| {
                if !counted {
                    let secondary = ui.theme.secondary;
                    ui.row().padding(8, 2).show(|ui| {
                        ui.text(s.list("statistics.errors")[Error::Frequency as usize])
                            .font(Font::Small)
                            .color(secondary);
                    });
                }
                for (label, value) in rows {
                    value_row(ui, label, value);
                }
            });
    }

    fn regression(&mut self, ui: &mut Ui, s: Lang) {
        self.series_header(ui, s);
        let model = self.models[self.selected];
        let index = Model::ALL.iter().position(|&m| m == model).unwrap_or(0);
        let mut open = false;
        let mut predict = self.predict.clone();
        let fit = &self.analysis[self.selected].fit;
        ui.column()
            .scroll()
            .grow(1)
            .padding(8, 0)
            .gap(2)
            .show(|ui| {
                let name = format!(
                    "{}  {}",
                    s.list("statistics.models")[index],
                    model.equation()
                );
                ui.row()
                    .focusable()
                    .radius(6)
                    .padding(8, 3)
                    .gap(6)
                    .align(Align::Center)
                    .show(|ui| {
                        ui.text(s.t("statistics.model")).font(Font::Small);
                        ui.spacer();
                        ui.text(&name).font(Font::SmallStrong);
                    })
                    .on_click(|| open = true);
                let fit = match fit {
                    Ok(fit) => fit,
                    Err(error) => return message(ui, s, *error),
                };
                for (index, letter) in ["a", "b", "c", "d", "e"].iter().enumerate() {
                    let Some(&value) = fit.coefficients.get(index) else {
                        break;
                    };
                    match fit.huge().filter(|_| index == 0) {
                        Some((digits, power)) => {
                            let text = format!("{}E{power}", show(digits, 6));
                            text_row(ui, letter, &text);
                        }
                        None => value_row(ui, letter, value),
                    }
                }
                if let Some(r) = fit.r {
                    value_row(ui, "r", r);
                }
                value_row(ui, if fit.r.is_some() { "r²" } else { "R²" }, fit.r2);
                let fields = if fit.invertible() { 2 } else { 1 };
                for (field, (name, other)) in [("x", "y"), ("y", "x")]
                    .into_iter()
                    .enumerate()
                    .take(fields)
                {
                    let label = format!("{} {name} =", s.t("statistics.predict"));
                    let result = value_of(&predict[field], angle()).and_then(|v| match field {
                        0 => Some(fit.eval(v)).filter(|y| y.is_finite()),
                        _ => fit.inverse(v),
                    });
                    let result = result.map_or(String::new(), |value| {
                        format!("{other} = {}", show(value, 6))
                    });
                    let accent = ui.theme.accent;
                    ui.row().gap(8).align(Align::Center).show(|ui| {
                        ui.column().grow(1).show(|ui| {
                            ui.math_field(&label, "", &predict[field])
                                .on_change(|text| predict[field] = text);
                        });
                        ui.text(&result).font(Font::SmallStrong).color(accent);
                    });
                }
            });
        self.predict = predict;
        if open {
            self.menu = Menu::Model;
        }
    }

    fn hints(&self, ui: &mut Ui, s: Lang) {
        if self.tabs.selected == 0 && (self.edit.is_some() || self.is_full()) {
            return;
        }
        let t = |key| s.t(key);
        let hints: &[(&str, &str)] = match (!self.tabs.active, self.tabs.selected) {
            (true, _) => &[
                ("OK", t("statistics.hint_open")),
                ("Back", t("statistics.hint_quit")),
            ],
            (_, 0) => &[
                ("EXE", t("statistics.hint_enter")),
                ("Toolbox", t("statistics.hint_tools")),
                ("Back", t("statistics.hint_tabs")),
            ],
            (_, 1) => &[
                ("« »", t("statistics.series")),
                ("Back", t("statistics.hint_tabs")),
            ],
            (_, 2) => &[
                ("« »", t("statistics.hint_trace")),
                ("Toolbox", t("statistics.hint_graph")),
                ("Back", t("statistics.hint_tabs")),
            ],
            _ => &[
                ("« »", t("statistics.series")),
                ("Toolbox", t("statistics.model")),
                ("Back", t("statistics.hint_tabs")),
            ],
        };
        ui.hints(hints);
    }

    fn menus(&mut self, ui: &mut Ui, s: Lang) {
        match self.menu {
            Menu::None => {}
            Menu::DataTools => {
                if let Some(picked) = picker(
                    ui,
                    s.t("statistics.tools_title"),
                    s.list("statistics.tools"),
                ) {
                    self.menu = Menu::None;
                    let rows = &mut self.series[self.column / 2];
                    match picked {
                        Some(0) => rows.clear(),
                        Some(1) => rows.sort_by(|a, b| a[0].total_cmp(&b[0])),
                        Some(_) => {
                            let count = if rows.is_empty() { 10 } else { rows.len() };
                            self.form = [String::new(), format!("{count}")];
                            (self.menu, self.form_error) = (Menu::Fill, None);
                            // Forms open from screens with nothing focusable: their first field is 0.
                            ui.set_focus(0);
                        }
                        None => {}
                    }
                    if matches!(picked, Some(0 | 1)) {
                        self.row = 0;
                        self.changed();
                    }
                }
            }
            Menu::GraphTools => {
                if let Some(picked) = picker(
                    ui,
                    s.t("statistics.graph_title"),
                    s.list("statistics.graphs"),
                ) {
                    self.menu = Menu::None;
                    match picked {
                        Some(3) => {
                            let [start, width] = graphs::bins(self);
                            let start = self.bins[0].unwrap_or(start);
                            self.form = [show(start, 14), show(width, 14)];
                            (self.menu, self.form_error) = (Menu::Bins, None);
                            ui.set_focus(0);
                        }
                        Some(index) => {
                            self.graph = [Graph::Histogram, Graph::Box, Graph::Scatter][index];
                            self.trace = 0;
                        }
                        None => {}
                    }
                }
            }
            Menu::Model => {
                let models = s.list("statistics.models");
                if let Some(picked) = picker(ui, s.t("statistics.model"), models) {
                    self.menu = Menu::None;
                    if let Some(index) = picked {
                        self.models[self.selected] = Model::ALL[index];
                        self.changed();
                    }
                }
            }
            Menu::Fill => {
                let side = if self.column % 2 == 0 {
                    "X"
                } else {
                    s.t("statistics.second")
                };
                let title = format!("{} {side}{}", s.t("statistics.fill"), self.column / 2 + 1);
                let labels = [s.t("statistics.formula"), s.t("statistics.rows")];
                if let Some(confirmed) = self.form(ui, s, &title, labels) {
                    if !confirmed || self.fill() {
                        self.menu = Menu::None;
                    }
                }
            }
            Menu::Bins => {
                let labels = [s.t("statistics.bin_start"), s.t("statistics.bin_width")];
                if let Some(confirmed) = self.form(ui, s, s.list("statistics.graphs")[3], labels) {
                    let start = value_of(&self.form[0], angle());
                    let width = value_of(&self.form[1], angle()).filter(|&w| w > 0.0);
                    let too_many = |&width: &f64| {
                        let one = self.analysis[self.selected].one;
                        one.is_ok_and(|one| !graphs::fits(one.min, one.max, width))
                    };
                    if !confirmed {
                        self.menu = Menu::None;
                    } else if width.filter(too_many).is_some() {
                        self.form_error = Some(s.list("statistics.errors")[Error::Bins as usize]);
                    } else if width.is_some() && (start.is_some() || self.form[0].trim().is_empty())
                    {
                        (self.bins, self.menu) = ([start, width], Menu::None);
                    } else if self.form[1].trim().is_empty() {
                        (self.bins, self.menu) = ([None; 2], Menu::None);
                    } else {
                        self.form_error = Some(s.t("statistics.invalid"));
                    }
                }
            }
        }
    }

    fn form(&mut self, ui: &mut Ui, s: Lang, title: &str, labels: [&str; 2]) -> Option<bool> {
        let (surface, track, secondary) = (ui.theme.surface, ui.theme.track, ui.theme.secondary);
        let mut answer = None;
        let error = self.form_error;
        let form = &mut self.form;
        ui.overlay(Align::Center)
            .width(280)
            .background(surface)
            .radius(14)
            .padding(12, 10)
            .gap(6)
            .show(|ui| {
                ui.theme.surface = track;
                if ui.take(Key::EXE) || ui.take(Key::OK) {
                    answer = Some(true);
                } else if ui.take(Key::Back) {
                    answer = Some(false);
                }
                ui.text(title).font(Font::TitleStrong);
                for (field, label) in labels.into_iter().enumerate() {
                    ui.math_field(label, "", &form[field])
                        .on_change(|text| form[field] = text);
                }
                let (note, color) = match error {
                    Some(error) => (error, RED_500),
                    None => (s.t("statistics.form_hint"), secondary),
                };
                ui.text(note).font(Font::Small).color(color);
            });
        ui.theme.surface = surface;
        if answer == Some(true) {
            self.form_error = None;
        }
        answer
    }

    fn fill(&mut self) -> bool {
        let constant =
            |name: &str| shared::variable(name).and_then(|text| value_of(&text, angle()));
        let names = Names {
            variables: &["n", "x"],
            functions: &[],
            constant: Some(&constant),
        };
        let count = value_of(&self.form[1], angle()).filter(|&c| (1.0..=ROWS as f64).contains(&c));
        let (Ok(expr), Some(count)) = (parse(&self.form[0], &names, angle()), count) else {
            self.form_error = Some(Lang::current().t("statistics.invalid"));
            return false;
        };
        let (rows, side) = (&mut self.series[self.column / 2], self.column % 2);
        for index in 0..count as usize {
            let x = rows.get(index).map_or(f64::NAN, |row| row[0]);
            let value = expr.eval(&[index as f64 + 1.0, x]);
            let value = if value.is_finite() { value } else { f64::NAN };
            match rows.get_mut(index) {
                Some(row) => row[side] = value,
                None => {
                    let mut row = [f64::NAN; 2];
                    row[side] = value;
                    rows.push(row);
                }
            }
        }
        rows.retain(|row| row.iter().any(|v| v.is_finite()));
        self.changed();
        true
    }
}

fn fitted(value: f64) -> String {
    if value.is_nan() {
        return String::new();
    }
    (1..=6)
        .rev()
        .map(|digits| show(value, digits))
        .find(|text| text_size(text, Font::Small).width <= CELL_WIDTH - 4)
        .unwrap_or_else(|| show(value, 1))
}

fn value_row(ui: &mut Ui, label: &str, value: f64) {
    text_row(ui, label, &show(value, 6));
}

fn text_row(ui: &mut Ui, label: &str, text: &str) {
    let response = ui
        .row()
        .focusable()
        .radius(6)
        .padding(8, 2)
        .gap(6)
        .align(Align::Center)
        .show(|ui| {
            ui.text(label).font(Font::Small);
            ui.spacer();
            ui.text(text).font(Font::SmallStrong);
        });
    if response.focused && ui.take_copy() {
        shared::copy(text);
    }
}

fn message(ui: &mut Ui, s: Lang, error: Error) {
    let secondary = ui.theme.secondary;
    let text = s.list("statistics.errors")[error as usize];
    ui.row().padding(16, 10).show(|ui| {
        ui.icon(Icon::TriangleAlert).size(16).color(AMBER_600);
        ui.column().width(6);
        ui.text(text).font(Font::Small).color(secondary);
    });
    ui.spacer();
}

fn picker(ui: &mut Ui, title: &str, items: &[&str]) -> Option<Option<usize>> {
    let (surface, track, secondary) = (ui.theme.surface, ui.theme.track, ui.theme.secondary);
    let mut picked = None;
    ui.overlay(Align::Center)
        .width(240)
        .background(surface)
        .radius(14)
        .padding(10, 8)
        .gap(4)
        .show(|ui| {
            ui.theme.surface = track;
            ui.text(title).font(Font::SmallStrong).color(secondary);
            let height = (items.len() as i16 * 24).min(168);
            ui.column().height(height).scroll().gap(2).show(|ui| {
                for (index, item) in items.iter().enumerate() {
                    ui.row()
                        .focusable()
                        .radius(6)
                        .padding(8, 3)
                        .show(|ui| _ = ui.text(item))
                        .on_click(|| picked = Some(Some(index)));
                }
            });
            if ui.take(Key::Back) || ui.take(Key::Toolbox) {
                picked = Some(None);
            }
        });
    ui.theme.surface = surface;
    picked
}
