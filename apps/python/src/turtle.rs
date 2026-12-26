// SPDX-License-Identifier: GPL-3.0-only

use crate::canvas;
use crate::port::Global;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use graphite_ui::Font;

const SIZE: i32 = 21;
const HALF: i32 = SIZE / 2;
const CENTER_X: f64 = (canvas::WIDTH / 2) as f64;
const CENTER_Y: f64 = (canvas::HEIGHT / 2) as f64;

const fn rgb(hex: u32) -> u16 {
    (hex >> 8 & 0xF800 | hex >> 5 & 0x07E0 | hex >> 3 & 0x001F) as u16
}
const SHELL: u16 = rgb(0x2E7D32);
const SHELL_INNER: u16 = rgb(0x43A047);
const SKIN: u16 = rgb(0x8BC34A);
const EYE: u16 = rgb(0x1B1B1B);

struct Shown {
    left: i32,
    top: i32,
    under: Vec<u16>,
}

static SHOWN: Global<Option<Shown>> = Global::new(None);

fn screen(x: f64, y: f64) -> (f64, f64) {
    (CENTER_X + x, CENTER_Y - y)
}

pub fn forget() {
    SHOWN.with(|shown| *shown = None);
}

fn sprite(u: f64, v: f64) -> Option<u16> {
    let inside = |cu: f64, cv: f64, ru: f64, rv: f64| {
        let (du, dv) = ((u - cu) / ru, (v - cv) / rv);
        du * du + dv * dv <= 1.0
    };
    if inside(7.0, 0.0, 2.6, 2.4) {
        let eye = inside(7.9, 1.1, 0.7, 0.7) || inside(7.9, -1.1, 0.7, 0.7);
        return Some(if eye { EYE } else { SKIN });
    }
    if inside(0.0, 0.0, 3.6, 2.9) {
        return Some(SHELL_INNER);
    }
    if inside(0.0, 0.0, 5.6, 4.7) {
        return Some(SHELL);
    }
    let leg = [(3.6, 4.6), (3.6, -4.6), (-3.4, 4.4), (-3.4, -4.4)]
        .iter()
        .any(|&(cu, cv)| inside(cu, cv, 1.8, 1.8));
    (leg || inside(-6.3, 0.0, 1.5, 1.0)).then_some(SKIN)
}

#[unsafe(no_mangle)]
extern "C" fn lc_turtle_hide() {
    if let Some(mut shown) = SHOWN.with(|shown| shown.take()) {
        canvas::push_rect(shown.left, shown.top, SIZE, SIZE, &mut shown.under);
    }
}

#[unsafe(no_mangle)]
extern "C" fn lc_turtle_show(x: f64, y: f64, heading: f64) {
    lc_turtle_hide();
    canvas::start();
    let (cx, cy) = screen(x, y);
    let (left, top) = (libm::round(cx) as i32 - HALF, libm::round(cy) as i32 - HALF);
    let mut under = vec![0; (SIZE * SIZE) as usize];
    canvas::pull_rect(left, top, SIZE, SIZE, &mut under);
    let mut pixels = under.clone();
    let (sin, cos) = libm::sincos(heading.to_radians());
    for row in 0..SIZE {
        for column in 0..SIZE {
            let (dx, up) = (f64::from(left + column) - cx, cy - f64::from(top + row));
            let (u, v) = (dx * cos + up * sin, up * cos - dx * sin);
            if let Some(color) = sprite(u, v) {
                pixels[(row * SIZE + column) as usize] = color;
            }
        }
    }
    canvas::push_rect(left, top, SIZE, SIZE, &mut pixels);
    SHOWN.with(|shown| *shown = Some(Shown { left, top, under }));
}

fn dot(x: f64, y: f64, width: i32, color: u16) {
    if width <= 2 {
        let offset = f64::from(width - 1) / 2.0;
        canvas::fill_rect(
            libm::round(x - offset) as i32,
            libm::round(y - offset) as i32,
            width,
            width,
            color,
        );
        return;
    }
    // An odd width has a pixel in its center, an even one the corner between four.
    let radius = f64::from(width) / 2.0;
    let odd = width % 2;
    let (x, y) = (libm::round(x) as i32, libm::round(y) as i32);
    for row in -(width / 2)..width / 2 + odd {
        let dy = f64::from(row) + f64::from(1 - odd) / 2.0;
        let half = libm::sqrt(radius * radius - dy * dy);
        let half = libm::round(half - f64::from(odd) / 2.0) as i32;
        canvas::fill_rect(x - half, y + row, 2 * half + odd, 1, color);
    }
}

#[unsafe(no_mangle)]
extern "C" fn lc_turtle_line(x0: f64, y0: f64, x1: f64, y1: f64, width: i32, color: u16) {
    canvas::start();
    let ((x0, y0), (x1, y1)) = (screen(x0, y0), screen(x1, y1));
    let steps = libm::ceil(libm::fmax(libm::fabs(x1 - x0), libm::fabs(y1 - y0))).max(1.0) as i32;
    let mut last = None;
    for step in 0..=steps {
        let t = f64::from(step) / f64::from(steps);
        let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        let pixel = (libm::round(x) as i32, libm::round(y) as i32);
        if last != Some(pixel) {
            dot(x, y, width, color);
            last = Some(pixel);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lc_turtle_clear() {
    canvas::clear();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lc_turtle_write(text: *const u8, length: usize, x: f64, y: f64, color: u16) {
    let bytes = if length == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(text, length) }
    };
    let text = String::from_utf8_lossy(bytes);
    let (x, y) = screen(x, y);
    let height = i32::from(graphite_ui::text_size("A", Font::Body).height);
    let (x, y) = (libm::round(x) as i32, libm::round(y) as i32);
    // The last line is the one at the turtle, as in CPython.
    for (index, line) in (1..).zip(text.rsplit('\n')) {
        canvas::draw_text(line, x, y - index * height, color, Font::Body);
    }
}
