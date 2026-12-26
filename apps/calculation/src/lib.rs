// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

use librecalc_i18n::Lang;
use n0120_hardware::{
    Rect,
    keyboard::{InputMode, Key},
};

extern crate alloc;

mod saved;

use alloc::{format, string::String, vec::Vec};
use graphite_ui::{
    Command, Icon, Shape, Theme,
    color::*,
    editor::{self, Editor, Item, Style},
    shared,
};
use librecalc_abi::setting;
use librecalc_eigenmath as eigenmath;
use librecalc_math::{AngleMode, MathErr};
use librecalc_numeric::{Notation, round_decimals};

librecalc_abi::app!(
    "apps.calculation",
    main,
    graphite_ui::app_icon(Icon::Calculator, AMBER_600)
);

const GAP: i16 = 4;

const TOOLBOX: [&[&str]; 6] = [
    &[
        "deriv(,x)",
        "deriv(,x,)",
        "int(,x,,)",
        "sum(,n,,)",
        "prod(,n,,)",
        "derivn(,x,)",
        "tangent(,x,)",
        "lim(,x,)",
        "lim(,x,inf)",
    ],
    &[
        "abs()", "arg()", "Re()", "Im()", "conj()", "polar()", "rect()",
    ],
    &[
        "gcd(,)", "lcm(,)", "comb(,)", "perm(,)", "!", "floor()", "ceil()",
    ],
    &["logb(,)", "root(,)", "sinh()", "cosh()", "tanh()", "abs()"],
    &[
        "simplify()",
        "expand()",
        "factor()",
        "solve(,x)",
        "int(,x)",
        "taylor(,x,)",
        "solve(,,x,y)",
        "rationalize()",
        "numerator()",
        "denominator()",
        "nroots(,x)",
        "subst(,x,)",
        "float()",
    ],
    &[
        "[[,],[,]]",
        "[[,,],[,,],[,,]]",
        "[,,]",
        "det()",
        "inv()",
        "transpose()",
        "dot(,)",
        "cross(,)",
        "trace()",
        "adj()",
        "unit()",
        "eigenval()",
    ],
];

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    None,
    Toolbox,
    Category(usize),
    Variables,
}

