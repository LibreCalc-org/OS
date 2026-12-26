// SPDX-License-Identifier: GPL-3.0-only
use core::ffi::{CStr, c_char};
use n0120_hardware::Rect;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;

/// A cell of coverage per character, for printable ASCII and then Latin-1.
struct Font {
    width: i32,
    height: i32,
    coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EadkRect {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EadkPoint {
    x: u16,
    y: u16,
}

impl EadkRect {
    fn rect(self) -> Rect {
        Rect {
            x: self.x as i16,
            y: self.y as i16,
            width: self.width as i16,
            height: self.height as i16,
        }
    }

    fn rows(self, mut row: impl FnMut(Rect, core::ops::Range<usize>)) {
        let width = i32::from(self.width).min(WIDTH - i32::from(self.x));
        let height = i32::from(self.height).min(HEIGHT - i32::from(self.y));
        for y in 0..height.max(0) {
            if width > 0 {
                let start = y as usize * usize::from(self.width);
                let area = Rect {
                    x: self.x as i16,
                    y: self.y as i16 + y as i16,
                    width: width as i16,
                    height: 1,
                };
                row(area, start..start + width as usize);
            }
        }
    }

    fn on_screen(self) -> bool {
        i32::from(self.x) + i32::from(self.width) <= WIDTH
            && i32::from(self.y) + i32::from(self.height) <= HEIGHT
    }

    fn pixels(self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_display_push_rect(rect: EadkRect, pixels: *const u16) {
    if !pixels.is_null() {
        let pixels = unsafe { core::slice::from_raw_parts(pixels, rect.pixels()) };
        if rect.on_screen() {
            let _ = librecalc_abi::display_push_rect(rect.rect(), pixels);
        } else {
            rect.rows(|row, range| {
                let _ = librecalc_abi::display_push_rect(row, &pixels[range]);
            });
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_display_push_rect_uniform(rect: EadkRect, color: u16) {
    let (left, top) = (i32::from(rect.x), i32::from(rect.y));
    let (right, bottom) = (
        (left + i32::from(rect.width)).min(WIDTH),
        (top + i32::from(rect.height)).min(HEIGHT),
    );
    if left < right && top < bottom {
        let rect = Rect {
            x: left as i16,
            y: top as i16,
            width: (right - left) as i16,
            height: (bottom - top) as i16,
        };
        let _ = librecalc_abi::display_fill_rect(rect, color.into());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_display_pull_rect(rect: EadkRect, pixels: *mut u16) {
    if !pixels.is_null() {
        let pixels = unsafe { core::slice::from_raw_parts_mut(pixels, rect.pixels()) };
        if rect.on_screen() {
            let _ = librecalc_abi::display_pull_rect(rect.rect(), pixels);
        } else {
            rect.rows(|row, range| {
                let _ = librecalc_abi::display_pull_rect(row, &mut pixels[range]);
            });
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_display_wait_for_vblank() -> bool {
    librecalc_abi::display_wait_for_vblank().is_ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn eadk_display_draw_string(
    text: *const c_char,
    point: EadkPoint,
    large: bool,
    color: u16,
    background: u16,
) {
    if !text.is_null() {
        let text = unsafe { CStr::from_ptr(text) }.to_bytes();
        draw_text(
            text,
            point.x.into(),
            point.y.into(),
            large,
            color,
            background,
        );
    }
}

pub fn draw_text(text: &[u8], x: i32, y: i32, large: bool, color: u16, background: u16) {
    let font = if large { &LARGE } else { &SMALL };
    let (mut left, mut top) = (x, y);
    for chunk in text.utf8_chunks() {
        let invalid = (!chunk.invalid().is_empty()).then_some('?');
        for character in chunk.valid().chars().chain(invalid) {
            if character == '\n' {
                (left, top) = (x, top + font.height);
                continue;
            }
            draw_glyph(font, character, left, top, color, background);
            left += font.width;
        }
    }
}

fn mix(under: u16, over: u16, alpha: u32) -> u16 {
    let channel = |shift: u32, mask: u32| {
        let (under, over) = (
            u32::from(under) >> shift & mask,
            u32::from(over) >> shift & mask,
        );
        ((over * alpha + under * (255 - alpha) + 127) / 255) << shift
    };
    (channel(11, 31) | channel(5, 63) | channel(0, 31)) as u16
}

fn draw_glyph(font: &Font, character: char, x: i32, y: i32, color: u16, background: u16) {
    let index = match character {
        ' '..='~' => character as usize - ' ' as usize,
        '\u{a0}'..='\u{ff}' => character as usize - 0xA0 + 95,
        _ => '?' as usize - ' ' as usize,
    };
    let cell = (font.width * font.height) as usize;
    let coverage = &font.coverage[index * cell..][..cell];
    let (left, top) = (x.max(0), y.max(0));
    let (right, bottom) = ((x + font.width).min(WIDTH), (y + font.height).min(HEIGHT));
    if left >= right || top >= bottom {
        return;
    }
    let mut pixels = [background; 10 * 18];
    let mut count = 0;
    for row in top..bottom {
        for column in left..right {
            let alpha = coverage[((row - y) * font.width + column - x) as usize];
            pixels[count] = mix(background, color, alpha.into());
            count += 1;
        }
    }
    let rect = Rect {
        x: left as i16,
        y: top as i16,
        width: (right - left) as i16,
        height: (bottom - top) as i16,
    };
    let _ = librecalc_abi::display_push_rect(rect, &pixels[..count]);
}
