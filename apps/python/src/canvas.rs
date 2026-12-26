// SPDX-License-Identifier: GPL-3.0-only
// kandinsky's drawing area: 320 × 222 pixels below an 18-pixel bar, as on Epsilon.

use crate::console;
use crate::port::Global;
use alloc::vec;
use alloc::vec::Vec;
use graphite_ui::{Command, Font, Shape};
use n0120_hardware::Rect;

pub const WIDTH: i32 = 320;
pub const HEIGHT: i32 = 222;
pub const TOP: i32 = 18;
// Epsilon's large font is 10 × 18: the characters are spaced like it, so that scripts line up.
const CHAR_WIDTH: i32 = 10;
const CHAR_HEIGHT: i32 = 18;
const TAB_CHARS: i32 = 4;
const WHITE: u16 = 0xFFFF;

static ACTIVE: Global<bool> = Global::new(false);

pub fn active() -> bool {
    ACTIVE.with(|active| *active)
}

pub fn start() {
    if active() {
        return;
    }
    ACTIVE.with(|active| *active = true);
    crate::turtle::forget();
    let background = console::STYLE.with(|style| style.theme.background);
    let _ = librecalc_abi::display_fill_rect(
        Rect {
            x: 0,
            y: 0,
            width: 320,
            height: TOP as i16,
        },
        background.into(),
    );
    let _ = librecalc_abi::display_fill_rect(
        Rect {
            x: 0,
            y: TOP as i16,
            width: WIDTH as i16,
            height: HEIGHT as i16,
        },
        WHITE.into(),
    );
}

pub fn finish() {
    if !active() {
        return;
    }
    crate::port::wait_any_key();
    stop();
}

pub fn stop() {
    if active() {
        let background = console::STYLE.with(|style| style.theme.background);
        let _ = librecalc_abi::display_fill_rect(screen(0, 0, WIDTH, HEIGHT), background.into());
    }
    ACTIVE.with(|active| *active = false);
    crate::turtle::forget();
}

pub fn clear() {
    start();
    fill_rect(0, 0, WIDTH, HEIGHT, WHITE);
}

fn clip(x: i32, y: i32, width: i32, height: i32) -> Option<(i32, i32, i32, i32)> {
    let (left, top) = (x.max(0), y.max(0));
    let (right, bottom) = (
        x.saturating_add(width).min(WIDTH),
        y.saturating_add(height).min(HEIGHT),
    );
    (left < right && top < bottom).then_some((left, top, right - left, bottom - top))
}

fn screen(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x: x as i16,
        y: (y + TOP) as i16,
        width: width as i16,
        height: height as i16,
    }
}

pub fn fill_rect(x: i32, y: i32, width: i32, height: i32, color: u16) {
    start();
    if let Some((x, y, width, height)) = clip(x, y, width, height) {
        let _ = librecalc_abi::display_fill_rect(screen(x, y, width, height), color.into());
    }
}

fn transfer(x: i32, y: i32, width: i32, height: i32, pixels: &mut [u16], push: bool) {
    let Some((left, top, clipped_width, clipped_height)) = clip(x, y, width, height) else {
        return;
    };
    let mut part = vec![0u16; (clipped_width * clipped_height) as usize];
    let rows = |part: &mut [u16], pixels: &mut [u16], to_part: bool| {
        for row in 0..clipped_height {
            let start = ((top - y + row) * width + left - x) as usize;
            let line = &mut part[(row * clipped_width) as usize..][..clipped_width as usize];
            let source = &mut pixels[start..][..clipped_width as usize];
            match to_part {
                true => line.copy_from_slice(source),
                false => source.copy_from_slice(line),
            }
        }
    };
    let area = screen(left, top, clipped_width, clipped_height);
    if push {
        rows(&mut part, pixels, true);
        let _ = librecalc_abi::display_push_rect(area, &part);
    } else {
        let _ = librecalc_abi::display_pull_rect(area, &mut part);
        rows(&mut part, pixels, false);
    }
}

