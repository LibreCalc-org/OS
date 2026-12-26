// SPDX-License-Identifier: GPL-3.0-only

use crate::functions::{Functions, NAMES, number};
use alloc::{format, string::String, vec::Vec};
use graphite_plot::CURVES;
use graphite_ui::{Align, Font, Ui, color::RED_500, text_size};
use librecalc_i18n::Lang;
use librecalc_numeric::format as show;
use n0120_hardware::keyboard::Key;

const ROW_HEIGHT: i16 = 18;

fn rows() -> usize {
    if graphite_ui::large_text() { 7 } else { 8 }
}
const COLUMNS: usize = 3;
const CELL: i16 = 80;
const ROOM: i16 = CELL - 10;

pub struct Table {
    pub start_text: String,
    pub step_text: String,
    start: f64,
    step: f64,
    first: i64,
    row: usize,
    shift: usize,
    settings: bool,
}

fn fit(value: f64, digits: i32) -> String {
    (1..=digits.clamp(7, 14) as usize)
        .rev()
        .map(|digits| show(value, digits))
        .find(|text| text_size(text, Font::Small).width <= ROOM)
        .unwrap_or_else(|| show(value, 1))
}

fn power(value: f64) -> i32 {
    libm::floor(libm::log10(libm::fabs(value))) as i32
}

impl Table {
    pub fn new(start_text: String, step_text: String) -> Self {
        let mut table = Table {
            start_text,
            step_text,
            start: 0.0,
            step: 1.0,
            first: 0,
            row: 0,
            shift: 0,
            settings: false,
        };
        table.apply();
        table
    }

    fn typed(&self) -> (Option<f64>, Option<f64>) {
        let start = number(&self.start_text).or(self.start_text.is_empty().then_some(0.0));
        let step = number(&self.step_text).or(self.step_text.is_empty().then_some(1.0));
        (start, step.filter(|&step| step != 0.0))
    }

    fn apply(&mut self) {
        let (start, step) = self.typed();
        self.start = start.unwrap_or(self.start);
        self.step = step.unwrap_or(self.step);
        (self.first, self.row) = (0, 0);
    }

    pub fn keys(&mut self, ui: &mut Ui, functions: &Functions) -> bool {
        if self.settings {
            return false;
        }
        if ui.take(Key::Back) {
            return true;
        }
        if ui.take(Key::OK) || ui.take(Key::EXE) || ui.take(Key::Toolbox) || ui.take(Key::Var) {
            self.settings = true;
        }
        if ui.take(Key::Up) {
            match self.row {
                0 => self.first -= 1,
                _ => self.row -= 1,
            }
        }
        if ui.take(Key::Down) {
            match self.row {
                row if row + 1 == rows() => self.first += 1,
                _ => self.row += 1,
            }
        }
        let extra = functions.plotted_list().len().saturating_sub(COLUMNS);
        if ui.take(Key::Left) {
            self.shift = self.shift.saturating_sub(1);
        }
        if ui.take(Key::Right) {
            self.shift = (self.shift + 1).min(extra);
        }
        self.shift = self.shift.min(extra);
        false
    }

    pub fn hints(&self, functions: &Functions) -> Vec<(&'static str, &'static str)> {
        let mut hints = alloc::vec![("OK", "grapher.settings")];
        if functions.plotted_list().len() > COLUMNS {
            hints.push(("←→", "grapher.columns"));
        }
        hints.push(("Back", "grapher.back_tabs"));
        hints
    }

    pub fn show(&mut self, ui: &mut Ui, functions: &Functions, inside: bool) {
        let s = Lang::current();
        let theme = ui.theme;
        let list = functions.plotted_list();
        if list.is_empty() {
            ui.column().grow(1).align(Align::Center).show(|ui| {
                ui.spacer();
                ui.text(s.t("grapher.nothing")).color(theme.secondary);
                ui.spacer();
            });
            return;
        }
        let shown: Vec<usize> = list
            .iter()
            .copied()
            .skip(self.shift)
            .take(COLUMNS)
            .collect();
        let cell = |ui: &mut Ui, text: &str, color: u16, font: Font| {
            ui.row()
                .width(CELL)
                .padding(5, 0)
                .align(Align::Center)
                .show(|ui| {
                    ui.spacer();
                    ui.text(text).font(font).color(color);
                });
        };
        ui.row()
            .height(ROW_HEIGHT)
            .background(theme.surface)
            .show(|ui| {
                cell(ui, "x", theme.secondary, Font::SmallStrong);
                for &index in &shown {
                    cell(
                        ui,
                        &format!("{}(x)", NAMES[index]),
                        CURVES[index],
                        Font::SmallStrong,
                    );
                }
            });
        for row in 0..rows() {
            let x = self.start + (self.first + row as i64) as f64 * self.step;
            let x = if libm::fabs(x) < 1e-9 * libm::fabs(self.step) {
                0.0
            } else {
                x
            };
            let digits = power(x).saturating_sub(power(self.step)).saturating_add(3);
            let background = if inside && row == self.row {
                theme.track
            } else {
                theme.background
            };
            ui.row()
                .height(ROW_HEIGHT)
                .background(background)
                .show(|ui| {
                    cell(ui, &fit(x, digits), theme.secondary, Font::SmallStrong);
                    for &index in &shown {
                        cell(
                            ui,
                            &fit(functions.eval(index, x), 0),
                            theme.text,
                            Font::Small,
                        );
                    }
                });
        }
        ui.spacer();
    }

    pub fn menu(&mut self, ui: &mut Ui, changed: &mut bool) {
        if !self.settings {
            return;
        }
        let s = Lang::current();
        let (surface, track, secondary) = (ui.theme.surface, ui.theme.track, ui.theme.secondary);
        let start_label = format!("{}=", s.t("grapher.start"));
        let step_label = format!("{}=", s.t("grapher.step"));
        let (mut start, mut step, mut back, mut confirm) = (None, None, false, false);
        let usable = matches!(self.typed(), (Some(_), Some(_)));
        let (start_text, step_text) = (&self.start_text, &self.step_text);
        ui.overlay(Align::End)
            .background(surface)
            .radius(16)
            .padding(14, 12)
            .gap(8)
            .show(|ui| {
                ui.theme.surface = track;
                ui.text(s.t("grapher.table_settings"))
                    .font(Font::SmallStrong)
                    .color(secondary);
                ui.math_field(&start_label, "0", start_text)
                    .on_change(|text| start = Some(text));
                ui.math_field(&step_label, "1", step_text)
                    .on_change(|text| step = Some(text));
                if !usable {
                    ui.text(s.t("grapher.table_refused"))
                        .font(Font::Small)
                        .color(RED_500);
                }
                back = ui.take(Key::Back);
                confirm = ui.take(Key::OK) || ui.take(Key::EXE) || ui.take(Key::Toolbox);
            });
        ui.theme.surface = surface;
        let edited = start.is_some() || step.is_some();
        if let Some(text) = start {
            self.start_text = text;
        }
        if let Some(text) = step {
            self.step_text = text;
        }
        if edited {
            self.apply();
            *changed = true;
        }
        if back && !matches!(self.typed(), (Some(_), Some(_))) {
            (self.start_text, self.step_text) = (show(self.start, 14), show(self.step, 14));
            *changed = true;
        }
        self.settings = !back && !(confirm && usable);
    }
}
