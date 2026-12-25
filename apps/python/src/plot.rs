// SPDX-License-Identifier: GPL-3.0-only

use crate::{canvas, console};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use graphite_ui::color::{BLACK, NEUTRAL_200, NEUTRAL_700, WHITE};
use graphite_ui::{Command, Font, Shape};
use librecalc_numeric::Float;
use n0120_hardware::Rect;
use n0120_hardware::keyboard::Key;

const WIDTH: f32 = canvas::WIDTH as f32;
const HEIGHT: f32 = canvas::HEIGHT as f32;
const AREA: Rect = Rect {
    x: 0,
    y: 0,
    width: canvas::WIDTH as i16,
    height: canvas::HEIGHT as i16,
};
const ARROW_LENGTH: f32 = 10.0;
const ARROW_HALF_WIDTH: f32 = 4.5;

#[repr(C)]
struct Item {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    text: *const c_void,
    e: f32,
    color: u16,
    kind: u8,
}

const SEGMENT: u8 = 0;
const ARROW: u8 = 1;
const DOT: u8 = 2;
const RECT: u8 = 3;
const LABEL: u8 = 4;

#[repr(C)]
struct Plot {
    items: *const Item,
    count: usize,
    xmin: f32,
    xmax: f32,
    ymin: f32,
    ymax: f32,
    axes: u8,
    grid: u8,
}

unsafe extern "C" {
    fn lc_plot_text(text: *const c_void, length: *mut usize) -> *const u8;
}

#[derive(Clone, Copy)]
struct View {
    xmin: f32,
    xmax: f32,
    ymin: f32,
    ymax: f32,
}

impl View {
    fn x(&self, x: f32) -> f32 {
        (x - self.xmin) / (self.xmax - self.xmin) * (WIDTH - 1.0)
    }

    fn y(&self, y: f32) -> f32 {
        (self.ymax - y) / (self.ymax - self.ymin) * (HEIGHT - 1.0)
    }

    fn pan(&mut self, dx: f32, dy: f32) {
        let (width, height) = (self.xmax - self.xmin, self.ymax - self.ymin);
        (self.xmin, self.xmax) = (self.xmin + dx * width, self.xmax + dx * width);
        (self.ymin, self.ymax) = (self.ymin + dy * height, self.ymax + dy * height);
    }

    fn zoom(&mut self, factor: f32) {
        let (x, y) = ((self.xmin + self.xmax) / 2.0, (self.ymin + self.ymax) / 2.0);
        let (half_width, half_height) = (
            (self.xmax - self.xmin) * factor / 2.0,
            (self.ymax - self.ymin) * factor / 2.0,
        );
        // Closer in, floats have no values left between the edges; further out, they end.
        let fits = |half: f32, center: f32| {
            let half = libm::fabsf(half);
            half > (f32::EPSILON * libm::fabsf(center) * 8.0).max(f32::MIN_POSITIVE) && half < 1e37
        };
        if factor > 1.0 && libm::fabsf(half_width).max(libm::fabsf(half_height)) < 1e37
            || fits(half_width, x) && fits(half_height, y)
        {
            *self = View {
                xmin: x - half_width,
                xmax: x + half_width,
                ymin: y - half_height,
                ymax: y + half_height,
            };
        }
    }
}

fn pixel(value: f32) -> i16 {
    if value.is_nan() {
        0
    } else {
        value.clamp(-8000.0, 8000.0) as i16
    }
}

fn fill(x: i16, y: i16, width: i16, height: i16, color: u16, radius: u16) -> Command {
    Command {
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        clip: AREA,
        color,
        shape: Shape::Fill { radius, alpha: 255 },
    }
}

fn clip_segment(
    mut x0: f32,
    mut y0: f32,
    mut x1: f32,
    mut y1: f32,
) -> Option<(f32, f32, f32, f32)> {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, x0 + 4.0),
        (dx, WIDTH + 4.0 - x0),
        (-dy, y0 + 4.0),
        (dy, HEIGHT + 4.0 - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                low = low.max(t);
            } else {
                high = high.min(t);
            }
        }
    }
    if low > high || !low.is_finite() || !high.is_finite() {
        return None;
    }
    (x0, y0, x1, y1) = (x0 + low * dx, y0 + low * dy, x0 + high * dx, y0 + high * dy);
    Some((x0, y0, x1, y1))
}

