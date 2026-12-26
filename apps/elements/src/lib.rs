// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

extern crate alloc;

use alloc::string::String;
use librecalc_i18n::Lang;

mod data;

use core::fmt::Write;
use data::{ELEMENTS, Family};
use graphite_ui::{Align, Font, Icon, color::*};
use n0120_hardware::keyboard::Key;

librecalc_abi::app!(
    "apps.elements",
    main,
    graphite_ui::app_icon(Icon::Atom, SKY_500)
);

fn family_color(family: Family) -> u16 {
    match family {
        Family::NonMetal => EMERALD_600,
        Family::NobleGas => VIOLET_500,
        Family::AlkaliMetal => ROSE_500,
        Family::AlkalineEarth => AMBER_600,
        Family::Metalloid => SKY_500,
        Family::Halogen => BLUE_500,
        Family::PostTransition => SKY_800,
        Family::TransitionMetal => NEUTRAL_600,
        Family::Lanthanide => SKY_400,
        Family::Actinide => NEUTRAL_500,
    }
}

fn find_by_pos(row: u8, col: u8) -> Option<usize> {
    ELEMENTS
        .iter()
        .position(|el| el.row == row && el.col == col)
}

fn move_selection(selected: usize, d_row: i8, d_col: i8) -> usize {
    let cur = &ELEMENTS[selected];
    let mut r = cur.row as i8;
    let mut c = cur.col as i8;

    if d_col != 0 {
        for _ in 0..18 {
            c = (c + d_col).rem_euclid(18);
            if let Some(idx) = find_by_pos(r as u8, c as u8) {
                return idx;
            }
        }
    }

    if d_row != 0 {
        for _ in 0..9 {
            r = (r + d_row).rem_euclid(9);
            if let Some(idx) = find_by_pos(r as u8, c as u8) {
                return idx;
            }
            for offset in 1..18 {
                for col in [c - offset, c + offset] {
                    if (0..18).contains(&col)
                        && let Some(idx) = find_by_pos(r as u8, col as u8)
                    {
                        return idx;
                    }
                }
            }
        }
    }

    selected
}

fn main() -> u32 {
    let mut selected = 0;
    let mut details = false;
    graphite_ui::run(|ui| {
        let s = Lang::current();

        if details {
            if ui.pressed(Key::Back) {
                details = false;
                ui.transition(false);
                return;
            }
            if ui.pressed(Key::Left) {
                selected = (selected + ELEMENTS.len() - 1) % ELEMENTS.len();
            } else if ui.pressed(Key::Right) {
                selected = (selected + 1) % ELEMENTS.len();
            }

            let el = &ELEMENTS[selected];
            let mut title = String::new();
            let _ = write!(
                title,
                "{} ({}) - Z={}",
                s.list("chemistry.element_names")[usize::from(el.z) - 1],
                el.symbol,
                el.z
            );
            ui.status_bar(&title);

            let mut buf = String::new();

            ui.column()
                .scroll()
                .grow(1)
                .padding(8, 4)
                .gap(4)
                .show(|ui| {
                    for (label, value) in [
                        ("elements.atomic_number", format_args!("{}", el.z)),
                        ("elements.mass_number", format_args!("{}", el.a)),
                        (
                            "elements.molar_mass",
                            format_args!("{} g.mol⁻¹", el.molar_mass),
                        ),
                        ("elements.configuration", format_args!("{}", el.config)),
                        (
                            "elements.electronegativity",
                            format_args!("{}", el.electronegativity),
                        ),
                        (
                            "elements.family",
                            format_args!("{}", s.list("elements.families")[el.family as usize]),
                        ),
                        ("elements.radius", format_args!("{}", el.radius)),
                        (
                            "elements.state",
                            format_args!("{}", s.list("elements.states")[el.state as usize]),
                        ),
                        ("elements.melting", format_args!("{}", el.t_fus)),
                        ("elements.boiling", format_args!("{}", el.t_ebu)),
                        ("elements.density", format_args!("{} g.cm⁻³", el.density)),
                        (
                            "elements.electron_affinity",
                            format_args!("{} J.mol⁻¹", el.e_ea),
                        ),
                        ("elements.ionisation", format_args!("{}", el.e_i)),
                    ] {
                        buf.clear();
                        let _ = buf.write_fmt(value);
                        let (surface, secondary) = (ui.theme.surface, ui.theme.secondary);
                        ui.row()
                            .focusable()
                            .background(surface)
                            .radius(10)
                            .padding(10, 8)
                            .gap(10)
                            .align(Align::Center)
                            .show(|ui| {
                                ui.text(s.t(label));
                                ui.spacer();
                                ui.text(&buf).color(secondary);
                            });
                    }

                    ui.divider();
                    ui.column().focusable().padding(4, 4).show(|ui| {
                        ui.text(s.t("elements.conditions"))
                            .color(NEUTRAL_400)
                            .font(Font::Small);
                    });
                });
        } else {
            if ui.pressed(Key::Back) {
                ui.exit(0);
                return;
            }
            if ui.pressed(Key::Left) {
                selected = move_selection(selected, 0, -1);
            } else if ui.pressed(Key::Right) {
                selected = move_selection(selected, 0, 1);
            } else if ui.pressed(Key::Up) {
                selected = move_selection(selected, -1, 0);
            } else if ui.pressed(Key::Down) {
                selected = move_selection(selected, 1, 0);
            } else if ui.pressed(Key::OK) || ui.pressed(Key::EXE) {
                details = true;
                ui.transition(true);
                return;
            }

            let el = &ELEMENTS[selected];
            let mut header = String::new();
            let _ = write!(
                header,
                "{} {} ({}) - {}",
                el.z,
                s.list("chemistry.element_names")[usize::from(el.z) - 1],
                el.symbol,
                el.molar_mass
            );
            ui.status_bar(&header);

            ui.column().grow(1).padding(4, 2).gap(1).show(|ui| {
                for r in 0..9u8 {
                    ui.row().gap(1).show(|ui| {
                        for c in 0..18u8 {
                            let cell = ui.column().width(16).height(18);
                            if let Some(idx) = find_by_pos(r, c) {
                                let item = &ELEMENTS[idx];
                                let is_sel = idx == selected;
                                let bg = if is_sel {
                                    WHITE
                                } else {
                                    family_color(item.family)
                                };
                                let fg = if is_sel { BLACK } else { WHITE };
                                cell.background(bg)
                                    .radius(2)
                                    .align(Align::Center)
                                    .show(|ui| {
                                        ui.text(item.symbol).color(fg).font(Font::Small);
                                    });
                            } else {
                                cell.align(Align::Center).show(|ui| {
                                    if (r == 5 || r == 6) && c == 2 {
                                        ui.text("*").color(NEUTRAL_400).font(Font::Small);
                                    }
                                });
                            }
                        }
                    });
                }

                ui.row()
                    .padding(2, 1)
                    .gap(6)
                    .align(Align::Center)
                    .show(|ui| {
                        ui.text(s.list("elements.families")[el.family as usize])
                            .color(SKY_400)
                            .font(Font::Small);
                        ui.spacer();
                        ui.text(s.t("elements.table_hint"))
                            .color(NEUTRAL_400)
                            .font(Font::Small);
                    });
            });
        }
    })
}
