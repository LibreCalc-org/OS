// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

extern crate alloc;

use alloc::{format, vec::Vec};
use data::{ELEMENTS, Element, Family};
use graphite_ui::{Align, Command, Font, Icon, Shape, Theme, Ui, color::*, text_size};
use librecalc_i18n::Lang;
use n0120_hardware::{Rect, keyboard::Key};

mod data;

librecalc_abi::app!(
    "apps.elements",
    main,
    graphite_ui::app_icon(Icon::Atom, SKY_500)
);

const TABLE: (i16, i16) = (305, 188);
const LARGE_TILE: i16 = 50;

fn family_color(family: Family) -> u16 {
    match family {
        Family::NonMetal => SKY_700,
        Family::NobleGas => VIOLET_700,
        Family::AlkaliMetal => ROSE_700,
        Family::AlkalineEarth => ORANGE_700,
        Family::Metalloid => TEAL_700,
        Family::Halogen => INDIGO_700,
        Family::PostTransition => GREEN_700,
        Family::TransitionMetal => YELLOW_700,
        Family::Lanthanide => PINK_700,
        Family::Actinide => FUCHSIA_700,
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

fn text(shapes: &mut Vec<Command>, x: i16, y: i16, text: &str, font: Font, color: u16) {
    shapes.push(Command {
        rect: Rect {
            x,
            y,
            ..text_size(text, font)
        },
        clip: Rect::default(),
        color,
        shape: Shape::Text(text.into(), font),
    });
}

fn fill(shapes: &mut Vec<Command>, rect: Rect, radius: u16, color: u16) {
    shapes.push(Command {
        rect,
        clip: Rect::default(),
        color,
        shape: Shape::Fill { radius, alpha: 255 },
    });
}

fn cell(shapes: &mut Vec<Command>, x: i16, y: i16, symbol: &str, background: u16, color: u16) {
    let rect = Rect {
        x,
        y,
        width: 16,
        height: 20,
    };
    fill(shapes, rect, 3, background);
    let left = (16 - text_size(symbol, Font::Small).width) / 2;
    text(shapes, x + left, y + 3, symbol, Font::Small, color);
}

/// The table, with the selected element and the card about it sliding to where they belong.
fn table(ui: &mut Ui, s: Lang, element: &Element) {
    let Theme {
        text: strong,
        background,
        surface,
        track,
        secondary,
        ..
    } = ui.theme;
    let place = |row: u8, col: u8| (i16::from(col) * 17, i16::from(row) * 21);
    let mut shapes = Vec::new();
    for element in &ELEMENTS {
        let (x, y) = place(element.row, element.col);
        let color = family_color(element.family);
        cell(&mut shapes, x, y, element.symbol, color, WHITE);
    }
    for row in [5, 6] {
        let (x, y) = place(row, 2);
        text(&mut shapes, x + 5, y + 3, "*", Font::Small, secondary);
    }

    let (to_x, to_y) = place(element.row, element.col);
    let (x, y) = (ui.animate(to_x, 150), ui.animate(to_y, 150));
    cell(&mut shapes, x, y, element.symbol, strong, background);

    let numbers = format!("Z = {} · {} g·mol⁻¹", element.z, element.molar_mass);
    let lines = [
        (
            s.list("chemistry.element_names")[usize::from(element.z) - 1],
            Font::BodyStrong,
            strong,
        ),
        (&numbers, Font::Small, secondary),
        (
            s.list("elements.families")[element.family as usize],
            Font::Small,
            secondary,
        ),
    ];
    let sizes = lines.map(|(line, font, _)| text_size(line, font));
    let width = sizes.iter().map(|size| size.width).max().unwrap_or(0) + 22;
    let height = sizes.iter().map(|size| size.height).sum::<i16>() + 10;
    // Beside the top rows and above the others, the card mostly covers the table's empty part.
    let (card_x, card_y) = match (element.row, element.col) {
        (0..3, 0..9) => (37, to_y.min(62 - height)),
        (0..3, _) => (to_x - 4 - width, to_y.min(62 - height)),
        _ => (
            (to_x + 8 - width / 2).clamp(0, TABLE.0 - width),
            to_y - 4 - height,
        ),
    };
    let card = Rect {
        x: ui.animate(card_x, 150),
        y: ui.animate(card_y, 150),
        width,
        height,
    };
    fill(&mut shapes, card, 8, surface);
    shapes.push(Command {
        rect: card,
        clip: Rect::default(),
        color: track,
        shape: Shape::Outline {
            radius: 8,
            alpha: 255,
        },
    });
    let bar = Rect {
        x: card.x + 6,
        y: card.y + 7,
        width: 4,
        height: height - 14,
    };
    fill(&mut shapes, bar, 2, family_color(element.family));
    let mut line_y = card.y + 5;
    for ((line, font, color), size) in lines.into_iter().zip(sizes) {
        text(&mut shapes, card.x + 15, line_y, line, font, color);
        line_y += size.height;
    }
    ui.shapes(TABLE.0, TABLE.1, shapes);
}

/// The element's symbol on its family colour, with its atomic number when there is room.
fn tile(ui: &mut Ui, element: &Element, size: i16) {
    let large = size >= LARGE_TILE;
    ui.column()
        .width(size)
        .height(size)
        .background(family_color(element.family))
        .radius(8)
        .show(|ui| {
            if large {
                ui.row().padding(6, 2).show(|ui| {
                    ui.text(&format!("{}", element.z))
                        .color(WHITE)
                        .font(Font::SmallStrong);
                });
            }
            ui.row().grow(1).align(Align::Center).show(|ui| {
                ui.spacer();
                ui.text(element.symbol).color(WHITE).font(if large {
                    Font::SymbolStrong
                } else {
                    Font::TitleStrong
                });
                ui.spacer();
            });
        });
}

fn main() -> u32 {
    let mut selected = 0;
    let mut details = false;
    let mut compact = false;
    graphite_ui::run(|ui| {
        let s = Lang::current();
        let Theme {
            surface, secondary, ..
        } = ui.theme;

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
            let name = s.list("chemistry.element_names")[usize::from(el.z) - 1];
            let molar_mass = format!("{} g·mol⁻¹", el.molar_mass);
            let groups: [(&str, &[(&str, &str)]); 3] = [
                (
                    "elements.atom",
                    &[
                        ("elements.configuration", el.config),
                        ("elements.electronegativity", el.electronegativity),
                        ("elements.radius", el.radius),
                        ("elements.mass_number", &format!("{}", el.a)),
                    ],
                ),
                (
                    "elements.physical",
                    &[
                        (
                            "elements.state",
                            s.list("elements.states")[el.state as usize],
                        ),
                        ("elements.melting", el.t_fus),
                        ("elements.boiling", el.t_ebu),
                        ("elements.density", &format!("{} g·cm⁻³", el.density)),
                    ],
                ),
                (
                    "elements.energy",
                    &[
                        ("elements.ionisation", el.e_i),
                        ("elements.electron_affinity", el.e_ea),
                    ],
                ),
            ];

            // Only the first group fits under the large header, which returns at the top.
            compact = ui.focus >= groups[0].1.len() || compact && ui.focus > 0;
            let size = ui.animate(if compact { 28 } else { 62 }, 220);

            ui.status_bar(s.t("apps.elements"));
            ui.row()
                .padding(8, 3)
                .gap(10)
                .align(Align::Center)
                .show(|ui| {
                    tile(ui, el, size);
                    if size >= LARGE_TILE {
                        ui.column().gap(1).show(|ui| {
                            ui.text(name).font(Font::TitleStrong);
                            ui.text(s.list("elements.families")[el.family as usize])
                                .color(secondary);
                            ui.text(&molar_mass).color(secondary);
                        });
                    } else {
                        ui.text(name).font(Font::TitleStrong);
                        ui.spacer();
                        ui.text(&molar_mass).color(secondary);
                    }
                });

            ui.column()
                .scroll()
                .grow(1)
                .padding(8, 0)
                .gap(4)
                .show(|ui| {
                    for (title, rows) in groups {
                        ui.row().padding(4, 0).show(|ui| {
                            ui.text(s.t(title)).font(Font::SmallStrong).color(secondary);
                        });
                        for &(label, value) in rows {
                            ui.row()
                                .focusable()
                                .background(surface)
                                .radius(10)
                                .padding(10, 6)
                                .align(Align::Center)
                                .show(|ui| {
                                    ui.text(s.t(label));
                                    ui.spacer();
                                    ui.text(value).color(secondary);
                                });
                        }
                    }
                    ui.row().focusable().radius(10).padding(4, 4).show(|ui| {
                        ui.text(s.t("elements.conditions"))
                            .color(secondary)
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
                (details, compact) = (true, false);
                ui.transition(true);
                return;
            }

            ui.status_bar(s.t("apps.elements"));
            ui.column()
                .grow(1)
                .padding(7, 2)
                .align(Align::Start)
                .show(|ui| table(ui, s, &ELEMENTS[selected]));
            ui.hints(&[("OK", s.t("elements.details"))]);
        }
    })
}
