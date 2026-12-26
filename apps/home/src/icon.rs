// SPDX-License-Identifier: GPL-3.0-only

use alloc::boxed::Box;
use alloc::vec::Vec;

const WIDTH: usize = 55;
const HEIGHT: usize = 56;
pub const SIZE: usize = 40;

/// How far from the selected tile an icon can be on screen: two rows of three, and two more tiles.
pub const REACH: usize = 8;

/// The icons around the selected tile. The UI takes `'static` image data, so each place is leaked
/// once and reused by the tile that many further on, which is never on screen together with it.
pub struct Icons([Place; 2 * REACH + 1]);

#[derive(Clone, Copy)]
struct Place {
    hash: u32,
    pixels: Option<*mut [u8]>,
}

impl Icons {
    pub const fn new() -> Self {
        let place = Place {
            hash: 0,
            pixels: None,
        };
        Self([place; 2 * REACH + 1])
    }

    pub fn get(&mut self, tile: usize, compressed: &[u8]) -> Option<&'static [u8]> {
        let hash = compressed.iter().fold(0x811C_9DC5_u32, |hash, &byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        let place = &mut self.0[tile % (2 * REACH + 1)];
        if place.pixels.is_none() || place.hash != hash {
            let icon = scale(&decompress(compressed)?).into_boxed_slice();
            match place.pixels {
                // No frame is being drawn now, so nothing reads the old icon.
                Some(pixels) => unsafe { (*pixels).copy_from_slice(&icon) },
                None => place.pixels = Some(Box::into_raw(icon)),
            }
            place.hash = hash;
        }
        place.pixels.map(|pixels| unsafe { &*pixels })
    }
}

fn decompress(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(WIDTH * HEIGHT * 2);
    let mut at = 0;
    let length = |at: &mut usize, mut length: usize| {
        if length == 15 {
            loop {
                let byte = *input.get(*at)?;
                *at += 1;
                length += usize::from(byte);
                if byte != 255 {
                    break;
                }
            }
        }
        Some(length)
    };
    while at < input.len() {
        let token = input[at];
        at += 1;
        let literals = length(&mut at, usize::from(token >> 4))?;
        let literals = input.get(at..at.checked_add(literals)?)?;
        if output.len() + literals.len() > output.capacity() {
            return None;
        }
        output.extend_from_slice(literals);
        at += literals.len();
        if at == input.len() {
            break;
        }
        let offset = usize::from(u16::from_le_bytes([*input.get(at)?, *input.get(at + 1)?]));
        at += 2;
        let matched = length(&mut at, usize::from(token & 15))? + 4;
        if offset == 0 || offset > output.len() || output.len() + matched > output.capacity() {
            return None;
        }
        for _ in 0..matched {
            output.push(output[output.len() - offset]);
        }
    }
    (output.len() == output.capacity()).then_some(output)
}

fn scale(image: &[u8]) -> Vec<u8> {
    let weight = |i: usize, j: usize, n: usize| {
        (((i + 1) * n).min((j + 1) * SIZE)).saturating_sub((i * n).max(j * SIZE))
    };
    let mut output = Vec::with_capacity(SIZE * SIZE * 2);
    for y in 0..SIZE {
        let rows = y * HEIGHT / SIZE..((y + 1) * HEIGHT).div_ceil(SIZE).min(HEIGHT);
        for x in 0..SIZE {
            let columns = x * WIDTH / SIZE..((x + 1) * WIDTH).div_ceil(SIZE).min(WIDTH);
            let (mut red, mut green, mut blue) = (0, 0, 0);
            for row in rows.clone() {
                for column in columns.clone() {
                    let area = (weight(y, row, HEIGHT) * weight(x, column, WIDTH)) as u32;
                    let at = (row * WIDTH + column) * 2;
                    let pixel = u32::from(u16::from_le_bytes([image[at], image[at + 1]]));
                    red += (pixel >> 11) * area;
                    green += (pixel >> 5 & 63) * area;
                    blue += (pixel & 31) * area;
                }
            }
            let total = (WIDTH * HEIGHT) as u32;
            let round = |sum: u32| (sum + total / 2) / total;
            let pixel = (round(red) << 11 | round(green) << 5 | round(blue)) as u16;
            output.extend_from_slice(&pixel.to_le_bytes());
        }
    }
    output
}