fn main() -> u32 {
    let items = Lang::En.lists("calculation.toolbox_items");
    assert!(
        items.len() == TOOLBOX.len()
            && items
                .iter()
                .zip(TOOLBOX)
                .all(|(labels, snippets)| labels.len() == snippets.len())
    );
    let angle = librecalc_abi::setting(setting::ANGLE_UNIT)
        .unwrap_or(0)
        .min(2) as usize;
    eigenmath::set_angle_mode([AngleMode::Rad, AngleMode::Deg, AngleMode::Grad][angle]);
    let mut history = saved::load_history();
    let mut heights = alloc::vec![None; history.len()];
    let mut variables = shared::variables();
    for (name, value) in &variables {
        let _ = eigenmath::assign(name, value);
    }
    if !variables.iter().any(|(name, _)| name == "Ans") {
        let _ = eigenmath::assign("Ans", "0");
    }
    let digits = librecalc_abi::setting(setting::PRECISION)
        .unwrap_or(10)
        .clamp(1, 14) as usize;
    let notation = match librecalc_abi::setting(setting::DISPLAY_MODE) {
        Ok(1) => Notation::Scientific,
        Ok(2) => Notation::Engineering,
        _ => Notation::Decimal,
    };
    // The calculation picked in the history, and which part: 0 its expression, 1 its result,
    // 2 its approximation.
    let (mut input, mut selected, mut menu) =
        (Editor::default(), None::<(usize, usize)>, Menu::None);
    let mut added = false;
    graphite_ui::run(|ui| {
        let s = Lang::current();
        let before = input.text();
        // The modifiers are held from their press to the next one: never `pressed` with the key they modify.
        let (shift, alpha) = (
            ui.held(Key::ShiftOn),
            ui.held(Key::AlphaOn) || ui.held(Key::AlphaLock),
        );
        let mut calculate = false;
        let inline = |row: usize| matches!(heights.get(row), Some(Some((_, true))));
        if menu != Menu::None {
            // The open menu takes the keys.
        } else if ui.take_cut() {
            match selected.and_then(|(row, at)| part(&history[row], at)) {
                Some(text) => shared::copy(text),
                None => {
                    if let Some(text) = input.cut() {
                        shared::copy(&text);
                    }
                }
            }
        } else if ui.take_copy() {
            match selected.and_then(|(row, at)| part(&history[row], at)) {
                Some(text) => shared::copy(text),
                None => shared::copy(&input.copy_text()),
            }
        } else if let Some(text) = ui.take_paste() {
            selected = None;
            input.paste(&text);
        } else if ui.take(Key::Back) {
            if input.root.is_empty() {
                ui.exit(0)
            } else {
                input = Editor::default()
            }
        } else if selected.is_none() && input.keys(ui) {
        } else if selected.is_some() && (ui.pressed(Key::Left) || ui.pressed(Key::Right)) {
            // ← → pick between the exact and approximate results.
            let right = ui.take(Key::Right);
            ui.take(Key::Left);
            if let Some((row, at)) = selected
                && inline(row)
            {
                let last = if history[row].2.is_empty() { 1 } else { 2 };
                let at = if right { at + 1 } else { at.saturating_sub(1) };
                selected = Some((row, at.min(last)));
            } else if let Some((row, 1 | 2)) = selected
                && !history[row].2.is_empty()
            {
                selected = Some((row, if right { 2 } else { 1 }));
            }
        } else if ui.take(Key::Left) {
            if shift {
                input.home(false)
            } else {
                input.horizontal(false)
            }
        } else if ui.take(Key::Right) {
            if shift {
                input.home(true)
            } else {
                input.horizontal(true)
            }
        } else if ui.take(Key::Up) {
            // Up and Down move in the expression, then through each calculation's result and
            // expression, as in Epsilon.
            selected = match selected {
                Some((row, at)) if inline(row) => Some(match row.checked_sub(1) {
                    Some(above) if inline(above) => (above, at.min(1)),
                    Some(above) => (above, 1),
                    None => (row, at),
                }),
                Some((row, 0)) => Some(row.checked_sub(1).map_or((0, 0), |row| (row, 1))),
                Some((row, _)) => Some((row, 0)),
                None if !input.vertical(true) => history.len().checked_sub(1).map(|row| (row, 1)),
                None => None,
            };
        } else if ui.take(Key::Down) {
            selected = match selected {
                Some((row, 0)) if !inline(row) => Some((row, 1)),
                Some((row, at)) => {
                    let at = if inline(row + 1) { at.min(1) } else { 0 };
                    Some((row + 1, at)).filter(|&(row, _)| row < history.len())
                }
                None => {
                    input.vertical(false);
                    None
                }
            };
        } else if ui.take(Key::OK) || ui.take(Key::EXE) {
            // The picked part goes in the input where the cursor is.
            match selected.take() {
                Some((row, at)) => {
                    if let Some(text) = part(&history[row], at) {
                        input.paste(&round_decimals(text, 14, Notation::Decimal));
                    }
                }
                None => calculate = true,
            }
        } else if !alpha && ui.take(Key::Backspace) {
            if selected.take().is_none() {
                input.backspace()
            }
        } else if !alpha && ui.take(Key::Toolbox) {
            menu = Menu::Toolbox;
        } else if !alpha && !shift && ui.take(Key::Var) {
            menu = Menu::Variables;
        } else if !alpha && ui.take(Key::XNT) {
            let next = match input.before() {
                Some('x') => "n",
                Some('n') => "t",
                _ => "x",
            };
            if next != "x" {
                input.backspace()
            }
            input.type_str(next);
        } else {
            while let Some(typed) = ui.typed(InputMode::Math) {
                if input.root.is_empty() && ["+", "*", "/", "^"].contains(&typed) {
                    input.type_str("Ans");
                }
                input.type_str(typed);
            }
        }

        if calculate && !input.root.is_empty() {
            let latest = shared::variables();
            for (name, value) in &latest {
                if !variables.contains(&(name.clone(), value.clone())) {
                    let _ = eigenmath::assign(name, value);
                }
            }
            variables = latest;
            let line = input.text();
            let line = line.trim();
            let (expr, name) = match line
                .split_once("->")
                .map(|(expr, name)| (expr.trim(), name.trim()))
            {
                Some((expr, name)) if matches!(name.as_bytes(), [b'A'..=b'Z']) => {
                    (expr, Some(name))
                }
                _ => (line, None),
            };
            let eval = |text: &str| {
                let mut out = [0; 1024];
                eigenmath::eval(text, &mut out)
                    .map(|length| String::from_utf8_lossy(&out[..length]).into_owned())
            };
            let result = eval(expr)
                .or_else(|error| match error {
                    MathErr::Overflow => eval(&format!("float({expr})")).map_err(|_| error),
                    _ => Err(error),
                })
                .map_err(|error| error as usize - 1);
            let approx = result
                .as_ref()
                .ok()
                .filter(|exact| {
                    librecalc_numeric::parse_float(exact).is_err() && !exact.contains('[')
                })
                .filter(|exact| !eigenmath::has_variables(exact))
                .and_then(|exact| {
                    eval(&format!("float({exact})"))
                        .ok()
                        .filter(|approx| approx != exact)
                })
                .unwrap_or_default();
            if let Ok(exact) = &result {
                for name in core::iter::once("Ans").chain(name) {
                    // A value Eigenmath can't read back, like `x = 2, y = 3`, isn't stored:
                    // this app and the others keep the same, previous value.
                    if eigenmath::assign(name, exact).is_err() {
                        continue;
                    }
                    variables.retain(|(saved, _)| saved != name);
                    variables.push((String::from(name), exact.clone()));
                    shared::set_variable(name, exact);
                }
            }
            if history.len() == 12 {
                _ = history.remove(0);
                heights.remove(0);
            }
            history.push((String::from(line), result, approx));
            heights.push(None);
            saved::save_history(&history);
            (input, added) = (Editor::default(), !added);
        }

        ui.status_bar(&format!(
            "{}  [{}]",
            s.t("apps.calculation"),
            ["RAD", "DEG", "GRAD"][angle]
        ));
        let theme = ui.theme;
        if menu == Menu::None {
            ui.focus = selected.map_or(history.len(), |(row, _)| row);
        }
        ui.column().grow(1).padding(6, 4).show(|ui| {
            ui.column().scroll().grow(1).gap(GAP).show(|ui| {
                ui.spacer();
                let rise = ui.animate(if added { 100 } else { 0 }, 300);
                let rise = if added { rise } else { 100 - rise };
                let mut top = 0;
                for (row, entry) in history.iter().enumerate() {
                    let picked = selected.filter(|&(picked, _)| picked == row);
                    let known = heights[row];
                    // Only what can be seen is laid out: 12 long results don't fit in memory.
                    let seen =
                        picked.is_some() || known.is_none_or(|(height, _)| ui.in_view(top, height));
                    let mut card = seen.then(|| {
                        Card::new(
                            entry,
                            picked.map(|(_, at)| at),
                            (digits, notation),
                            s,
                            theme,
                        )
                    });
                    let measured = card.as_ref().map(|card| (card.height, card.inline));
                    let (height, inline) = measured.or(known).unwrap_or_default();
                    heights[row] = Some((height, inline));
                    if picked.is_none() && !ui.in_view(top, height) {
                        card = None;
                    }
                    // The newest one grows from nothing, its bottom hidden under the input.
                    let shown = if row + 1 == history.len() {
                        (i32::from(height) * i32::from(rise) / 100) as i16
                    } else {
                        height
                    };
                    top += shown + GAP;
                    let Some(card) = card else {
                        ui.shapes(308, shown, Vec::new()).focusable();
                        continue;
                    };
                    let mut node = ui.shapes(308, shown, card.shapes).radius(10).focusable();
                    if row + 1 == history.len() {
                        node = node.look(union(card.boxes[2], card.boxes[1]));
                    }
                    // The focus box goes around the picked part.
                    if let Some((_, at)) = picked {
                        let part = card.boxes[at];
                        node.highlight(Rect {
                            x: part.x - 5,
                            y: part.y - 3,
                            width: part.width + 10,
                            height: part.height + 6,
                        });
                    }
                }
                ui.math_editor("", "", &input);
            });
        });

        let opened = menu;
        match menu {
            Menu::None => {}
            Menu::Toolbox => ui
                .menu(
                    s.t("calculation.toolbox"),
                    s.list("calculation.toolbox_categories"),
                )
                .on_change(|picked| {
                    menu = picked.map_or(Menu::None, Menu::Category);
                }),
            Menu::Category(index) => ui
                .menu(
                    s.list("calculation.toolbox_categories")[index],
                    s.lists("calculation.toolbox_items")[index],
                )
                .on_change(|picked| {
                    menu = Menu::None;
                    if picked.is_none() {
                        menu = Menu::Toolbox;
                    }
                    if let Some(snippet) = picked.map(|item| TOOLBOX[index][item]) {
                        input.type_str(snippet);
                        for _ in snippet
                            .find([',', ')', ']'])
                            .map_or("", |start| &snippet[start..])
                            .chars()
                        {
                            input.horizontal(false);
                        }
                    }
                }),
            Menu::Variables => {
                let names = shared::VARIABLES;
                ui.menu(s.t("calculation.variables"), &names)
                    .on_change(|picked| {
                        menu = Menu::None;
                        if let Some(name) = picked {
                            input.type_str(names[name])
                        }
                    });
            }
        }
        match (opened, menu) {
            (Menu::Toolbox, Menu::Category(_)) => ui.set_focus(0),
            (Menu::Category(index), Menu::Toolbox) => ui.set_focus(history.len() + 1 + index),
            _ => {}
        }
        // Typing deselects the history row.
        if input.text() != before {
            selected = None;
        }
    })
}