pub fn push_rect(x: i32, y: i32, width: i32, height: i32, pixels: &mut [u16]) {
    start();
    transfer(x, y, width, height, pixels, true);
}

pub fn pull_rect(x: i32, y: i32, width: i32, height: i32, pixels: &mut [u16]) {
    transfer(x, y, width, height, pixels, false);
}

pub fn draw_text(text: &str, x: i32, y: i32, color: u16, font: Font) {
    start();
    let size = graphite_ui::text_size(text, font);
    let (width, height) = (i32::from(size.width), i32::from(size.height));
    let Some((left, top, width, height)) = clip(x, y, width, height) else {
        return;
    };
    let area = screen(left, top, width, height);
    let mut pixels: Vec<u16> = vec![0; (width * height) as usize];
    let _ = librecalc_abi::display_pull_rect(area, &mut pixels);
    let rect = Rect {
        x: x as i16,
        y: (y + TOP) as i16,
        ..size
    };
    let commands = [Command {
        rect,
        clip: area,
        color,
        shape: Shape::Text(text.into(), font),
    }];
    graphite_ui::draw(&commands, &mut pixels, area);
    let _ = librecalc_abi::display_push_rect(area, &pixels);
}

pub fn get_pixel(x: i32, y: i32) -> u16 {
    let mut pixel = [0];
    if clip(x, y, 1, 1).is_some() {
        let _ = librecalc_abi::display_pull_rect(screen(x, y, 1, 1), &mut pixel);
    }
    pixel[0]
}

// Handles `\n`, `\t` and `\r`.
pub fn draw_string(text: &str, x: i32, y: i32, color: u16, background: u16) {
    start();
    let (mut column, mut row) = (x, y);
    for line in text.split('\n') {
        if row >= HEIGHT {
            break;
        }
        for (index, run) in line.split('\t').enumerate() {
            if index > 0 {
                column = column.saturating_add(TAB_CHARS * CHAR_WIDTH);
            }
            let run = || run.chars().filter(|&character| character != '\r');
            let count = run().count() as i32;
            draw_run(run(), count, column, row, color, background);
            column = column.saturating_add(count * CHAR_WIDTH);
        }
        (column, row) = (0, row + CHAR_HEIGHT);
    }
}

fn draw_run(
    text: impl Iterator<Item = char>,
    count: i32,
    x: i32,
    y: i32,
    color: u16,
    background: u16,
) {
    let width = count.saturating_mul(CHAR_WIDTH);
    let Some((left, top, width, height)) = clip(x, y, width, CHAR_HEIGHT) else {
        return;
    };
    let area = screen(left, top, width, height);
    let mut commands = vec![Command {
        rect: area,
        clip: area,
        color: background,
        shape: Shape::Fill {
            radius: 0,
            alpha: 255,
        },
    }];
    let line_height = graphite_ui::text_size("A", Font::Body).height;
    let mut buffer = [0; 4];
    for (index, character) in text.enumerate() {
        let left = x.saturating_add(index as i32 * CHAR_WIDTH);
        if left <= -CHAR_WIDTH || left >= WIDTH {
            continue;
        }
        let glyph: &str = character.encode_utf8(&mut buffer);
        let size = graphite_ui::text_size(glyph, Font::Body);
        let rect = Rect {
            x: left as i16 + (CHAR_WIDTH as i16 - size.width) / 2,
            y: (y + TOP) as i16 + (CHAR_HEIGHT as i16 - line_height) / 2,
            ..size
        };
        commands.push(Command {
            rect,
            clip: area,
            color,
            shape: Shape::Text(glyph.into(), Font::Body),
        });
    }
    let mut pixels: Vec<u16> = vec![0; (width * height) as usize];
    graphite_ui::draw(&commands, &mut pixels, area);
    let _ = librecalc_abi::display_push_rect(area, &pixels);
}
