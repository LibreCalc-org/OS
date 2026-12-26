// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod functions;
mod graph;
mod implicit;
mod saved;
mod space;
mod table;
mod view;

use alloc::{format, string::String, vec::Vec};
use functions::{Functions, NAMES, Problem};
use graph::Graph;
use graphite_plot::CURVES;
use graphite_ui::{Align, Font, Icon, Tabs, Ui, color::*};
use librecalc_abi::setting;
use librecalc_i18n::Lang;
use librecalc_numeric::Angle;
use n0120_hardware::keyboard::Key;
use saved::Saved;
use table::Table;
use view::View;

librecalc_abi::app!(
    "apps.grapher",
    main,
    graphite_ui::app_icon(Icon::ChartSpline, BLUE_500)
);

/// Changes are saved once nothing changed for this long (µs), so typing doesn't wear the flash.
const SAVE_DELAY: u64 = 1_500_000;

const FUNCTIONS: usize = 0;
const GRAPH: usize = 1;
const SPACE: usize = 3;

struct App {
    tabs: Tabs,
    functions: Functions,
    graph: Graph,
    table: Table,
    space: View,
    space_changed: bool,
    row: usize,
    editing: Option<usize>,
    row_menu: Option<usize>,
    angle: Angle,
    changed_at: Option<u64>,
}

fn main() -> u32 {
    let angle = Angle::from_setting(librecalc_abi::setting(setting::ANGLE_UNIT).unwrap_or(0));
    let saved = saved::load().unwrap_or_else(|| Saved {
        functions: Vec::new(),
        window: Graph::default_window(),
        start: "0".into(),
        step: "1".into(),
    });
    let functions = Functions::new(saved.functions, angle);
    let (texts, camera) = saved::load_space().unwrap_or_default();
    let mut app = App {
        tabs: Tabs {
            selected: FUNCTIONS,
            active: true,
        },
        functions,
        graph: Graph::new(saved.window),
        table: Table::new(saved.start, saved.step),
        space: View::new(texts, camera, angle),
        space_changed: false,
        row: 0,
        editing: None,
        row_menu: None,
        angle,
        changed_at: None,
    };
    graphite_ui::run(|ui| frame(ui, &mut app))
}

impl App {
    fn rows(&self) -> Vec<usize> {
        let items = &self.functions.items;
        (0..NAMES.len())
            .filter(|&index| !items[index].text.is_empty() || self.editing == Some(index))
            .collect()
    }

    fn unused(&self) -> Option<usize> {
        let mut items = self.functions.items.iter();
        let blank = self
            .editing
            .is_some_and(|at| self.functions.items[at].text.is_empty());
        items
            .position(|item| item.text.is_empty())
            .filter(|_| !blank)
    }

    fn edit(&mut self, ui: &mut Ui, index: usize) {
        self.editing = Some(index);
        self.row = self.rows().iter().position(|&at| at == index).unwrap_or(0);
        if ui.focus != self.row {
            ui.set_focus(self.row);
        }
    }

    fn save(&mut self) {
        let saved = Saved {
            functions: self
                .functions
                .items
                .iter()
                .map(|item| (item.text.clone(), item.visible))
                .collect(),
            window: self.graph.window,
            start: self.table.start_text.clone(),
            step: self.table.step_text.clone(),
        };
        saved::save(&saved);
        if self.space_changed {
            saved::save_space(&self.space.texts(), &self.space.camera);
            self.space_changed = false;
        }
        self.changed_at = None;
    }

    fn enter(&mut self, ui: &mut Ui) {
        self.tabs.active = true;
        match self.tabs.selected {
            FUNCTIONS => ui.set_focus(self.row),
            GRAPH => self.graph.enter(&self.functions),
            SPACE => self.space.enter(ui),
            _ => {}
        }
    }

    fn leave(&mut self) {
        self.tabs.active = false;
        self.save();
    }
}