fn line(x0: f32, y0: f32, x1: f32, y1: f32, color: u16) -> Option<Command> {
    if ![x0, y0, x1, y1].iter().all(|value| value.is_finite()) {
        return None;
    }
    let (x0, y0, x1, y1) = clip_segment(x0, y0, x1, y1)?;
    let ((x0, y0), (x1, y1)) = if x0 <= x1 {
        ((x0, y0), (x1, y1))
    } else {
        ((x1, y1), (x0, y0))
    };
    let (first, last) = (libm::floorf(x0) as i32, libm::floorf(x1) as i32);
    let slope = if x1 - x0 > 1e-6 {
        (y1 - y0) / (x1 - x0)
    } else {
        0.0
    };
    let mut spans = Vec::with_capacity((last - first + 1) as usize);
    for column in first..=last {
        let (start, end) = ((column as f32).max(x0), (column as f32 + 1.0).min(x1));
        let (a, b) = if first == last {
            (y0, y1)
        } else {
            (y0 + (start - x0) * slope, y0 + (end - x0) * slope)
        };
        let (top, bottom) = (
            libm::floorf(a.min(b)) as i32,
            libm::floorf(a.max(b)) as i32 + 1,
        );
        spans.push((top, bottom));
    }
    columns(first, &spans, 2, color)
}

fn columns(left: i32, spans: &[(i32, i32)], width: u8, color: u16) -> Option<Command> {
    let top = spans.iter().map(|span| span.0).min()?;
    let bottom = spans.iter().map(|span| span.1).max()?;
    let runs = spans
        .iter()
        .map(|&(start, end)| ((start - top) as i16, (end - top) as i16))
        .collect();
    Some(Command {
        rect: Rect {
            x: left as i16,
            y: top as i16,
            width: spans.len() as i16 + i16::from(width),
            height: (bottom - top + 1) as i16,
        },
        clip: AREA,
        color,
        shape: Shape::Columns {
            runs,
            width,
            alpha: 255,
        },
    })
}

fn triangle(points: [(f32, f32); 3], color: u16) -> Option<Command> {
    if points
        .iter()
        .any(|&(x, y)| !x.is_finite() || !y.is_finite() || x.abs() > 4000.0 || y.abs() > 4000.0)
    {
        return None;
    }
    let left = libm::floorf(points.iter().map(|p| p.0).fold(f32::MAX, f32::min)) as i32;
    let right = libm::ceilf(points.iter().map(|p| p.0).fold(f32::MIN, f32::max)) as i32;
    let mut spans = Vec::new();
    for column in left..=right {
        let x = column as f32 + 0.5;
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for i in 0..3 {
            let ((ax, ay), (bx, by)) = (points[i], points[(i + 1) % 3]);
            if (ax <= x && x <= bx) || (bx <= x && x <= ax) {
                let y = if (bx - ax).abs() < 1e-6 {
                    ay.min(by)
                } else {
                    ay + (x - ax) / (bx - ax) * (by - ay)
                };
                let y_end = if (bx - ax).abs() < 1e-6 {
                    ay.max(by)
                } else {
                    y
                };
                top = top.min(y);
                bottom = bottom.max(y_end);
            }
        }
        spans.push(if top <= bottom {
            (libm::roundf(top) as i32, libm::roundf(bottom) as i32)
        } else {
            (1, 0)
        });
    }
    if spans.iter().all(|span| span.0 > span.1) {
        return None;
    }
    let top = spans
        .iter()
        .filter(|span| span.0 <= span.1)
        .map(|span| span.0)
        .min()?;
    let spans: Vec<_> = spans
        .into_iter()
        .map(|span| {
            if span.0 > span.1 {
                (top + 1, top)
            } else {
                span
            }
        })
        .collect();
    columns(left, &spans, 1, color)
}

