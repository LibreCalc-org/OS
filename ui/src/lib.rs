// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{rc::Rc, string::String, vec::Vec};
use n0120_hardware::Rect;

pub mod editor;
pub mod shared;
mod toolbox;
mod ui;
mod widgets;
pub use toolbox::Toolbox;
pub use ui::{ACCENTS, Accent, Align, DARK, Response, Theme, Ui, next_keys, run};
pub use widgets::{Change, MenuItem, Tabs, external_apps, fit, wrap};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));
pub const fn app_icon(icon: Icon, color: u16) -> u32 {
    icon as u32 | (color as u32) << 16
}

macro_rules! library {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $body:block)*) => {
        $(
            #[cfg(any(not(target_os = "none"), feature = "shared-library"))]
            #[cfg_attr(target_os = "none", unsafe(export_name = concat!("librecalc_ui_", stringify!($name))))]
            pub extern "Rust" fn $name($($arg: $ty),*) $(-> $ret)? $body

            #[cfg(all(target_os = "none", not(feature = "shared-library")))]
            pub fn $name($($arg: $ty),*) $(-> $ret)? {
                unsafe extern "Rust" {
                    #[link_name = concat!("librecalc_ui_", stringify!($name))]
                    fn shared($($arg: $ty),*) $(-> $ret)?;
                }
                unsafe { shared($($arg),*) }
            }
        )*
    };
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
struct Canvas<'a> {
    area: Rect,
    clip: Rect,
    pixels: &'a mut [u16],
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
impl Canvas<'_> {
    fn blend(&mut self, x: i32, y: i32, color: u16, alpha: u32) {
        let inside = |value: i32, start: i16, length: i16| {
            (i32::from(start)..i32::from(start) + i32::from(length)).contains(&value)
        };
        let (area, clip) = (self.area, self.clip);
        if alpha == 0
            || !inside(x, area.x, area.width)
            || !inside(y, area.y, area.height)
            || !inside(x, clip.x, clip.width)
            || !inside(y, clip.y, clip.height)
        {
            return;
        }
        let index = (y - i32::from(area.y)) * i32::from(area.width) + x - i32::from(area.x);
        let Some(pixel) = self.pixels.get_mut(index as usize) else {
            return;
        };
        *pixel = mix(*pixel, color, alpha);
    }

    /// `blend` for every `x` in `start..end` on row `y`, clipping once for the whole run.
    fn span(&mut self, y: i32, start: i32, end: i32, color: u16, alpha: u32) {
        let (area, clip) = (self.area, self.clip);
        let (x, width) = (i32::from(area.x), i32::from(area.width));
        let start = start.max(x).max(clip.x.into());
        let end = end
            .min(x + width)
            .min(i32::from(clip.x) + i32::from(clip.width));
        let inside = |value: i32, start: i16, length: i16| {
            (i32::from(start)..i32::from(start) + i32::from(length)).contains(&value)
        };
        if alpha == 0
            || start >= end
            || !inside(y, area.y, area.height)
            || !inside(y, clip.y, clip.height)
        {
            return;
        }
        let row = (y - i32::from(area.y)) * width - x;
        let Some(pixels) = self
            .pixels
            .get_mut((row + start) as usize..(row + end) as usize)
        else {
            return;
        };
        if alpha == 255 {
            pixels.fill(color);
        } else {
            pixels
                .iter_mut()
                .for_each(|pixel| *pixel = mix(*pixel, color, alpha));
        }
    }

    fn mesh(&mut self, mesh: &Mesh, origin: Rect) {
        let (top, bottom) = (
            i32::from(self.area.y),
            i32::from(self.area.y + self.area.height),
        );
        for &(color, corner) in &mesh.faces {
            let corner = usize::from(corner);
            let around = [
                corner,
                corner + 1,
                corner + mesh.stride + 1,
                corner + mesh.stride,
            ];
            let [a, b, c, d] = around.map(|index| {
                let (x, y) = mesh.points[index];
                (
                    i32::from(origin.x) + i32::from(x),
                    i32::from(origin.y) + i32::from(y),
                )
            });
            if a.1.min(b.1).min(c.1).min(d.1) >= bottom || a.1.max(b.1).max(c.1).max(d.1) < top {
                continue;
            }
            let mut edge = color;
            if mesh.fill {
                self.triangle([a, b, c], color);
                self.triangle([a, c, d], color);
                edge = mix(color, 0, 102);
            }
            if mesh.edges {
                for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
                    self.line(from, to, edge);
                }
            }
        }
    }

    fn triangle(&mut self, mut points: [(i32, i32); 3], color: u16) {
        for (a, b) in [(0, 1), (1, 2), (0, 1)] {
            if points[b].1 < points[a].1 {
                points.swap(a, b);
            }
        }
        let [(x0, y0), (x1, y1), (x2, y2)] = points.map(|(x, y)| (x as f32, y as f32));
        let top = points[0].1.max(self.area.y.into());
        let bottom = points[2].1.min(i32::from(self.area.y + self.area.height));
        let edge = |from: (f32, f32), to: (f32, f32), y: f32| {
            from.0 + (to.0 - from.0) * (y - from.1) / (to.1 - from.1)
        };
        for y in top..bottom {
            let middle = y as f32 + 0.5;
            let xa = edge((x0, y0), (x2, y2), middle);
            let xb = if middle < y1 {
                edge((x0, y0), (x1, y1), middle)
            } else {
                edge((x1, y1), (x2, y2), middle)
            };
            let column = |x: f32| {
                let whole = (x - 0.5) as i32;
                whole + i32::from(x - 0.5 > whole as f32)
            };
            self.span(y, column(xa.min(xb)), column(xa.max(xb)), color, 255);
        }
    }

    fn line(&mut self, from: (i32, i32), to: (i32, i32), color: u16) {
        let (top, bottom) = (
            i32::from(self.area.y),
            i32::from(self.area.y + self.area.height),
        );
        if from.1.max(to.1) < top - 1 || from.1.min(to.1) > bottom {
            return;
        }
        let steep = (to.1 - from.1).abs() > (to.0 - from.0).abs();
        let turn = |(x, y): (i32, i32)| if steep { (y, x) } else { (x, y) };
        let (mut from, mut to) = (turn(from), turn(to));
        if from.0 > to.0 {
            core::mem::swap(&mut from, &mut to);
        }
        let (start, end) = if steep {
            (from.0.max(top), to.0.min(bottom - 1))
        } else {
            (from.0.max(0), to.0.min(319))
        };
        let slope = ((to.1 - from.1) * 256) / (to.0 - from.0).max(1);
        for along in start..=end {
            let across = from.1 * 256 + slope * (along - from.0);
            let (whole, part) = (across >> 8, (across & 255) as u32);
            for (across, alpha) in [(whole, 255 - part), (whole + 1, part)] {
                let (x, y) = turn((along, across));
                self.blend(x, y, color, alpha);
            }
        }
    }

    fn glyph(&mut self, font: &FontData, glyph: &Glyph, x: i32, y: i32, color: u16) -> i32 {
        let (width, bits) = (u32::from(glyph.width), &font.bits[glyph.start as usize..]);
        let (left, top) = (x + i32::from(glyph.left), y + i32::from(glyph.top));
        // Only the rows inside the area: a strip is thinner than most glyphs.
        let row = |y: i16| (i32::from(y) - top).clamp(0, glyph.height.into()) as u32;
        for index in row(self.area.y) * width..row(self.area.y + self.area.height) * width {
            let nibble = bits[index as usize / 2] >> (index % 2 * 4) & 15;
            let (column, row) = ((index % width) as i32, (index / width) as i32);
            self.blend(left + column, top + row, color, u32::from(nibble) * 17);
        }
        glyph.advance.into()
    }
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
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

