// SPDX-License-Identifier: GPL-3.0-only
//! Rasterizes the fonts of EADK's text into the cells that Epsilon's fonts fill.

use std::fs;

const FILE: &str = "../../ui/assets/JetBrainsMono-Medium.ttf";
/// name, cell width and height, font size in px, baseline from the top of the cell
const FONTS: [(&str, usize, usize, f32, i32); 2] =
    [("SMALL", 7, 14, 12.0, 11), ("LARGE", 10, 18, 16.0, 14)];

fn main() {
    println!("cargo:rerun-if-changed={FILE}");
    let font = fontdue::Font::from_bytes(fs::read(FILE).unwrap(), Default::default()).unwrap();
    let mut out = String::new();
    for (name, width, height, size, baseline) in FONTS {
        let mut coverage = Vec::new();
        for character in (' '..='~').chain('\u{a0}'..='\u{ff}') {
            let (metrics, bitmap) = font.rasterize(character, size);
            let top = baseline - metrics.ymin - metrics.height as i32;
            let mut cell = vec![0u8; width * height];
            for (index, &value) in bitmap.iter().enumerate() {
                let x = metrics.xmin + (index % metrics.width) as i32;
                let y = top + (index / metrics.width) as i32;
                if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                    cell[y as usize * width + x as usize] = value;
                }
            }
            coverage.extend(cell);
        }
        out += &format!(
            "static {name}: Font = Font {{ width: {width}, height: {height}, coverage: &{coverage:?} }};\n"
        );
    }
    let path = format!("{}/fonts.rs", std::env::var("OUT_DIR").unwrap());
    fs::write(path, out).unwrap();
}