fn tick_step(range: f32, count: f32) -> f32 {
    let raw = libm::fabsf(range) / count;
    let power = libm::powf(10.0, libm::floorf(libm::log10f(raw)));
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|&step| step >= raw)
        .unwrap_or(10.0 * power);
    step.max(f32::MIN_POSITIVE)
}

fn tick_label(value: f32, step: f32) -> String {
    let decimals = (-libm::floorf(libm::log10f(step))).clamp(0.0, 6.0) as usize;
    let value = if libm::fabsf(value) < step / 1000.0 {
        0.0
    } else {
        value
    };
    if libm::fabsf(value) >= 1e6 || (value != 0.0 && libm::fabsf(value) < 1e-4) {
        let magnitude = |value| libm::floorf(libm::log10f(value));
        let digits = magnitude(libm::fabsf(value)) - magnitude(step);
        let digits = digits.clamp(0.0, 6.0) as usize;
        format!("{:.digits$e}", Float(f64::from(value)))
    } else {
        format!("{:.decimals$}", Float(f64::from(value)))
    }
}

fn text(text: String, x: f32, y: f32, color: u16) -> Command {
    let size = graphite_ui::text_size(&text, Font::Small);
    let rect = Rect {
        x: pixel(x),
        y: pixel(y),
        ..size
    };
    Command {
        rect,
        clip: AREA,
        color,
        shape: Shape::Text(text, Font::Small),
    }
}