struct Card {
    shapes: Vec<Command>,
    boxes: [Rect; 3],
    height: i16,
    inline: bool,
}

impl Card {
    fn new(
        (expr, result, approx): &saved::Entry,
        selected: Option<usize>,
        (digits, notation): (usize, Notation),
        s: Lang,
        theme: Theme,
    ) -> Self {
        let style = |text, input| Style {
            text,
            faint: theme.secondary,
            accent: theme.accent,
            input,
        };
        let color = |at| match selected == Some(at) {
            true => theme.focus_text,
            false => theme.text,
        };
        let shown = |text: &str| {
            // The exact result stays as it is, except when it is only a number: 123456 is 1.23456·10^(5).
            let whole = notation != Notation::Decimal
                && text
                    .trim_start_matches('-')
                    .bytes()
                    .all(|byte| byte.is_ascii_digit());
            let decimal = if whole { ".0" } else { "" };
            round_decimals(&format!("{text}{decimal}"), digits, notation)
        };
        let mut result = match result {
            Ok(exact) => editor::parse(&shown(exact)),
            Err(error) => {
                let message = s.list("calculation.errors").get(*error).copied();
                message.unwrap_or("?").chars().map(Item::Char).collect()
            }
        };
        // Where the approximation starts.
        let split = result.len();
        if !approx.is_empty() {
            result.push(Item::Char('≈'));
            result.extend(editor::parse(&shown(approx)));
        }
        // Lines that fit the card, in the color of part `at`.
        let lines = |items: &[Item], at, input| {
            let ranges = editor::wrap(items, 288, &style(0, input));
            let style = style(color(at), input);
            let lines = ranges
                .into_iter()
                .map(|range| (range.clone(), editor::draw(&items[range], None, &style)));
            lines.collect::<Vec<_>>()
        };
        let large = graphite_ui::large_text();
        let pad = if large { 4 } else { 8 };
        let expression = lines(&editor::parse(expr), 0, true);
        let lines = lines(&result, 1, false);
        let widest = lines.iter().map(|(_, line)| line.width).max().unwrap_or(0);
        let x = (298 - widest).max(10);
        let (left, right) = match (&expression[..], &lines[..]) {
            ([(_, left)], [(_, right)]) if large && left.width + 20 <= x => {
                let tallest = left.height.max(right.height);
                let left = (tallest - left.height) / 2;
                (left, Some((tallest - right.height) / 2))
            }
            _ => (0, None),
        };
        // The expression on the left, then the result on the right, with where each
        // of the three parts is for the focus box.
        let (mut shapes, mut boxes, mut y) = (Vec::new(), [Rect::default(); 3], pad + left);
        for (_, line) in expression {
            boxes[0] = union(
                boxes[0],
                Rect {
                    x: 10,
                    y,
                    ..line_size(&line)
                },
            );
            shapes.extend(editor::moved(line.shapes, 10, y));
            y += line.height + 2;
        }
        let under = y;
        if let Some(right) = right {
            y = pad + right;
        }
        for (range, mut line) in lines {
            // Each character is a shape: the approximation is what follows the exact
            // result.
            let exact = &result[range.start..split.clamp(range.start, range.end)];
            let exact = editor::draw(exact, None, &style(0, false)).width - 1;
            for shape in line.shapes.iter_mut().filter(|shape| shape.rect.x >= exact) {
                shape.color = color(2);
            }
            let size = line_size(&line);
            if range.start < split {
                boxes[1] = union(
                    boxes[1],
                    Rect {
                        x,
                        y,
                        width: exact,
                        ..size
                    },
                );
            }
            if range.end > split {
                let width = size.width - exact;
                boxes[2] = union(
                    boxes[2],
                    Rect {
                        x: x + exact,
                        y,
                        width,
                        ..size
                    },
                );
            }
            shapes.extend(editor::moved(line.shapes, x, y));
            y += line.height + 2;
        }
        let height = y.max(under) + pad - 2;
        let rect = Rect {
            x: 0,
            y: 0,
            width: 308,
            height,
        };
        let pill = Shape::Fill {
            radius: 10,
            alpha: 255,
        };
        shapes.insert(
            0,
            Command {
                rect,
                clip: rect,
                color: theme.surface,
                shape: pill,
            },
        );
        Card {
            shapes,
            boxes,
            height,
            inline: right.is_some(),
        }
    }
}

/// What a calculation gives the input: its expression (0), exact result (1) or approximation (2).
fn part((expr, result, approx): &saved::Entry, at: usize) -> Option<&str> {
    match at {
        0 => Some(expr),
        1 => result.as_deref().ok(),
        _ => Some(approx),
    }
}

fn line_size(line: &editor::Drawing) -> Rect {
    Rect {
        width: line.width,
        height: line.height,
        ..Rect::default()
    }
}

/// The smallest rectangle around both; an empty `a` counts as nothing.
fn union(a: Rect, b: Rect) -> Rect {
    if a.width == 0 {
        return b;
    }
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}