fn frame(ui: &mut Ui, app: &mut App) {
    let s = Lang::current();
    let mut changed = false;
    if app.tabs.active {
        let leave = match app.tabs.selected {
            FUNCTIONS => functions_keys(ui, app),
            GRAPH => app.graph.keys(ui, &app.functions, &mut changed),
            SPACE => {
                let leave = app.space.keys(ui, &mut changed);
                app.space_changed |= changed;
                leave
            }
            _ => app.table.keys(ui, &app.functions),
        };
        if leave {
            app.leave();
        }
    }

    ui.status_bar(s.t("apps.grapher"));
    let tabs = s.list("grapher.tabs");
    let active = app.tabs.active;
    ui.tabs(tabs, &mut app.tabs);
    if !active && app.tabs.active {
        app.enter(ui);
    } else if active && !app.tabs.active {
        app.save();
    }
    let inside = app.tabs.active;
    match app.tabs.selected {
        FUNCTIONS => functions_screen(ui, app, &mut changed),
        GRAPH => app.graph.show(ui, &app.functions, inside, &mut changed),
        SPACE => app.space.show(ui),
        _ => app.table.show(ui, &app.functions, inside),
    }
    // After the graph, whose search may just have ended.
    let hints: Vec<(&str, &str)> = match app.tabs.selected {
        _ if !inside => [
            ("←→", "grapher.tabs_hint"),
            ("OK", "grapher.open"),
            ("Back", "grapher.quit"),
        ]
        .into(),
        FUNCTIONS if app.editing.is_none() => {
            [("OK", "grapher.new"), ("Back", "grapher.back_tabs")].into()
        }
        FUNCTIONS => [
            ("OK", "grapher.options"),
            ("EXE", "grapher.next"),
            ("Back", "grapher.back_tabs"),
        ]
        .into(),
        GRAPH => app.graph.hints(),
        SPACE => app.space.hints(),
        _ => app.table.hints(&app.functions),
    };
    let hints: Vec<(&str, &str)> = hints
        .into_iter()
        .map(|(key, action)| (key, s.t(action)))
        .collect();
    ui.hints(&hints);

    app.graph.menus(ui, &app.functions, app.angle, &mut changed);
    app.table.menu(ui, &mut changed);
    let mut moved = false;
    app.space.menus(ui, &mut moved);
    app.space_changed |= moved;
    changed |= moved;
    row_menu(ui, app, &mut changed);

    let now = librecalc_abi::uptime().unwrap_or(0);
    if changed {
        app.changed_at = Some(now);
    }
    if let Some(at) = app.changed_at {
        let due = at + SAVE_DELAY;
        if now >= due || ui.leaving() {
            app.save();
        } else {
            ui.repaint_after((due - now) / 1000 + 1);
        }
    }
}

fn functions_keys(ui: &mut Ui, app: &mut App) -> bool {
    if app.row_menu.is_some() {
        return false;
    }
    let rows = app.rows();
    app.row = ui.focus.min(rows.len());
    if ui.take(Key::Back) || (app.row == 0 && ui.take(Key::Up)) {
        app.editing = None;
        return true;
    }
    match rows.get(app.row) {
        Some(&index) => {
            if app.editing != Some(index) {
                app.edit(ui, index);
            }
            let filled = !app.functions.items[index].text.is_empty();
            if ui.take(Key::OK) && filled {
                app.row_menu = Some(index);
            } else if ui.take(Key::EXE) && filled {
                app.row += 1;
                ui.set_focus(app.row);
            }
        }
        None => {
            app.editing = None;
            let start = ui.take(Key::OK) || ui.take(Key::EXE) || ui.typing();
            if let Some(index) = app.unused().filter(|_| start) {
                app.edit(ui, index);
            }
        }
    }
    false
}

fn problem_text(problem: &Problem) -> String {
    let s = Lang::current();
    match problem {
        Problem::Syntax => s.t("grapher.syntax").into(),
        Problem::Unknown(name) => s.t("grapher.unknown").replace("{name}", name),
        Problem::TooComplex => s.t("grapher.too_complex").into(),
        Problem::Circular => s.t("grapher.circular").into(),
        Problem::Undefined(index) => s.t("grapher.undefined").replace("{name}", NAMES[*index]),
    }
}