fn ticks(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> {
    let (low, high) = (from.min(to), from.max(to));
    let first = libm::ceilf(low / step);
    (0..64)
        .map(move |i| (first + i as f32) * step)
        .take_while(move |&value| value <= high)
}

fn axes(
    view: &View,
    grid: bool,
    axes: bool,
    commands: &mut Vec<Command>,
    labels: &mut Vec<Command>,
) {
    let x_step = tick_step(view.xmax - view.xmin, 8.0);
    let y_step = tick_step(view.ymax - view.ymin, 6.0);
    if grid {
        for x in ticks(view.xmin, view.xmax, x_step) {
            commands.push(fill(
                pixel(libm::roundf(view.x(x))),
                0,
                1,
                AREA.height,
                NEUTRAL_200,
                0,
            ));
        }
        for y in ticks(view.ymin, view.ymax, y_step) {
            commands.push(fill(
                0,
                pixel(libm::roundf(view.y(y))),
                AREA.width,
                1,
                NEUTRAL_200,
                0,
            ));
        }
    }
    if !axes {
        return;
    }
    let label_height = graphite_ui::text_size("0", Font::Small).height as f32;
    let row = libm::roundf(view.y(0.0)).clamp(0.0, HEIGHT - 1.0);
    let column = libm::roundf(view.x(0.0)).clamp(0.0, WIDTH - 1.0);
    commands.push(fill(0, row as i16, AREA.width, 1, NEUTRAL_700, 0));
    commands.push(fill(column as i16, 0, 1, AREA.height, NEUTRAL_700, 0));
    let labels_below = row + 4.0 + label_height <= HEIGHT;
    for x in ticks(view.xmin, view.xmax, x_step) {
        let at = libm::roundf(view.x(x));
        commands.push(fill(pixel(at), pixel(row - 2.0), 1, 5, NEUTRAL_700, 0));
        if libm::fabsf(at - column) < 2.0 {
            continue;
        }
        let label = tick_label(x, x_step);
        let width = graphite_ui::text_size(&label, Font::Small).width as f32;
        let left = (at - width / 2.0).clamp(1.0, WIDTH - width - 1.0);
        let top = if labels_below {
            row + 4.0
        } else {
            row - 3.0 - label_height
        };
        labels.push(text(label, left, top, NEUTRAL_700));
    }
    let labels_right = column < 40.0;
    for y in ticks(view.ymin, view.ymax, y_step) {
        let at = libm::roundf(view.y(y));
        commands.push(fill(pixel(column - 2.0), pixel(at), 5, 1, NEUTRAL_700, 0));
        if libm::fabsf(at - row) < 2.0 {
            continue;
        }
        let label = tick_label(y, y_step);
        let width = graphite_ui::text_size(&label, Font::Small).width as f32;
        let left = if labels_right {
            column + 5.0
        } else {
            column - 5.0 - width
        };
        let top = (at - label_height / 2.0).clamp(0.0, HEIGHT - label_height);
        labels.push(text(label, left, top, NEUTRAL_700));
    }
}

fn arrow_head(item: &Item, view: &View) -> Option<Command> {
    let (x0, y0, x1, y1) = (
        view.x(item.a),
        view.y(item.b),
        view.x(item.c),
        view.y(item.d),
    );
    let length = libm::hypotf(x1 - x0, y1 - y0);
    if length.is_nan() || length <= 0.5 {
        return None;
    }
    let half_width = if item.e > 0.0 {
        let scale = ((WIDTH - 1.0) / libm::fabsf(view.xmax - view.xmin)
            + (HEIGHT - 1.0) / libm::fabsf(view.ymax - view.ymin))
            / 2.0;
        (item.e * scale / 2.0).clamp(1.0, 200.0)
    } else {
        ARROW_HALF_WIDTH
    };
    let head = if item.e > 0.0 {
        half_width * 3.0
    } else {
        ARROW_LENGTH
    };
    let (ux, uy) = ((x1 - x0) / length, (y1 - y0) / length);
    let (bx, by) = (x1 - ux * head, y1 - uy * head);
    triangle(
        [
            (x1, y1),
            (bx - uy * half_width, by + ux * half_width),
            (bx + uy * half_width, by - ux * half_width),
        ],
        item.color,
    )
}

fn item_commands(item: &Item, view: &View, strip: Rect, mut push: impl FnMut(Command)) {
    let (x, y) = (view.x(item.a), view.y(item.b));
    let (top, bottom) = (f32::from(strip.y), f32::from(strip.y + strip.height));
    let seen = |low: f32, high: f32| low < bottom + 3.0 && high > top - 3.0;
    match item.kind {
        SEGMENT | ARROW => {
            let (x1, y1) = (view.x(item.c), view.y(item.d));
            if seen(y.min(y1), y.max(y1)) {
                line(x, y, x1, y1, item.color).map(&mut push);
            }
            if item.kind == ARROW {
                arrow_head(item, view).map(&mut push);
            }
        }
        DOT if x.is_finite() && seen(y - 4.0, y + 4.0) => {
            let corner = |at| pixel(libm::roundf(at) - 3.0);
            push(fill(corner(x), corner(y), 7, 7, item.color, 3));
        }
        RECT if [item.a, item.b, item.c, item.d]
            .iter()
            .all(|v| v.is_finite()) =>
        {
            let (left, right) = (libm::roundf(x), libm::roundf(view.x(item.b)));
            let (top, bottom) = (libm::roundf(view.y(item.c)), libm::roundf(view.y(item.d)));
            let (left, right) = (pixel(left.min(right)), pixel(left.max(right)));
            let (top, bottom) = (pixel(top.min(bottom)), pixel(top.max(bottom)));
            let width = right - left;
            let width = if width > 3 { width - 1 } else { width.max(1) }; // a gap between bins
            push(fill(left, top, width, (bottom - top).max(1), item.color, 0));
        }
        _ => {}
    }
}

fn label(item: &Item, view: &View) -> Option<Command> {
    let (x, y) = (view.x(item.a), view.y(item.b));
    if item.kind != LABEL || !x.is_finite() || !y.is_finite() {
        return None;
    }
    let mut length = 0;
    let data = unsafe { lc_plot_text(item.text, &mut length) };
    let bytes = if length == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(data, length) }
    };
    let label = String::from_utf8_lossy(bytes).into_owned();
    let line_height = graphite_ui::text_size("A", Font::Small).height as f32;
    Some(text(label, x, y - line_height, BLACK))
}

