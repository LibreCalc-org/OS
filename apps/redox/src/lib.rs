// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

use librecalc_i18n::Lang;

extern crate alloc;

mod chem;
mod elements;

use alloc::{format, string::String};
use chem::analyze_equation;
use core::fmt::Write;
use elements::SYMBOLS;
use graphite_ui::{Align, Font, Icon, Ui, color::*, wrap};
use n0120_hardware::keyboard::Key;

librecalc_abi::app!(
    "apps.redox",
    main,
    graphite_ui::app_icon(Icon::Sigma, SKY_500)
);

const FREQUENT_ITEMS: [&str; 24] = [
    "-> ", "O2", "CO2", "H2O", "CH4", "C3H8", "H+", "HO-", "HCl", "NH3", "MnO4-", "Mn2+", "Fe2+",
    "Fe3+", "Cu2+", "Cu", "Cr2O7^2-", "Cr3+", "I2", "I-", "S2O3^2-", "S4O6^2-", "(", ")",
];

const CARD_WIDTH: i16 = 280;
const NO_BREAK_SPACE: &str = "\u{a0}";

enum Modal {
    None,
    Frequent,
    Elements(String),
    AtomConfig {
        symbol: &'static str,
        count: u8,
        delta_e: i8,
    },
}

fn main() -> u32 {
    let mut equation = String::from("C3H8 + O2 -> CO2 + H2O");
    let mut result = analyze_equation(&equation);
    let mut modal = Modal::None;
    graphite_ui::run(|ui| {
        if matches!(modal, Modal::None) && ui.pressed(Key::Back) {
            ui.exit(0);
        }

        if matches!(modal, Modal::None) && !ui.held(Key::ShiftOn) && ui.take(Key::Toolbox) {
            modal = Modal::Frequent;
            ui.set_focus(0);
        }

        // Pi inserts an equation separator in this app.
        if matches!(modal, Modal::None)
            && !ui.held(Key::AlphaOn)
            && !ui.held(Key::AlphaLock)
            && ui.take(Key::Pi)
        {
            equation.push('=');
            result = analyze_equation(&equation);
        }

        let s = Lang::current();
        let accent = ui.theme.accent;
        let secondary = ui.theme.secondary;
        let surface = ui.theme.surface;

        ui.status_bar(s.t("apps.redox"));

        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(8)
            .show(|ui| {
                ui.text_field(s.t("redox.input_placeholder"), &equation)
                    .on_change(|mut next| {
                        if next.len() == equation.len() + 1
                            && let Some(last) = next.pop()
                        {
                            let prev = next.as_bytes().last().copied().unwrap_or(b' ');
                            let capitalize = last.is_ascii_lowercase()
                                && (matches!(prev, b' ' | b'+' | b'(' | b'>' | b'=')
                                    || prev.is_ascii_digit());
                            next.push(if capitalize {
                                last.to_ascii_uppercase()
                            } else {
                                last
                            });
                        }
                        equation = next;
                        result = analyze_equation(&equation);
                    });

                ui.list_row(Icon::Pencil, s.t("redox.insert"), "Toolbox")
                    .on_click(|| {
                        modal = Modal::Frequent;
                        ui.set_focus(0);
                    });

                match &result {
                    Ok(res) => {
                        if let Some(balanced) = &res.balanced_equation {
                            ui.card(s.t("redox.balanced"), VIOLET_500, |ui| {
                                equation_text(ui, balanced, Font::BodyStrong);
                            });
                        }

                        if res.balanced_equation.is_none() {
                            ui.card(s.t("redox.balanced"), VIOLET_500, |ui| {
                                ui.text(s.t("redox.unbalanced"))
                                    .font(Font::Small)
                                    .color(secondary);
                            });
                        }

                        if !res.pairs.is_empty() {
                            ui.card(s.t("redox.pairs"), accent, |ui| {
                                for p in &res.pairs {
                                    ui.row().gap(6).align(Align::Center).show(|ui| {
                                        ui.text(&p.ox).font(Font::BodyStrong).color(accent);
                                        ui.text("/").color(secondary);
                                        ui.text(&p.red).font(Font::BodyStrong);
                                    });
                                }
                            });

                            ui.card(s.t("redox.half_equations"), EMERALD_600, |ui| {
                                for p in &res.pairs {
                                    equation_text(ui, &p.equation, Font::SmallStrong);
                                }
                            });
                        }

                        ui.card(s.t("redox.spectators"), AMBER_600, |ui| {
                            if res.spectators.is_empty() {
                                ui.text(s.t("redox.none"))
                                    .font(Font::Small)
                                    .color(secondary);
                            } else {
                                let names = res.spectators.join(", ");
                                for line in wrap(&names, Font::BodyStrong, CARD_WIDTH) {
                                    ui.text(&line).font(Font::BodyStrong);
                                }
                            }
                        });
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
                                ui.icon(Icon::CircleDashed).size(16).color(AMBER_600);
                                ui.text(err).font(Font::Small).color(secondary);
                            });
                    }
                }
            });

        ui.hints(&[
            ("Toolbox", s.t("redox.hint_toolbox")),
            ("Back", s.t("redox.hint_back")),
        ]);

        if matches!(modal, Modal::None) {
            return;
        }
        let mut next_modal = None;
        let mut changed = false;
        let track = ui.theme.track;
        ui.overlay(Align::Center)
            .width(280)
            .background(surface)
            .radius(14)
            .padding(12, 10)
            .gap(6)
            .show(|ui| {
                ui.theme.surface = track;
                match &mut modal {
                    Modal::None => {}
                    Modal::Frequent => {
                        ui.text(s.t("redox.toolbox_title")).font(Font::TitleStrong);
                        ui.column().height(155).scroll().gap(4).show(|ui| {
                            ui.list_row(Icon::Folder, s.t("redox.all_elements"), "")
                                .on_click(|| next_modal = Some(Modal::Elements(String::new())));
                            ui.list_row(Icon::CircleDashed, s.t("redox.clear"), "")
                                .on_click(|| {
                                    equation.clear();
                                    changed = true;
                                    next_modal = Some(Modal::None);
                                });
                            for &item in &FREQUENT_ITEMS {
                                ui.button(item).on_click(|| {
                                    insert_token(&mut equation, item, false);
                                    changed = true;
                                    next_modal = Some(Modal::None);
                                });
                            }
                        });
                        let close = ui.take(Key::Back) || ui.take(Key::Toolbox);
                        if next_modal.is_none() && close {
                            next_modal = Some(Modal::None);
                        }
                    }
                    Modal::Elements(query) => {
                        ui.text(s.t("redox.elements_title")).font(Font::TitleStrong);
                        ui.text_field(s.t("redox.search"), query)
                            .on_change(|q| *query = q);
                        let names = s.list("chemistry.element_names");
                        let plain = |text: &str| text.chars().map(unaccented).collect::<String>();
                        let wanted = plain(query);
                        let contains = |text: &str| plain(text).contains(&wanted);
                        let exact = |symbol: &str| symbol.eq_ignore_ascii_case(query);
                        let elements = || SYMBOLS.iter().enumerate();
                        let filtered = elements().filter(|(_, symbol)| exact(symbol)).chain(
                            elements().filter(|(index, symbol)| {
                                !exact(symbol) && (contains(symbol) || contains(names[*index]))
                            }),
                        );
                        ui.column().height(115).scroll().gap(4).show(|ui| {
                            for (index, symbol) in filtered {
                                ui.list_row(
                                    Icon::ChevronRight,
                                    &format!("{symbol} - {}", names[index]),
                                    &format!("Z={}", index + 1),
                                )
                                .on_click(|| {
                                    next_modal = Some(Modal::AtomConfig {
                                        symbol,
                                        count: 1,
                                        delta_e: 0,
                                    })
                                });
                            }
                        });
                        let back = ui.take(Key::Back);
                        if next_modal.is_none() && back {
                            next_modal = Some(Modal::Frequent);
                        }
                    }
                    Modal::AtomConfig {
                        symbol,
                        count,
                        delta_e,
                    } => {
                        ui.text(s.t("redox.atom_title")).font(Font::TitleStrong);
                        let preview = format_species_part(symbol, *count, *delta_e);
                        ui.row().align(Align::Center).show(|ui| {
                            ui.spacer();
                            ui.text(&preview).font(Font::TitleStrong).color(accent);
                            ui.spacer();
                        });
                        let count_idx = (*count).saturating_sub(1) as i16;
                        ui.slider(s.t("redox.subscript"), count_idx, 12)
                            .on_change(|v| *count = (v + 1) as u8);
                        let charge_idx = (*delta_e + 4) as i16;
                        ui.slider(s.t("redox.charge"), charge_idx, 11)
                            .on_change(|v| *delta_e = (v - 4) as i8);
                        ui.text(s.t("redox.append_hint"))
                            .font(Font::Small)
                            .color(secondary);
                        for (label, glue) in
                            [("redox.append", true), ("redox.insert_equation", false)]
                        {
                            ui.button(s.t(label)).on_click(|| {
                                let token = format_species_part(symbol, *count, *delta_e);
                                insert_token(&mut equation, &token, glue);
                                changed = true;
                                next_modal = Some(Modal::None);
                            });
                        }
                        let back = ui.take(Key::Back);
                        if next_modal.is_none() && back {
                            next_modal = Some(Modal::Elements(String::new()));
                        }
                    }
                }
            });
        ui.theme.surface = surface;
        if changed {
            result = analyze_equation(&equation);
        }
        if let Some(next) = next_modal {
            modal = next;
            ui.set_focus(0);
        }
    })
}