/// The columns of row `y` where `coverage` is 16: all of a middle row, between the corners of a
/// corner row. Empty ranges start at the left edge.
#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
fn solid(rect: Rect, radius: u16, y: i32) -> core::ops::Range<i32> {
    let (r, left, top) = (i32::from(radius), i32::from(rect.x), i32::from(rect.y));
    let (right, bottom) = (left + i32::from(rect.width), top + i32::from(rect.height));
    let inset = if y < top + r || y >= bottom - r { r } else { 0 };
    if y < top || y >= bottom || left + inset >= right - inset {
        return left..left;
    }
    left + inset..right - inset
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
fn coverage(rect: Rect, radius: u16, x: i32, y: i32) -> u32 {
    let r = i32::from(radius);
    let (left, top) = (i32::from(rect.x), i32::from(rect.y));
    let (right, bottom) = (left + i32::from(rect.width), top + i32::from(rect.height));
    if x < left || y < top || x >= right || y >= bottom {
        return 0;
    }
    let cx = if x < left + r {
        left + r
    } else if x >= right - r {
        right - r
    } else {
        return 16;
    };
    let cy = if y < top + r {
        top + r
    } else if y >= bottom - r {
        bottom - r
    } else {
        return 16;
    };
    (0..16)
        .filter(|sample| {
            let dx = x * 8 + 1 + sample % 4 * 2 - cx * 8;
            let dy = y * 8 + 1 + sample / 4 * 2 - cy * 8;
            dx * dx + dy * dy <= r * r * 64
        })
        .count() as u32
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
struct Glyph {
    width: u8,
    height: u8,
    left: i8,
    top: i8,
    advance: u8,
    start: u32,
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
struct FontData {
    first: char,
    line_height: u8,
    glyphs: &'static [Glyph],
    bits: &'static [u8],
}

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
fn glyph(font: &FontData, character: char) -> &Glyph {
    let index = EXTRA.chars().position(|extra| extra == character).map_or(
        (character as usize).wrapping_sub(font.first as usize),
        |position| 0xE0 + position,
    );
    font.glyphs
        .get(index)
        .filter(|_| index < 0xE0 || EXTRA.contains(character))
        .unwrap_or(&font.glyphs['?' as usize - font.first as usize])
}

#[derive(Clone, PartialEq)]
pub struct Command {
    pub rect: Rect,
    pub clip: Rect,
    pub color: u16,
    pub shape: Shape,
}

#[derive(PartialEq, Eq)]
pub struct Mesh {
    pub points: Vec<(i16, i16)>,
    pub faces: Vec<(u16, u16)>,
    pub stride: usize,
    pub fill: bool,
    pub edges: bool,
}

#[derive(Clone, PartialEq)]
pub enum Shape {
    Fill {
        radius: u16,
        alpha: u8,
    },
    Outline {
        radius: u16,
        alpha: u8,
    },
    Text(String, Font),
    Icon(Icon),
    Image(&'static [u8], u16), // (données RGB565 little-endian, rayon des coins)
    /// One vertical run of pixels per column, from the left of `rect`: (top, bottom) rows,
    /// inclusive, from the top of `rect`; empty where top > bottom. Each run is `width` pixels
    /// wide. A whole plotted curve is one of these.
    Columns {
        runs: alloc::vec::Vec<(i16, i16)>,
        width: u8,
        alpha: u8,
    },
    Smooth {
        runs: Vec<[i16; 4]>,
        alpha: u8,
    },
    Points(Rc<Vec<(u16, u8, u8)>>),
    Mesh(Rc<Mesh>),
}

pub const FINE: f64 = 8.0;

library! {
    fn text_size(text: &str, font: Font) -> Rect {
        let font = &FONTS[font as usize];
        let width = text.chars().map(|character| i16::from(glyph(font, character).advance)).sum();
        Rect { width, height: font.line_height.into(), ..Rect::default() }
    }

    fn draw(commands: &[Command], pixels: &mut [u16], area: Rect) {
        let mut canvas = Canvas { area, clip: Rect::default(), pixels };
        let (top, bottom) = (area.y, area.y + area.height);
        for &Command { rect, clip, color, ref shape } in commands {
            if rect.y - 2 >= bottom || rect.y + rect.height + 2 <= top {
                continue;
            }
            canvas.clip = clip;
            match *shape {
                Shape::Fill { radius, alpha } | Shape::Outline { radius, alpha } => {
                    let hole = match shape {
                        Shape::Outline { .. } => Rect { x: rect.x + 1, y: rect.y + 1, width: rect.width - 2, height: rect.height - 2 },
                        _ => Rect::default(),
                    };
                    let (left, right) = (i32::from(rect.x), i32::from(rect.x) + i32::from(rect.width));
                    for y in rect.y.max(top)..(rect.y + rect.height).min(bottom) {
                        let y = i32::from(y);
                        // Coverage is 16 across the middle run: a fill writes it in one go, an
                        // outline's hole cancels it out. Only the edges need the per-pixel path.
                        let middle = match shape {
                            Shape::Outline { .. } => solid(hole, radius.saturating_sub(1), y),
                            _ => {
                                let middle = solid(rect, radius, y);
                                canvas.span(y, middle.start, middle.end, color, alpha.into());
                                middle
                            }
                        };
                        for x in (left..middle.start).chain(middle.end.max(middle.start)..right) {
                            let cover = coverage(rect, radius, x, y).saturating_sub(coverage(hole, radius.saturating_sub(1), x, y));
                            canvas.blend(x, y, color, u32::from(alpha) * cover / 16);
                        }
                    }
                }
                Shape::Text(ref text, font) => {
                    let font = &FONTS[font as usize];
                    let mut pen = i32::from(rect.x);
                    for character in text.chars() {
                        pen += canvas.glyph(font, glyph(font, character), pen, rect.y.into(), color);
                    }
                }
                Shape::Icon(icon) => {
                    let font = &ICONS[match rect.width { 16 => 0, 20 => 1, _ => 2 }];
                    canvas.glyph(font, &font.glyphs[icon as usize], rect.x.into(), rect.y.into(), color);
                }
                Shape::Columns { ref runs, width, alpha } => {
                    let left = i32::from(rect.x);
                    for (index, &(start, end)) in runs.iter().enumerate() {
                        let (start, end) = (rect.y.saturating_add(start).max(top), rect.y.saturating_add(end).min(bottom - 1));
                        let x = left + index as i32;
                        for y in start..=end {
                            canvas.span(y.into(), x, x + i32::from(width), color, alpha.into());
                        }
                    }
                }
                Shape::Smooth { ref runs, alpha } => {
                    let ramp = |from: i32, to: i32, at: i32| match to - from {
                        0 => 255 * i32::from(at >= from),
                        length => ((at - from) * 255 / length).clamp(0, 255),
                    };
                    for (index, run) in runs.iter().enumerate() {
                        let [start, full, fade, end] = run.map(i32::from);
                        let x = i32::from(rect.x) + index as i32;
                        let first = (i32::from(rect.y) + start.div_euclid(8)).max(top.into());
                        let last = (i32::from(rect.y) + end.div_euclid(8)).min(i32::from(bottom) - 1);
                        for y in first..=last {
                            let at = (y - i32::from(rect.y)) * 8 + 4;
                            let cover = ramp(start, full, at).min(ramp(-end, -fade, -at));
                            canvas.blend(x, y, color, cover as u32 * u32::from(alpha) / 255);
                        }
                    }
                }
                Shape::Points(ref points) => {
                    for &(x, y, alpha) in points.iter() {
                        let (x, y) = (i32::from(rect.x) + i32::from(x), i32::from(rect.y) + i32::from(y));
                        canvas.blend(x, y, color, alpha.into());
                    }
                }
                Shape::Mesh(ref mesh) => canvas.mesh(mesh, rect),
                Shape::Image(data, radius) => {
                    let w = usize::from(rect.width.max(0) as u16);
                    let palette = data.starts_with(b"LC5\0").then(|| &data[4..68]);
                    let pixels = &data[if palette.is_some() { 68 } else { 0 }..];
                    for y in rect.y.max(top)..(rect.y + rect.height).min(bottom) {
                        let row = usize::from((y - rect.y) as u16);
                        for x in rect.x..rect.x + rect.width {
                            let col = usize::from((x - rect.x) as u16);
                            let pixel = match palette {
                                Some(palette) => {
                                    let bit = (row * w + col) * 5;
                                    let (byte, shift) = (bit >> 3, bit & 7);
                                    let low = u16::from(*pixels.get(byte).unwrap_or(&0)) >> shift;
                                    let index = if shift <= 3 {
                                        low & 31
                                    } else {
                                        match pixels.get(byte + 1) {
                                            Some(&next) => (low | u16::from(next) << (8 - shift)) & 31,
                                            None => break,
                                        }
                                    } as usize * 2;
                                    if index + 1 >= palette.len() {
                                        continue;
                                    }
                                    u16::from_le_bytes([palette[index], palette[index + 1]])
                                }
                                None => {
                                    let idx = (row * w + col) * 2;
                                    if idx + 1 >= pixels.len() {
                                        continue;
                                    }
                                    u16::from_le_bytes([pixels[idx], pixels[idx + 1]])
                                }
                            };
                            let (px, py) = (i32::from(x), i32::from(y));
                            let cover = coverage(rect, radius, px, py);
                            canvas.blend(px, py, pixel, 255 * cover / 16);
                        }
                    }
                }
            }
        }
    }

    fn key_text(key: u8, shift: bool, alpha: bool, mode: n0120_hardware::keyboard::InputMode) -> Option<&'static str> {
        n0120_hardware::keyboard::text(key, shift, alpha, mode)
    }
}

pub mod color {
    pub const fn rgb(hex: u32) -> u16 {
        (hex >> 8 & 0xF800 | hex >> 5 & 0x07E0 | hex >> 3 & 0x001F) as u16
    }

    pub const BLACK: u16 = 0;
    pub const WHITE: u16 = rgb(0xFFFFFF);
    pub const NEUTRAL_100: u16 = rgb(0xF5F5F5);
    pub const NEUTRAL_200: u16 = rgb(0xE5E5E5);
    pub const NEUTRAL_400: u16 = rgb(0xA3A3A3);
    pub const NEUTRAL_500: u16 = rgb(0x737373);
    pub const NEUTRAL_600: u16 = rgb(0x525252);
    pub const NEUTRAL_700: u16 = rgb(0x404040);
    pub const NEUTRAL_800: u16 = rgb(0x262626);
    pub const NEUTRAL_900: u16 = rgb(0x171717);
    pub const SKY_100: u16 = rgb(0xE0F2FE);
    pub const SKY_300: u16 = rgb(0x7DD3FC);
    pub const SKY_400: u16 = rgb(0x38BDF8);
    pub const SKY_500: u16 = rgb(0x0EA5E9);
    pub const SKY_800: u16 = rgb(0x075985);
    pub const BLUE_500: u16 = rgb(0x3B82F6);
    pub const AMBER_100: u16 = rgb(0xFEF3C7);
    pub const AMBER_300: u16 = rgb(0xFCD34D);
    pub const AMBER_400: u16 = rgb(0xFBBF24);
    pub const AMBER_500: u16 = rgb(0xF59E0B);
    pub const AMBER_600: u16 = rgb(0xD97706);
    pub const AMBER_800: u16 = rgb(0x92400E);
    pub const EMERALD_100: u16 = rgb(0xD1FAE5);
    pub const EMERALD_300: u16 = rgb(0x6EE7B7);
    pub const EMERALD_400: u16 = rgb(0x34D399);
    pub const EMERALD_500: u16 = rgb(0x10B981);
    pub const EMERALD_600: u16 = rgb(0x059669);
    pub const EMERALD_800: u16 = rgb(0x065F46);
    pub const VIOLET_100: u16 = rgb(0xEDE9FE);
    pub const VIOLET_300: u16 = rgb(0xC4B5FD);
    pub const VIOLET_400: u16 = rgb(0xA78BFA);
    pub const VIOLET_500: u16 = rgb(0x8B5CF6);
    pub const VIOLET_800: u16 = rgb(0x5B21B6);
    pub const ROSE_100: u16 = rgb(0xFFE4E6);
    pub const ROSE_300: u16 = rgb(0xFDA4AF);
    pub const ROSE_400: u16 = rgb(0xFB7185);
    pub const ROSE_500: u16 = rgb(0xF43F5E);
    pub const ROSE_800: u16 = rgb(0x9F1239);
    pub const RED_500: u16 = rgb(0xEF4444);
}