/// Draws strip by strip and item by item: the commands of a full plot don't fit in memory.
fn draw(plot: &Plot, items: &[Item], view: &View) {
    const ROWS: i16 = 16;
    let (mut behind, mut in_front) = (Vec::new(), Vec::new());
    axes(
        view,
        plot.grid != 0,
        plot.axes != 0,
        &mut behind,
        &mut in_front,
    );
    let mut pixels = alloc::vec![WHITE; AREA.width as usize * ROWS as usize];
    for y in (0..AREA.height).step_by(ROWS as usize) {
        let strip = Rect {
            y,
            height: ROWS.min(AREA.height - y),
            ..AREA
        };
        let pixels = &mut pixels[..AREA.width as usize * strip.height as usize];
        pixels.fill(WHITE);
        graphite_ui::draw(&behind, pixels, strip);
        for item in items {
            item_commands(item, view, strip, |command| {
                graphite_ui::draw(&[command], pixels, strip)
            });
        }
        for command in items.iter().filter_map(|item| label(item, view)) {
            graphite_ui::draw(&[command], pixels, strip);
        }
        graphite_ui::draw(&in_front, pixels, strip);
        let area = Rect {
            y: y + canvas::TOP as i16,
            ..strip
        };
        let _ = librecalc_abi::display_push_rect(area, pixels);
    }
}

fn next_key(held: &mut u64, since: &mut u64) -> u8 {
    const REPEATING: u64 = 1 << Key::Left as u8
        | 1 << Key::Right as u8
        | 1 << Key::Up as u8
        | 1 << Key::Down as u8
        | 1 << Key::Plus as u8
        | 1 << Key::Minus as u8;
    loop {
        let repeating = *held & REPEATING;
        let wait = if repeating != 0 { 60_000 } else { 1_000_000 };
        let keys = librecalc_abi::wait_event(*held, wait).unwrap_or(*held);
        let pressed = keys & !*held;
        *held = keys;
        let now = librecalc_abi::uptime().unwrap_or(0);
        if pressed != 0 {
            *since = now;
            return pressed.trailing_zeros() as u8;
        }
        if keys & REPEATING != 0 && keys == repeating && now.saturating_sub(*since) >= 350_000 {
            *since = now - 280_000;
            return keys.trailing_zeros() as u8;
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_plot_show(plot: *const Plot) {
    let plot = unsafe { &*plot };
    let items = if plot.count == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(plot.items, plot.count) }
    };
    let mut view = View {
        xmin: plot.xmin,
        xmax: plot.xmax,
        ymin: plot.ymin,
        ymax: plot.ymax,
    };
    let finite = [view.xmin, view.xmax, view.ymin, view.ymax]
        .iter()
        .all(|value| value.is_finite());
    if !finite || view.xmax == view.xmin || view.ymax == view.ymin {
        view = View {
            xmin: 0.0,
            xmax: 1.0,
            ymin: 0.0,
            ymax: 1.0,
        };
    }
    let background = console::STYLE.with(|style| style.theme.background);
    let _ = librecalc_abi::display_fill_rect(
        Rect {
            x: 0,
            y: 0,
            width: AREA.width,
            height: canvas::TOP as i16,
        },
        background.into(),
    );
    let (mut held, mut since) = (librecalc_abi::wait_event(0, 0).unwrap_or(0), 0);
    loop {
        draw(plot, items, &view);
        let key = next_key(&mut held, &mut since);
        match key {
            k if k == Key::Left as u8 => view.pan(-0.125, 0.0),
            k if k == Key::Right as u8 => view.pan(0.125, 0.0),
            k if k == Key::Up as u8 => view.pan(0.0, 0.125),
            k if k == Key::Down as u8 => view.pan(0.0, -0.125),
            k if k == Key::Plus as u8 => view.zoom(2.0 / 3.0),
            k if k == Key::Minus as u8 => view.zoom(1.5),
            k if k == Key::Back as u8 || k == Key::OK as u8 || k == Key::EXE as u8 => break,
            _ => {}
        }
    }
    crate::port::wait_release(1 << Key::Back as u8 | 1 << Key::OK as u8 | 1 << Key::EXE as u8);
    canvas::stop();
    console::draw_live(None);
}
