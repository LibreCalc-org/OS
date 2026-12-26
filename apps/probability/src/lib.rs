// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod law;
mod saved;

use alloc::{format, string::String, vec::Vec};
use graphite_plot::{Plot, Window, tick_label, tick_step, ticks};
use graphite_ui::{Align, Command, FINE, Font, Icon, Shape, Ui, color::*, text_size};
use law::{Distribution, Invalid, Kind, Law};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, Names};
use n0120_hardware::{Rect, keyboard::Key};
use saved::Inputs;

librecalc_abi::app!(
    "apps.probability",
    main,
    graphite_ui::app_icon(Icon::ChartBellCurve, AMBER_600)
);

const COLOR: u16 = AMBER_600;
const GRAPH: (i16, i16) = (320, 170);
const LOWER: usize = 0;
const UPPER: usize = 1;
const CHANCE: usize = 2;
const PICTURE: (i16, i16) = (36, 22);
const BARS: f64 = 120.0;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Laws,
    Parameters,
    Calculation,
}

type Outcome = Result<(f64, (f64, f64)), String>;

fn evaluate(text: &str) -> Option<f64> {
    match text.trim() {
        "∞" => return Some(f64::INFINITY),
        "-∞" | "−∞" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let setting = librecalc_abi::setting(librecalc_abi::setting::ANGLE_UNIT).unwrap_or(0);
    let angle = Angle::from_setting(setting);
    let constant = |name: &str| {
        graphite_ui::shared::variable(name)
            .and_then(|text| librecalc_numeric::value_of(&text, angle))
    };
    let names = Names {
        variables: &[],
        functions: &[],
        constant: Some(&constant),
    };
    let text = graphite_ui::shared::expand(text);
    let expr = librecalc_numeric::parse(&text, &names, angle).ok()?;
    Some(expr.eval(&[])).filter(|value| value.is_finite())
}

fn distribution(inputs: &Inputs) -> Result<Distribution, Invalid> {
    let law = Law::ALL[inputs.law];
    let texts = &inputs.parameters[inputs.law];
    let mut values = [0.0; 2];
    for (index, value) in values.iter_mut().enumerate().take(law.parameters().len()) {
        *value = evaluate(&texts[index]).ok_or(Invalid::Number(index))?;
    }
    Distribution::new(law, values)
}

fn message(s: Lang, law: Law, invalid: Invalid) -> String {
    let name = |index: usize| law.parameters()[index].0;
    let (key, index) = match invalid {
        Invalid::Number(index) => ("probability.number", index),
        Invalid::Positive(index) => ("probability.positive", index),
        Invalid::Integer(index) => ("probability.integer", index),
        Invalid::Probability(index) => ("probability.probability", index),
        Invalid::Order => ("probability.order", 0),
    };
    s.t(key).replace("{}", name(index))
}

fn summary(law: Law, texts: &[String; 2]) -> String {
    let parts: Vec<String> = law
        .parameters()
        .iter()
        .zip(texts)
        .map(|(p, text)| format!("{}={text}", p.0))
        .collect();
    parts.join(", ")
}

fn view(d: &Distribution) -> Window {
    let (low, high) = (d.quantile(0.0005), d.quantile(0.9995));
    let margin = if d.law.discrete() {
        (0.05 * (high - low)).max(1.0)
    } else {
        (0.08 * (high - low)).max(1e-9)
    };
    let mut window = Window::new(low - margin, high + margin, 0.0, 1.0);
    let mut heights: Vec<f64> = (0..GRAPH.0)
        .map(|column| window.x_at(f64::from(column), GRAPH.0))
        .map(|x| d.density(if d.law.discrete() { libm::round(x) } else { x }))
        .filter(|y| y.is_finite())
        .collect();
    librecalc_numeric::sort_f64(&mut heights);
    // Densities that go to infinity (χ² with k < 2) are cut, so the rest still shows.
    let top = heights.last().copied().unwrap_or(1.0);
    let usual = heights.get(heights.len() * 9 / 10).copied().unwrap_or(top);
    let top = if top > 0.0 { top.min(4.0 * usual) } else { 1.0 };
    (window.y_min, window.y_max) = (-0.32 * top, 1.12 * top);
    window
}

fn draw(plot: &mut Plot, d: &Distribution, region: (f64, f64), muted: u16) {
    let Window { x_min, x_max, .. } = plot.window;
    let inside = |x: f64| x >= region.0 && x <= region.1;
    if !d.law.discrete() {
        let density = &mut |x| d.density(x);
        plot.fill_under(COLOR, 90, density, region.0.max(x_min), region.1.min(x_max));
        plot.curve(COLOR, density);
        return;
    }
    let (first, last) = (libm::ceil(x_min), libm::floor(x_max));
    if last - first <= BARS {
        for k in (0..=(last - first) as i32).map(|i| first + f64::from(i)) {
            let color = if inside(k) { COLOR } else { NEUTRAL_500 };
            let y = d.density(k);
            if y > 0.0 {
                rounded_bar(plot, color, k, y);
            }
        }
        return;
    }
    let (w, h) = (plot.width, plot.height);
    let zero = plot.window.row(0.0, h);
    let (mut shaded, mut rest) = (plot.runs(), plot.runs());
    for column in 0..w {
        let k = libm::round(plot.window.x_at(f64::from(column), w));
        let runs = if inside(k) { &mut shaded } else { &mut rest };
        plot.add_run(
            runs,
            i32::from(column),
            plot.window.row(d.density(k), h),
            zero,
        );
    }
    plot.push_runs(muted, 150, rest, 1);
    plot.push_runs(COLOR, 255, shaded, 1);
}

/// The x axis and its numbers, drawn over the density. There is no y axis: as on the NumWorks,
/// the shape matters more than the density's values, and it would cover the bars.
fn x_axis(plot: &mut Plot, discrete: bool) {
    let Window { x_min, x_max, .. } = plot.window;
    let (w, h, colors) = (plot.width, plot.height, plot.colors);
    let row = libm::round(plot.window.row(0.0, h)) as i16;
    plot.rect(
        Rect {
            x: 0,
            y: row,
            width: w,
            height: 1,
        },
        colors.axis,
        255,
    );
    let step = tick_step(x_min, x_max, f64::from(w) / 60.0);
    let step = if discrete { libm::ceil(step) } else { step };
    for x in ticks(x_min, x_max, step) {
        let column = libm::round(plot.window.column(x, w)) as i16;
        let text = tick_label(x, step);
        let size = text_size(&text, Font::Small);
        plot.rect(
            Rect {
                x: column,
                y: row,
                width: 1,
                height: 3,
            },
            colors.axis,
            255,
        );
        let left = column - size.width / 2;
        if left >= 0 && left + size.width <= w {
            plot.text_at(&text, left, row + 4, Font::Small, colors.label);
        }
    }
}

fn default_bounds(d: &Distribution, window: &Window, inputs: &mut Inputs) {
    let step = tick_step(window.x_min, window.x_max, 20.0);
    let step = if d.law.discrete() {
        libm::ceil(step)
    } else {
        step
    };
    let (low, high) = d.support();
    let quantiles = (d.quantile(0.5), d.quantile(0.8413));
    let (mut a, mut b) = quantiles;
    for digit in 0..if d.law.discrete() { 1 } else { 4 } {
        let step = step / libm::pow(10.0, f64::from(digit));
        a = libm::round(quantiles.0 / step) * step;
        b = libm::round(quantiles.1 / step) * step;
        if a > low && b < high && a < b {
            break;
        }
    }
    inputs.a = librecalc_numeric::format(a, 14);
    inputs.b = librecalc_numeric::format(b, 14);
}

fn calculate(s: Lang, d: &Distribution, inputs: &Inputs) -> Outcome {
    let bound = |text: &str, name: &str| match evaluate(text) {
        Some(value) if d.law.discrete() => Ok(law::whole(value)),
        Some(value) => Ok(value),
        None => Err(s.t("probability.number").replace("{}", name)),
    };
    let kind = Kind::ALL[inputs.kind];
    let (low, high) = (f64::NEG_INFINITY, f64::INFINITY);
    match kind {
        Kind::Between => {
            let (a, b) = (bound(&inputs.a, "a")?, bound(&inputs.b, "b")?);
            Ok((d.probability(kind, a, b), (a, b)))
        }
        Kind::AtMost | Kind::AtLeast => {
            let a = bound(&inputs.a, "a")?;
            let region = if kind == Kind::AtMost {
                (low, a)
            } else {
                (a, high)
            };
            Ok((d.probability(kind, a, 0.0), region))
        }
    }
}

fn invert(s: Lang, d: &Distribution, inputs: &mut Inputs, unknown: usize) -> Outcome {
    let kind = Kind::ALL[inputs.kind];
    let a = evaluate(&inputs.a).unwrap_or(f64::NAN);
    let p = evaluate(&inputs.p).filter(|p| (0.0..=1.0).contains(p));
    let Some(p) = p else {
        return Err(s.t("probability.probability").replace("{}", "P"));
    };
    let bound = if unknown == LOWER && kind == Kind::Between {
        d.lower(evaluate(&inputs.b).unwrap_or(f64::NAN), p)
    } else {
        d.bound(kind, a, p)
    };
    if bound.is_nan() {
        return Err(s.t("probability.impossible").into());
    }
    let text = librecalc_numeric::format(bound, 8);
    match kind {
        Kind::Between if unknown != LOWER => inputs.b = text,
        _ => inputs.a = text,
    }
    calculate(s, d, inputs)
}

fn picture(ui: &mut Ui, kind: Kind, (width, height): (i16, i16)) {
    let base = f64::from(height - 2);
    let (low, high) = match kind {
        Kind::AtMost => (f64::NEG_INFINITY, 0.6),
        Kind::Between => (-0.75, 0.75),
        Kind::AtLeast => (-0.6, f64::INFINITY),
    };
    let rect = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let step = 4.8 / f64::from(width);
    let run = |column: i16, chosen: bool| {
        let x = (f64::from(column) + 0.5) * step - 2.4;
        let bell = libm::exp(-1.1 * x * x);
        let border = [low, high]
            .iter()
            .any(|edge| libm::fabs(x - edge) < 0.6 * step);
        if border || (x >= low && x <= high) != chosen {
            return [1, 0, 0, 0];
        }
        let top = base - (base - 1.0) * bell;
        let soft = 0.5 * (1.0 + libm::fabs(2.2 * x * bell * (base - 1.0) * step));
        [top - soft, (top + soft).min(base), base, base].map(|row| libm::round(row * FINE) as i16)
    };
    let shape = |color: u16, alpha: u8, chosen: bool| Command {
        rect,
        clip: rect,
        color,
        shape: Shape::Smooth {
            runs: (0..width).map(|column| run(column, chosen)).collect(),
            alpha,
        },
    };
    let secondary = ui.theme.secondary;
    let line = Command {
        rect: Rect {
            y: height - 2,
            height: 1,
            ..rect
        },
        clip: rect,
        color: secondary,
        shape: Shape::Fill {
            radius: 0,
            alpha: 255,
        },
    };
    let commands = [shape(secondary, 110, false), shape(COLOR, 255, true), line];
    ui.shapes(width, height, commands.into());
}

fn rounded_bar(plot: &mut Plot, color: u16, k: f64, y: f64) {
    let (center, top) = plot.pixel(k, y);
    let (next, bottom) = plot.pixel(k + 1.0, 0.0);
    let width = (libm::round((next - center) * 0.42) as i16).clamp(1, 14);
    let (top, bottom) = (libm::round(top) as i16, libm::round(bottom) as i16);
    let height = (bottom - top).max(1);
    let radius = (width / 2).min(height / 2);
    let rect = Rect {
        x: libm::round(center - f64::from(width) / 2.0) as i16,
        y: bottom - height,
        width,
        height,
    };
    let foot = Rect {
        y: rect.y + radius,
        height: height - radius,
        ..rect
    };
    for (rect, radius) in [(rect, radius as u16), (foot, 0)] {
        let shape = Shape::Fill { radius, alpha: 255 };
        plot.push(Command {
            rect,
            clip: rect,
            color,
            shape,
        });
    }
}

fn rounded(text: &str, room: i16) -> String {
    let fits = |text: &str| text_size(text, Font::Body).width <= room;
    let value = evaluate(text).filter(|value| value.is_finite());
    let Some(value) = value.filter(|_| !fits(text)) else {
        return text.into();
    };
    let shorter = (1..=9)
        .rev()
        .map(|digits| librecalc_numeric::format(value, digits));
    let fitting = shorter.into_iter().find(|text| fits(text));
    fitting.unwrap_or_else(|| text.into())
}

fn cell(
    ui: &mut Ui,
    width: i16,
    name: &str,
    text: &mut String,
    editing: &mut Option<usize>,
) -> (bool, bool) {
    let (mut changed, mut closed) = (false, false);
    ui.column().width(width).show(|ui| {
        let (place, theme) = (ui.next_focus(), ui.theme);
        let focused = place == ui.focus;
        if focused && (ui.take(Key::OK) || ui.take(Key::EXE)) {
            closed = *editing == Some(place);
            *editing = (!closed).then_some(place);
            ui.select_all = !closed;
        }
        let open = focused && *editing == Some(place);
        ui.locked = !open;
        if open {
            ui.theme.surface = NEUTRAL_200;
            ui.theme.text = NEUTRAL_900;
            ui.theme.accent = BLACK;
        } else if focused && ui.take_copy() {
            graphite_ui::shared::copy(text);
        }
        if open {
            changed = field(ui, "", name, text);
        } else {
            field(ui, "", name, &mut rounded(text, width - 13));
        }
        if open {
            for key in [Key::Left, Key::Right, Key::Up, Key::Down] {
                ui.take(key);
            }
        }
        (ui.locked, ui.theme) = (false, theme);
    });
    (changed, closed)
}

fn field(ui: &mut Ui, label: &str, placeholder: &str, text: &mut String) -> bool {
    let mut changed = false;
    ui.math_field(label, placeholder, text).on_change(|next| {
        *text = next;
        changed = true;
    });
    changed
}

fn shown(outcome: &Outcome) -> String {
    let value = outcome.as_ref().map(|outcome| outcome.0);
    value.map_or(String::new(), |value| librecalc_numeric::format(value, 7))
}

fn main() -> u32 {
    let mut inputs = Inputs::load();
    let mut screen = Screen::Laws;
    let mut start = true;
    let mut current = Distribution::new(Law::Normal, [0.0, 1.0]).ok();
    let mut window = Window::default();
    let mut outcome: Outcome = Err(String::new());
    let mut menu = false;
    let mut editing = None;
    let mut recent = [LOWER, UPPER];

    graphite_ui::run(|ui| {
        let s = Lang::current();
        let names = s.list("probability.laws");
        let theme = ui.theme;
        if start {
            start = false;
            ui.set_focus(inputs.law);
        }
        if ui.leaving() {
            inputs.save();
        }
        if editing.is_some() && ui.take(Key::Back) {
            editing = None;
        }
        if ui.take(Key::Back) {
            inputs.save();
            match screen {
                Screen::Laws => return ui.exit(0),
                Screen::Parameters => {
                    screen = Screen::Laws;
                    ui.transition(false);
                    ui.set_focus(inputs.law);
                }
                Screen::Calculation => {
                    screen = Screen::Parameters;
                    ui.transition(false);
                }
            }
        }
        let law = Law::ALL[inputs.law];

        match screen {
            Screen::Laws => {
                ui.status_bar(s.t("apps.probability"));
                let mut picked = None;
                ui.column()
                    .scroll()
                    .grow(1)
                    .padding(10, 4)
                    .gap(4)
                    .show(|ui| {
                        for (index, &law) in Law::ALL.iter().enumerate() {
                            let (section, icon) = if law.discrete() {
                                ("probability.discrete", Icon::Sigma)
                            } else {
                                ("probability.continuous", Icon::ChartBellCurve)
                            };
                            if index == 0 || law.discrete() && !Law::ALL[index - 1].discrete() {
                                ui.text(s.t(section))
                                    .font(Font::SmallStrong)
                                    .color(theme.secondary);
                            }
                            let parameters = summary(law, &inputs.parameters[index]);
                            ui.list_row(icon, names[index], &parameters)
                                .on_click(|| picked = Some(index));
                        }
                    });
                if let Some(index) = picked {
                    if index != inputs.law {
                        inputs.law = index;
                        inputs.a.clear();
                        inputs.b.clear();
                    }
                    inputs.save();
                    screen = Screen::Parameters;
                    ui.transition(true);
                }
            }
            Screen::Parameters => {
                ui.status_bar(&format!(
                    "{} - {}",
                    names[inputs.law],
                    s.t("probability.parameters")
                ));
                let count = law.parameters().len();
                let mut next = ui.focus < count && (ui.take(Key::OK) || ui.take(Key::EXE));
                let check = distribution(&inputs);
                ui.column()
                    .scroll()
                    .grow(1)
                    .padding(10, 4)
                    .gap(4)
                    .show(|ui| {
                        for (index, &(name, description, _)) in law.parameters().iter().enumerate()
                        {
                            ui.text(s.t(description))
                                .font(Font::Small)
                                .color(theme.secondary);
                            let text = &mut inputs.parameters[inputs.law][index];
                            field(ui, &format!("{name} ="), "", text);
                        }
                        if let Err(invalid) = check {
                            ui.row()
                                .padding(4, 4)
                                .gap(8)
                                .align(Align::Center)
                                .show(|ui| {
                                    ui.icon(Icon::TriangleAlert).size(16).color(COLOR);
                                    ui.text(&message(s, law, invalid))
                                        .font(Font::Small)
                                        .color(theme.secondary);
                                });
                        }
                        ui.button(s.t("probability.next")).on_click(|| next = true);
                    });
                if let (true, Ok(d)) = (next, distribution(&inputs)) {
                    window = view(&d);
                    if inputs.a.is_empty() || inputs.b.is_empty() {
                        default_bounds(&d, &window, &mut inputs);
                    }
                    current = Some(d);
                    outcome = calculate(s, &d, &inputs);
                    inputs.p = shown(&outcome);
                    inputs.save();
                    screen = Screen::Calculation;
                    ui.transition(true);
                    ui.set_focus(1);
                }
            }
            Screen::Calculation => {
                let Some(d) = current else { return };
                let parameters = summary(law, &inputs.parameters[inputs.law]);
                ui.status_bar(&format!("{} ({parameters})", names[inputs.law]));
                let kind = Kind::ALL[inputs.kind];
                let (mut changed, mut closed, mut edited) = (false, false, None);
                let mut plot = Plot::blank(GRAPH.0, GRAPH.1, window, &theme);
                let region = outcome.as_ref().map_or((1.0, 0.0), |outcome| outcome.1);
                draw(&mut plot, &d, region, theme.secondary);
                x_axis(&mut plot, d.law.discrete());
                let note = match &outcome {
                    Err(error) => error.as_str(),
                    Ok(_) => "",
                };
                plot.text_at(note, 10, 4, Font::Small, theme.secondary);
                ui.shapes(GRAPH.0, GRAPH.1, plot.finish());
                ui.spacer();
                ui.tight = true;
                ui.row()
                    .padding(5, 5)
                    .gap(4)
                    .align(Align::Center)
                    .show(|ui| {
                        let row = ui.row().focusable().background(theme.surface).radius(10);
                        let row = row.padding(4, 6).gap(2).align(Align::Center);
                        let response = row.show(|ui| {
                            picture(ui, kind, PICTURE);
                            ui.text("▼").font(Font::Small).color(theme.secondary);
                        });
                        menu |= response.clicked;
                        let between = kind == Kind::Between;
                        let width = if between { 50 } else { 88 };
                        match kind {
                            Kind::AtMost => ui.text("P(X≤"),
                            Kind::Between => ui.text("P("),
                            Kind::AtLeast => ui.text("P(X≥"),
                        };
                        if cell(ui, width, "a", &mut inputs.a, &mut editing).0 {
                            edited = Some(LOWER);
                        }
                        if between {
                            ui.text("≤X≤");
                            if cell(ui, width, "b", &mut inputs.b, &mut editing).0 {
                                edited = Some(UPPER);
                            }
                        }
                        ui.text(")=");
                        let width = if between { 78 } else { 86 };
                        let typed;
                        (typed, closed) = cell(ui, width, "P", &mut inputs.p, &mut editing);
                        if typed {
                            edited = Some(CHANCE);
                        }
                    });
                ui.tight = false;
                if menu {
                    let mut picked = None;
                    let mut back = false;
                    ui.overlay(Align::End)
                        .background(theme.surface)
                        .radius(16)
                        .padding(14, 12)
                        .show(|ui| {
                            ui.grid(3).gap(8).show(|ui| {
                                for (index, &kind) in Kind::ALL.iter().enumerate() {
                                    ui.column()
                                        .focusable()
                                        .background(theme.track)
                                        .radius(10)
                                        .padding(8, 8)
                                        .align(Align::Center)
                                        .show(|ui| picture(ui, kind, (76, 46)))
                                        .on_click(|| picked = Some(index));
                                }
                            });
                            back = ui.take(Key::Back);
                        });
                    if let Some(index) = picked {
                        (inputs.kind, changed) = (index, true);
                        recent = [LOWER, UPPER];
                    }
                    menu = picked.is_none() && !back;
                }
                if let Some(edited) = edited {
                    if recent[1] != edited {
                        recent = [recent[1], edited];
                    }
                    let unknown = match kind {
                        Kind::Between => LOWER + UPPER + CHANCE - recent[0] - recent[1],
                        _ if edited == CHANCE => LOWER,
                        _ => CHANCE,
                    };
                    if unknown == CHANCE {
                        changed = true;
                    } else {
                        outcome = invert(s, &d, &mut inputs, unknown);
                    }
                }
                if closed && outcome.is_ok() {
                    inputs.p = shown(&outcome);
                }
                if changed {
                    outcome = calculate(s, &d, &inputs);
                    inputs.p = shown(&outcome);
                }
            }
        }
    })
}
