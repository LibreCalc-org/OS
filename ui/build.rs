// SPDX-License-Identifier: GPL-3.0-only
use std::{fmt::Write, fs};

/// name, file in assets/, size in px
const FONTS: [(&str, &str, f32); 9] = [
    ("Small", "PlusJakartaSans-Medium", 11.0),
    ("SmallStrong", "PlusJakartaSans-SemiBold", 11.0),
    ("Body", "PlusJakartaSans-Medium", 13.0),
    ("BodyStrong", "PlusJakartaSans-SemiBold", 13.0),
    ("TitleStrong", "PlusJakartaSans-SemiBold", 15.0),
    ("SymbolStrong", "PlusJakartaSans-SemiBold", 24.0),
    ("DisplayStrong", "PlusJakartaSans-SemiBold", 48.0),
    ("Code", "JetBrainsMono-Medium", 13.0),
    ("CodeSmall", "JetBrainsMono-Medium", 11.0),
];
const EXTRA: &str = "ΔΩπ∂∅∏∑−√∞∫≈≠≤≥←→↑↓▶ᴇ⁰⁴⁵⁶⁷⁸⁹⁻—"; //for math and chemistry to properly work
const ICON_SIZES: [f32; 3] = [16.0, 20.0, 24.0];
const ICONS: [(&str, char); 44] = [
    ("BatteryFull", '\u{e055}'),
    ("Calculator", '\u{e1bc}'),
    ("ChevronRight", '\u{e06f}'),
    ("CircleDashed", '\u{e4b0}'),
    ("Folder", '\u{e0d7}'),
    ("Pencil", '\u{e1f9}'),
    ("Sigma", '\u{e201}'),
    ("Lock", '\u{e10b}'),
    ("GraduationCap", '\u{e234}'),
    ("Ruler", '\u{e14b}'),
    ("BatteryLow", '\u{e056}'),
    ("BatteryMedium", '\u{e057}'),
    ("BatteryCharging", '\u{e054}'),
    ("ChartSpline", '\u{e60d}'),
    ("ListOrdered", '\u{e1d1}'),
    ("ChartScatter", '\u{e48a}'),
    ("Equal", '\u{e1bd}'),
    ("ChartBellCurve", '\u{e81e}'),
    ("Clock", '\u{e087}'),
    ("Settings", '\u{e154}'),
    ("Atom", '\u{e3d7}'),
    ("SquareTerminal", '\u{e20a}'),
    ("FileCode", '\u{e0c3}'),
    ("Plus", '\u{e13d}'),
    ("Globe", '\u{e0e8}'),
    ("Wifi", '\u{e1ae}'),
    ("ArrowRight", '\u{e049}'),
    ("RotateCw", '\u{e149}'),
    ("Server", '\u{e153}'),
    ("TriangleAlert", '\u{e193}'),
    ("Eraser", '\u{e28f}'),
    ("Image", '\u{e0f6}'),
    ("Monitor", '\u{e11d}'),
    ("Cpu", '\u{e0a9}'),
    ("HardDrive", '\u{e0ed}'),
    ("Info", '\u{e0f9}'),
    ("TriangleRight", '\u{e4ed}'),
    ("Hash", '\u{e0ef}'),
    ("DecimalsArrowRight", '\u{e65d}'),
    ("Type", '\u{e198}'),
    ("Languages", '\u{e0fe}'),
    ("Timer", '\u{e1e0}'),
    ("Users", '\u{e1a4}'),
    ("File", '\u{e0c0}'),
];

fn rasterize(path: &str, size: f32, characters: impl Iterator<Item = char>) -> String {
    println!("cargo:rerun-if-changed={path}");
    let font = fontdue::Font::from_bytes(fs::read(path).unwrap(), Default::default()).unwrap();
    let line = font.horizontal_line_metrics(size).unwrap();
    let mut characters = characters.peekable();
    let first = *characters.peek().unwrap();
    let (mut glyphs, mut bits) = (String::new(), Vec::new());
    for character in characters {
        // DEL and the C1 controls are not drawn, so they keep their slot with no bits.
        if (0x7F..=0x9F).contains(&(character as u32)) {
            write!(
                glyphs,
                "Glyph {{ width: 0, height: 0, left: 0, top: 0, advance: 0, start: {} }}, ",
                bits.len()
            )
            .unwrap();
            continue;
        }
        let drawn = match character {
            // The fonts have no small capital.
            'ᴇ' => 'E',
            // JetBrains Mono has no superscript minus, and its macron looks the same.
            '⁻' if !font.has_glyph(character) => '¯',
            _ => character,
        };
        assert!(
            font.has_glyph(drawn) || drawn == '\u{ad}',
            "{path} has no {drawn:?}"
        );
        let (metrics, coverage) = font.rasterize(drawn, size);
        let top = line.ascent.round() as i32 - metrics.ymin - metrics.height as i32;
        write!(
            glyphs,
            "Glyph {{ width: {}, height: {}, left: {}, top: {top}, advance: {}, start: {} }}, ",
            metrics.width,
            metrics.height,
            metrics.xmin,
            metrics.advance_width.round(),
            bits.len()
        )
        .unwrap();
        let nibbles: Vec<u8> = coverage
            .iter()
            .map(|&value| (u16::from(value) * 15 / 255) as u8)
            .collect();
        bits.extend(
            nibbles
                .chunks(2)
                .map(|pair| pair[0] | pair.get(1).unwrap_or(&0) << 4),
        );
    }
    format!(
        "    FontData {{ first: {first:?}, line_height: {}, glyphs: &[{glyphs}], bits: &{bits:?} }},\n",
        line.new_line_size.round()
    )
}

fn main() {
    let render = std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "none"
        || std::env::var_os("CARGO_FEATURE_SHARED_LIBRARY").is_some();
    let mut out = String::new();
    let names: Vec<&str> = FONTS.iter().map(|font| font.0).collect();
    writeln!(
        out,
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum Font {{ {} }}",
        names.join(", ")
    )
    .unwrap();
    if render {
        writeln!(out, "const EXTRA: &str = {EXTRA:?};").unwrap();
        out += &format!("static FONTS: [FontData; {}] = [\n", FONTS.len());
        for (name, file, size) in FONTS {
            let path = format!("assets/{file}.ttf");
            // The large fonts only hold what they show, and the '?' fallback: digits and
            // separators for the clock, also letters for element symbols.
            let (first, last, extra) = match name {
                "DisplayStrong" => ('.', '?', ""),
                "SymbolStrong" => ('0', 'z', ""),
                _ => (' ', '\u{ff}', EXTRA),
            };
            out += &rasterize(
                &path,
                size,
                (first as u32..=last as u32)
                    .map(|code| char::from_u32(code).unwrap())
                    .chain(extra.chars()),
            );
        }
        out += "];\n";
    }

    let names: Vec<&str> = ICONS.iter().map(|icon| icon.0).collect();
    writeln!(
        out,
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum Icon {{ {} }}",
        names.join(", ")
    )
    .unwrap();
    writeln!(
        out,
        "impl Icon {{ pub const ALL: [Icon; {}] = [Icon::{}]; }}",
        names.len(),
        names.join(", Icon::")
    )
    .unwrap();
    if render {
        out += &format!("static ICONS: [FontData; {}] = [\n", ICON_SIZES.len());
        for size in ICON_SIZES {
            out += &rasterize("assets/lucide.ttf", size, ICONS.iter().map(|icon| icon.1));
        }
        out += "];\n";
    }

    fs::write(
        format!("{}/assets.rs", std::env::var("OUT_DIR").unwrap()),
        out,
    )
    .unwrap();
}
