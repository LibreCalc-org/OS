// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

use librecalc_i18n::Lang;

extern crate alloc;

mod engine;

use alloc::string::String;
use engine::evaluate;
use graphite_ui::{Align, Font, Icon, color::*};
use n0120_hardware::keyboard::Key;

librecalc_abi::app!(
    "apps.units",
    main,
    graphite_ui::app_icon(Icon::Ruler, EMERALD_600)
);

const PRESETS: [&str; 6] = [
    "1m + 1km",
    "1.8 mol.L-1 -> mmol.mL-1",
    "1.8 mol.L-1 * 500 mL",
    "100 km/h -> m/s",
    "25 degC -> K",
    "2h + 45min -> s",
];

const QUICK_UNITS: [&str; 22] = [
    "-> ", "m", "km", "cm", "mm", "L", "mL", "g", "kg", "s", "min", "h", "mol", "mmol", "mol.L-1",
    "mmol.L-1", "km/h", "m/s", "Pa", "bar", "J", "degC",
];

fn ends_in_unit(expr: &str) -> bool {
    let last = expr.rsplit([' ', '+', '*', '/', '(', ')', '>']).next();
    let unit = last
        .unwrap_or("")
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let before_digits = expr.trim_end_matches(|c: char| c.is_ascii_digit());
    let power_of_ten = before_digits
        .strip_suffix(['+', '-'])
        .unwrap_or(before_digits)
        .strip_suffix(['e', 'E', 'ᴇ'])
        .is_some_and(|s| s.ends_with(|c: char| c.is_ascii_digit() || c == '.'));
    !power_of_ten
        && unit.contains(|c: char| c.is_ascii_alphabetic())
        && unit.ends_with(|c: char| c.is_ascii_alphanumeric())
}

#[test]
fn toolbox_unit_separator() {
    for expr in ["1E3", "1e-3", "1ᴇ-3", "1e+3", "-1E3", "5m-1e-3", "2.5E-4"] {
        assert!(!ends_in_unit(expr), "{expr}");
    }
    for expr in ["1e-3m", "1eV", "mol.L-1", "m^-2", "1E3kg"] {
        assert!(ends_in_unit(expr), "{expr}");
    }
}

fn main() -> u32 {
    let mut expr = String::from("1m + 1km");
    let mut result = evaluate(&expr);
    let mut toolbox_open = false;
    graphite_ui::run(|ui| {
        if !toolbox_open && ui.pressed(Key::Back) {
            ui.exit(0);
        }

        if !toolbox_open && !ui.held(Key::ShiftOn) && ui.take(Key::Toolbox) {
            toolbox_open = true;
            ui.set_focus(0);
        }

        let s = Lang::current();
        let accent = ui.theme.accent;
        let secondary = ui.theme.secondary;
        let surface = ui.theme.surface;

        ui.status_bar(s.t("apps.units"));

        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(8)
            .show(|ui| {
                ui.text_field(s.t("units.input_placeholder"), &expr)
                    .on_change(|next| {
                        expr = next;
                        result = evaluate(&expr);
                    });

                ui.list_row(Icon::Pencil, s.t("units.insert"), "Toolbox")
                    .on_click(|| {
                        toolbox_open = true;
                        ui.set_focus(0);
                    });

                match &result {
                    Ok(out) => {
                        if let Some(target) = &out.explicit_target {
                            ui.card(s.t("units.requested"), VIOLET_500, |ui| {
                                ui.row().gap(6).align(Align::Center).show(|ui| {
                                    ui.text(&target.formatted_val)
                                        .font(Font::TitleStrong)
                                        .color(accent);
                                    ui.text(&target.unit_label).font(Font::BodyStrong);
                                });
                            });
                        }

                        ui.card(out.dim_name, EMERALD_600, |ui| {
                            ui.row().gap(6).align(Align::Center).show(|ui| {
                                ui.text(&out.si_value).font(Font::BodyStrong);
                                ui.text(&out.si_unit)
                                    .font(Font::SmallStrong)
                                    .color(secondary);
                                ui.text("(SI)").font(Font::Small).color(secondary);
                            });
                        });

                        if !out.suggestions.is_empty() {
                            ui.card(s.t("units.common"), accent, |ui| {
                                for item in &out.suggestions {
                                    ui.row().gap(6).align(Align::Center).show(|ui| {
                                        ui.text(&item.formatted_val).font(Font::BodyStrong);
                                        ui.text(&item.unit_label)
                                            .font(Font::SmallStrong)
                                            .color(secondary);
                                    });
                                }
                            });
                        }
                    }
                    Err(err) => {
                        ui.row()
                            .focusable()
                            .background(surface)
                            .radius(10)
                            .padding(10, 8)
                            .gap(8)
                            .align(Align::Center)
                            .show(|ui| {
                                ui.icon(Icon::TriangleAlert).size(16).color(AMBER_600);
                                ui.text(err).font(Font::Small).color(secondary);
                            });
                    }
                }
            });

        ui.hints(&[
            ("Toolbox", s.t("units.hint_toolbox")),
            ("Back", s.t("units.hint_back")),
        ]);

        if !toolbox_open {
            return;
        }

        let track = ui.theme.track;
        let mut close = false;
        let mut changed = false;

        ui.overlay(Align::Center)
            .width(280)
            .background(surface)
            .radius(14)
            .padding(12, 10)
            .gap(6)
            .show(|ui| {
                ui.theme.surface = track;
                ui.text(s.t("units.toolbox_title")).font(Font::TitleStrong);

                ui.column().height(155).scroll().gap(4).show(|ui| {
                    ui.list_row(Icon::Eraser, s.t("units.clear"), "")
                        .on_click(|| {
                            expr.clear();
                            changed = true;
                        });

                    for &preset in &PRESETS {
                        ui.list_row(Icon::ChevronRight, preset, "Ex").on_click(|| {
                            expr = String::from(preset);
                            changed = true;
                        });
                    }

                    for &u in &QUICK_UNITS {
                        ui.button(u).on_click(|| {
                            if u != QUICK_UNITS[0] && ends_in_unit(&expr) {
                                expr.push('.');
                            }
                            expr.push_str(u);
                            changed = true;
                        });
                    }
                });

                close = ui.take(Key::Back) || ui.take(Key::Toolbox);
            });
        ui.theme.surface = surface;

        if changed {
            result = evaluate(&expr);
        }
        if changed || close {
            toolbox_open = false;
            ui.set_focus(0);
        }
    })
}