fn equation_text(ui: &mut Ui, equation: &str, font: Font) {
    let mut text = String::new();
    for word in equation.split(' ') {
        if !text.is_empty() {
            let sign = matches!(word, "+" | "->" | "=");
            text.push_str(if sign { " " } else { NO_BREAK_SPACE });
        }
        text.push_str(word);
    }
    for line in wrap(&text, font, CARD_WIDTH) {
        ui.text(&line).font(font);
    }
}

/// The keyboard has no accents, so the search leaves them out.
fn unaccented(letter: char) -> char {
    match letter.to_ascii_lowercase() {
        'à' | 'â' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' => 'e',
        'î' | 'ï' => 'i',
        'ô' => 'o',
        'û' | 'ü' => 'u',
        letter => letter,
    }
}

fn format_species_part(symbol: &str, count: u8, delta_e: i8) -> String {
    let mut out = String::from(symbol);
    if count > 1 {
        let _ = write!(out, "{count}");
    }
    if delta_e != 0 {
        let magnitude = delta_e.unsigned_abs();
        if magnitude > 1 {
            // A digit after a count or a capital is a count: S2- is S₂⁻, S^2- is S²⁻.
            if count > 1 || !symbol.ends_with(|c: char| c.is_ascii_lowercase()) {
                out.push('^');
            }
            let _ = write!(out, "{magnitude}");
        } else if count > 1 {
            out.push('^');
        }
        out.push(if delta_e > 0 { '+' } else { '-' });
    }
    out
}

fn insert_token(input: &mut String, token: &str, glue: bool) {
    if matches!(token, "(" | ")") || glue {
        input.push_str(token);
        return;
    }
    let trimmed = input.trim_end();
    // Fe2+ ends in a charge, and only a plus with a space before it joins two species.
    let joined =
        trimmed.is_empty() || trimmed.ends_with([' ', '>', '=', '(']) || trimmed.ends_with(" +");
    if !joined && !token.starts_with("->") {
        input.truncate(trimmed.len());
        input.push_str(" + ");
    } else if !input.is_empty() && !input.ends_with([' ', '(']) {
        input.push(' ');
    }
    input.push_str(token);
}
