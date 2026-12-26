// SPDX-License-Identifier: GPL-3.0-only
use core::ffi::{CStr, c_char};
use embedded_graphics::{
    image::GetPixel,
    mono_font::{
        MonoFont,
        ascii::{FONT_7X14, FONT_9X18},
    },
    pixelcolor::BinaryColor,
    prelude::{OriginDimensions, Point},
};
use n0120_hardware::Rect;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;
/// Epsilon's fonts are 7×14 and 10×18; the large one gets a column of space.
const LARGE_WIDTH: i32 = 10;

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
    let (font, width) = if large {
        (&FONT_9X18, LARGE_WIDTH)
    } else {
        (&FONT_7X14, 7)
    };
    let height = font.character_size.height as i32;
    let (mut left, mut top) = (x, y);
    for chunk in text.utf8_chunks() {
        let invalid = (!chunk.invalid().is_empty()).then_some('?');
        for character in chunk.valid().chars().chain(invalid) {
            if character == '\n' {
                (left, top) = (x, top + height);
                continue;
            }
            draw_glyph(
                font,
                character,
                Point::new(left, top),
                width,
                color,
                background,
            );
            left += width;
        }
    }
}

fn draw_glyph(
    font: &MonoFont,
    character: char,
    at: Point,
    width: i32,
    color: u16,
    background: u16,
) {
    let size = font.character_size;
    let (left, top) = (at.x.max(0), at.y.max(0));
    let (right, bottom) = (
        (at.x + width).min(WIDTH),
        (at.y + size.height as i32).min(HEIGHT),
    );
    if left >= right || top >= bottom {
        return;
    }
    let per_row = font.image.size().width / size.width;
    let index = font.glyph_mapping.index(character) as u32;
    let origin = Point::new(
        (index % per_row * size.width) as i32,
        (index / per_row * size.height) as i32,
    );
    let mut pixels = [background; (LARGE_WIDTH * 18) as usize];
    let mut count = 0;
    for y in top..bottom {
        for x in left..right {
            let offset = Point::new(x - at.x, y - at.y);
            let on = offset.x < size.width as i32
                && font.image.pixel(origin + offset) == Some(BinaryColor::On);
            pixels[count] = if on { color } else { background };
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
