// SPDX-License-Identifier: GPL-3.0-only

use alloc::{format, vec::Vec};
use graphite_ui::{Align, Command, Font, Shape, Tabs, Ui, text_size};
use librecalc_i18n::Lang;
use n0120_hardware::{Rect, keyboard::Key};

#[derive(Default)]
pub struct Clock {
    tab: Tabs,
    started_us: Option<u64>,
    accumulated_us: u64,
}

impl Clock {
    pub fn open(&mut self) {
        self.tab.active = false;
    }

    pub fn show(&mut self, ui: &mut Ui, s: Lang) {
        let now_us = librecalc_abi::uptime().unwrap_or(0);
        // Before the tabs, which would take OK to enter the tab.
        if self.tab.selected == 1 && (ui.take(Key::OK) || ui.take(Key::EXE)) {
            match self.started_us.take() {
                Some(start) => self.accumulated_us += now_us.saturating_sub(start),
                None => self.started_us = Some(now_us),
            }
        }
        if self.tab.selected == 1 && self.started_us.is_none() && ui.take(Key::Backspace) {
            self.accumulated_us = 0;
        }
        ui.tabs(&[s.t("clock.clock"), s.t("clock.stopwatch")], &mut self.tab);

        let text_color = ui.theme.text;
        let secondary = ui.theme.secondary;

        ui.column().grow(1).align(Align::Center).show(|ui| {
            ui.spacer();
            if self.tab.selected == 0 {
                let raw = librecalc_abi::get_time().unwrap_or(0);
                let (h, m, sec) = ((raw >> 16) & 0xFF, (raw >> 8) & 0xFF, raw & 0xFF);
                ui.text(&format!("{h:02}:{m:02}:{sec:02}"))
                    .font(Font::DisplayStrong)
                    .color(text_color);
            } else {
                let running = self
                    .started_us
                    .map_or(0, |start| now_us.saturating_sub(start));
                let total_us = self.accumulated_us + running;
                let hundredths = total_us / 10_000;
                let secs = hundredths / 100;
                let (minutes, seconds) = (secs / 60, secs % 60);
                let time = if minutes < 60 {
                    format!("{minutes:02}:{seconds:02}.{:02}", hundredths % 100)
                } else {
                    format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
                };
                ui.text(&time).font(Font::DisplayStrong).color(text_color);

                ui.column().height(10).show(|_| {});
                let state = if self.started_us.is_some() {
                    ui.repaint_after(20);
                    s.t("clock.running")
                } else if total_us > 0 {
                    s.t("clock.paused_reset")
                } else {
                    s.t("clock.ready")
                };
                ui.text(state).font(Font::SmallStrong).color(secondary);
            }
            ui.spacer();
        });
    }
}

const WHEEL: (i16, i16) = (80, 156);
const STEP: i16 = 34;

#[derive(Default)]
pub struct Wheels {
    opened: [i16; 2],
    values: [i16; 2],
}

impl Wheels {
    pub fn new(hours: u32, minutes: u32) -> Self {
        let values = [hours as i16, minutes as i16];
        Self {
            opened: values,
            values,
        }
    }

    pub fn save(&self) {
        let [hours, minutes] = [
            self.values[0].rem_euclid(24),
            self.values[1].rem_euclid(60),
        ];
        if [hours, minutes] == self.opened {
            return;
        }
        // With only the hours changed, the clock runs on.
        let (minutes, seconds) = if minutes == self.opened[1] {
            let now = librecalc_abi::get_time().unwrap_or(0);
            (now >> 8 & 0xFF, now & 0xFF)
        } else {
            (minutes as u32, 0)
        };
        graphite_ui::shared::saved(librecalc_abi::set_time(hours as u32, minutes, seconds));
    }

    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let turned = &mut self.values[ui.focus.min(1)];
        *turned += i16::from(ui.take(Key::Down)) - i16::from(ui.take(Key::Up));
        if turned.abs() > 900 {
            *turned %= 120;
        }
        let [hours, minutes] = self.values;

        ui.column().grow(1).align(Align::Center).show(|ui| {
            ui.spacer();
            ui.row().gap(12).align(Align::Center).show(|ui| {
                wheel(ui, hours, 24);
                ui.text(":").font(Font::SymbolStrong);
                wheel(ui, minutes, 60);
            });
            ui.spacer();
        });
        ui.take(Key::OK) || ui.take(Key::EXE)
    }
}

fn wheel(ui: &mut Ui, value: i16, count: i16) {
    let (width, height) = WHEEL;
    let window = Rect {
        x: 0,
        y: height / 2 - 21,
        width,
        height: 42,
    };
    let (text, secondary) = (ui.theme.text, ui.theme.secondary);
    let mut shapes: Vec<Command> = alloc::vec![Command {
        rect: window,
        clip: Rect::default(),
        color: ui.theme.surface,
        shape: Shape::Fill {
            radius: 10,
            alpha: 255,
        },
    }];
    let turned = ui.animate(value * STEP, 150);
    for number in turned / STEP - 3..=turned / STEP + 3 {
        let away = number * STEP - turned;
        let (font, color) = if away.abs() < STEP / 2 {
            (Font::SymbolStrong, text)
        } else {
            (Font::TitleStrong, secondary)
        };
        let label = format!("{:02}", number.rem_euclid(count));
        let size = text_size(&label, font);
        shapes.push(Command {
            rect: Rect {
                x: (width - size.width) / 2,
                y: height / 2 + away - size.height / 2,
                ..size
            },
            clip: Rect::default(),
            color,
            shape: Shape::Text(label, font),
        });
    }
    ui.shapes(width, height, shapes)
        .radius(10)
        .highlight(window)
        .focusable();
}
