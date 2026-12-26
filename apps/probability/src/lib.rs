// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod law;
mod saved;

use alloc::{format, string::String, vec::Vec};
use graphite_plot::{Plot, Window, tick_label, tick_step, ticks};
use graphite_ui::{Align, Font, Icon, Ui, color::*, text_size};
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
const GRAPH: (i16, i16) = (300, 84);
const DIGITS: usize = 10;
const BARS: f64 = 120.0;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Laws,
    Parameters,
    Calculation,
}

type Outcome = Result<(f64, (f64, f64)), String>;

fn evaluate(text: &str) -> Option<f64> {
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
    let expr = librecalc_numeric::parse(text, &names, angle).ok()?;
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
            let (color, alpha) = if inside(k) {
                (COLOR, 255)
            } else {
                (muted, 150)
            };
            let y = d.density(k);
            if y > 0.0 {
                plot.bar(color, alpha, (k - 0.35, 0.0), (k + 0.35, y));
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
        Some(value) if d.law.discrete() && name != "p" => Ok(law::whole(value)),
        Some(value) => Ok(value),
        None => Err(s.t("probability.number").replace("{}", name)),
    };
    let kind = Kind::ALL[inputs.kind];
    let (low, high) = (f64::NEG_INFINITY, f64::INFINITY);
    match kind {
        Kind::Inverse => {
            let p = bound(&inputs.p, "p")?;
            if !(0.0..=1.0).contains(&p) {
                return Err(s.t("probability.probability").replace("{}", "p"));
            }
            let a = d.quantile(p);
            Ok((a, (low, a)))
        }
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

fn field(ui: &mut Ui, label: &str, placeholder: &str, text: &mut String) -> bool {
    let mut changed = false;
    ui.math_field(label, placeholder, text).on_change(|next| {
        *text = next;
        changed = true;
    });
    changed
}

fn bound(ui: &mut Ui, name: &str, text: &mut String) -> bool {
    let mut changed = false;
    ui.column()
        .grow(1)
        .show(|ui| changed = field(ui, "", name, text));
    changed
}

fn main() -> u32 {
    let mut inputs = Inputs::load();
    let mut screen = Screen::Laws;
    let mut start = true;
    let mut current = Distribution::new(Law::Normal, [0.0, 1.0]).ok();
    let mut window = Window::default();
    let mut outcome: Outcome = Err(String::new());
    let mut menu = false;
    let mut stored = false;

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
                    stored = false;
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
                let mut changed = false;
                let mut on_type = false;
                ui.column().grow(1).padding(10, 4).gap(4).show(|ui| {
                    let kinds = s.list("probability.kinds");
                    let row = ui
                        .row()
                        .focusable()
                        .background(theme.surface)
                        .radius(10)
                        .padding(10, 4)
                        .gap(6)
                        .align(Align::Center)
                        .show(|ui| {
                            ui.icon(Icon::ChartBellCurve).size(16).color(COLOR);
                            ui.text(s.t("probability.type"))
                                .font(Font::Small)
                                .color(theme.secondary);
                            ui.spacer();
                            ui.text(&format!("<  {}  >", kinds[inputs.kind]))
                                .font(Font::SmallStrong);
                        });
                    on_type = row.focused;
                    if row.focused && ui.take(Key::Down) {
                        ui.set_focus(1);
                    }
                    if row.clicked {
                        menu = true;
                    } else if row.focused {
                        let count = kinds.len();
                        let step = if ui.take(Key::Right) {
                            1
                        } else if ui.take(Key::Left) {
                            count - 1
                        } else {
                            0
                        };
                        if step != 0 {
                            inputs.kind = (inputs.kind + step) % count;
                            changed = true;
                        }
                    }
                    let kind = Kind::ALL[inputs.kind];

                    let mut plot = Plot::blank(GRAPH.0, GRAPH.1, window, &theme);
                    let region = outcome.as_ref().map_or((1.0, 0.0), |outcome| outcome.1);
                    draw(&mut plot, &d, region, theme.secondary);
                    x_axis(&mut plot, d.law.discrete());
                    ui.shapes(GRAPH.0, GRAPH.1, plot.finish());

                    ui.row().gap(4).align(Align::Center).show(|ui| {
                        match kind {
                            Kind::AtMost | Kind::AtLeast => {
                                ui.text(if kind == Kind::AtMost {
                                    "P(X ≤"
                                } else {
                                    "P(X ≥"
                                });
                                changed |= bound(ui, "a", &mut inputs.a);
                            }
                            Kind::Between => {
                                ui.text("P(");
                                changed |= bound(ui, "a", &mut inputs.a);
                                ui.text("≤ X ≤");
                                changed |= bound(ui, "b", &mut inputs.b);
                            }
                            Kind::Inverse => {
                                ui.text("P(X ≤ a) =");
                                changed |= bound(ui, "p", &mut inputs.p);
                            }
                        }
                        if kind != Kind::Inverse {
                            ui.text(") =");
                        }
                    });

                    let result = outcome
                        .as_ref()
                        .ok()
                        .map(|outcome| librecalc_numeric::format(outcome.0, DIGITS));
                    let response = ui
                        .row()
                        .focusable()
                        .background(theme.surface)
                        .radius(10)
                        .padding(10, 8)
                        .gap(6)
                        .align(Align::Center)
                        .show(|ui| match (&result, &outcome) {
                            (Some(result), _) => {
                                let name = if kind == Kind::Inverse { "a =" } else { "P =" };
                                ui.text(name).color(theme.secondary);
                                ui.text(result).font(Font::BodyStrong);
                                ui.spacer();
                                let finite = matches!(outcome, Ok((value, _)) if value.is_finite());
                                let hint = if !finite {
                                    return;
                                } else if stored {
                                    "probability.stored"
                                } else {
                                    "probability.to_ans"
                                };
                                ui.text(s.t(hint)).font(Font::Small).color(theme.secondary);
                            }
                            (None, Err(error)) => {
                                _ = ui.text(error).font(Font::Small).color(theme.secondary)
                            }
                            (None, Ok(_)) => {}
                        });
                    if let (true, Some(result)) = (response.focused, &result) {
                        if ui.take_copy() {
                            graphite_ui::shared::copy(result);
                        }
                        if response.clicked && matches!(outcome, Ok((v, _)) if v.is_finite()) {
                            graphite_ui::shared::set_variable("Ans", result);
                            stored = true;
                        }
                    }
                });
                let hints: &[(&str, &str)] = if on_type {
                    &[
                        ("< >", s.t("probability.change")),
                        ("Back", s.t("probability.back")),
                    ]
                } else {
                    &[
                        ("^", s.t("probability.type")),
                        ("Back", s.t("probability.back")),
                    ]
                };
                ui.hints(hints);
                if menu {
                    ui.menu(s.t("probability.calculate"), s.list("probability.kinds"))
                        .on_change(|picked| {
                            menu = false;
                            if let Some(index) = picked {
                                inputs.kind = index;
                                changed = true;
                            }
                        });
                    if !menu {
                        inputs.save();
                    }
                }
                if changed {
                    outcome = calculate(s, &d, &inputs);
                    stored = false;
                }
            }
        }
    })
}