fn functions_screen(ui: &mut Ui, app: &mut App, changed: &mut bool) {
    let s = Lang::current();
    let theme = ui.theme;
    let mut edited = None;
    let (rows, unused) = (app.rows(), app.unused());
    let functions = &app.functions;
    ui.column()
        .scroll()
        .grow(1)
        .padding(10, 4)
        .gap(4)
        .show(|ui| {
            for index in rows {
                let (item, label) = (&functions.items[index], functions.label(index));
                let shown = functions.plotted(index) || functions.curve(index).is_some();
                let swatch = if shown { CURVES[index] } else { theme.track };
                ui.row().gap(8).align(Align::Center).show(|ui| {
                    ui.column().width(4).height(24).radius(2).background(swatch);
                    ui.column().grow(1).gap(2).show(|ui| {
                        ui.math_field(&label, "", &item.text)
                            .on_change(|text| edited = Some((index, text)));
                        if let Some(problem) = &item.problem {
                            ui.text(&problem_text(problem))
                                .font(Font::Small)
                                .color(RED_500);
                        } else if !item.visible && !item.text.is_empty() {
                            ui.text(s.t("grapher.hidden"))
                                .font(Font::Small)
                                .color(theme.secondary);
                        }
                    });
                });
            }
            if unused.is_some() {
                ui.row().gap(8).align(Align::Center).show(|ui| {
                    ui.column()
                        .width(4)
                        .height(24)
                        .radius(2)
                        .background(theme.track);
                    ui.row()
                        .focusable()
                        .background(theme.surface)
                        .radius(10)
                        .padding(10, 8)
                        .grow(1)
                        .show(|ui| _ = ui.text(s.t("grapher.new")).color(theme.secondary));
                });
            }
        });
    if let Some((index, text)) = edited {
        app.functions.set_text(index, text);
        *changed = true;
    }
}

fn row_menu(ui: &mut Ui, app: &mut App, changed: &mut bool) {
    let Some(index) = app.row_menu else { return };
    let s = Lang::current();
    let toggle = s.t(if app.functions.items[index].visible {
        "grapher.hide"
    } else {
        "grapher.show"
    });
    let item = &app.functions.items[index];
    let shown = item.problem.is_none() && !item.text.is_empty();
    let items = [s.t("grapher.see_graph"), toggle, s.t("grapher.clear")];
    let items = &items[usize::from(!shown)..];
    let title = app.functions.title(index);
    let Some(picked) = picker(ui, &title, items, 1) else {
        return;
    };
    app.row_menu = None;
    match picked.map(|picked| picked + usize::from(!shown)) {
        Some(1) => app.functions.toggle(index),
        Some(2) => {
            app.functions.set_text(index, String::new());
            app.editing = None;
        }
        Some(_) => {
            if !app.functions.items[index].visible {
                app.functions.toggle(index);
            }
            app.save();
            app.tabs.selected = GRAPH;
            app.graph.select(index);
            app.enter(ui);
            return;
        }
        None => return,
    }
    *changed = true;
}

/// A panel of buttons from the bottom, in `columns`. Some(Some(index)) when one is picked,
/// Some(None) when it is closed with Back.
pub(crate) fn picker(
    ui: &mut Ui,
    title: &str,
    items: &[&str],
    columns: i16,
) -> Option<Option<usize>> {
    let (surface, track, secondary) = (ui.theme.surface, ui.theme.track, ui.theme.secondary);
    let (mut picked, mut back) = (None, false);
    ui.overlay(Align::End)
        .background(surface)
        .radius(16)
        .padding(14, 12)
        .gap(8)
        .show(|ui| {
            ui.theme.surface = track;
            ui.text(title).font(Font::SmallStrong).color(secondary);
            ui.grid(columns).gap(6).show(|ui| {
                for (index, item) in items.iter().enumerate() {
                    ui.button(item).on_click(|| picked = Some(index));
                }
            });
            back = ui.take(Key::Back);
        });
    ui.theme.surface = surface;
    picked.map(Some).or(back.then_some(None))
}
