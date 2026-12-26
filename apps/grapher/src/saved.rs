// SPDX-License-Identifier: GPL-3.0-only

use crate::space::ENTRIES;
use crate::view::Camera;
use alloc::{string::String, vec, vec::Vec};
use graphite_plot::Window;

const KEY: &[u8] = b"grapher/state";
const FORMAT: u8 = 1;
const SPACE_KEY: &[u8] = b"grapher/3d";
const SPACE_FORMAT: u8 = 1;

pub struct Saved {
    pub functions: Vec<(String, bool)>,
    pub window: Window,
    pub start: String,
    pub step: String,
}

fn put(out: &mut Vec<u8>, text: &str) {
    let text = &text.as_bytes()[..text.len().min(u16::MAX as usize)];
    out.extend_from_slice(&(text.len() as u16).to_le_bytes());
    out.extend_from_slice(text);
}

pub fn save(saved: &Saved) {
    let mut out = vec![FORMAT];
    for (text, visible) in &saved.functions {
        out.push(u8::from(*visible));
        put(&mut out, text);
    }
    let Window {
        x_min,
        x_max,
        y_min,
        y_max,
    } = saved.window;
    for value in [x_min, x_max, y_min, y_max] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    put(&mut out, &saved.start);
    put(&mut out, &saved.step);
    graphite_ui::shared::save(KEY, &out);
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes(&mut self, count: usize) -> Option<&[u8]> {
        let bytes = self.0.get(..count)?;
        self.0 = &self.0[count..];
        Some(bytes)
    }

    fn text(&mut self) -> Option<String> {
        let length = u16::from_le_bytes(self.bytes(2)?.try_into().ok()?);
        String::from_utf8(self.bytes(length.into())?.into()).ok()
    }

    fn number(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }
}

pub fn load() -> Option<Saved> {
    let data = librecalc_abi::store_get(KEY).ok()?;
    let mut reader = Reader(data.get(1..).filter(|_| data[0] == FORMAT)?);
    let mut functions = Vec::new();
    for _ in 0..crate::functions::NAMES.len() {
        let visible = reader.bytes(1)?[0] != 0;
        functions.push((reader.text()?, visible));
    }
    let window = Window::new(
        reader.number()?,
        reader.number()?,
        reader.number()?,
        reader.number()?,
    );
    Some(Saved {
        functions,
        window,
        start: reader.text()?,
        step: reader.text()?,
    })
}

pub fn save_space(texts: &[String], camera: &Camera) {
    let mut out = vec![SPACE_FORMAT, camera.style];
    for value in [camera.yaw, camera.pitch, camera.range, camera.zoom] {
        out.extend_from_slice(&f64::from(value).to_le_bytes());
    }
    for text in texts {
        put(&mut out, text);
    }
    graphite_ui::shared::save(SPACE_KEY, &out);
}

pub fn load_space() -> Option<(Vec<String>, Camera)> {
    let data = librecalc_abi::store_get(SPACE_KEY).ok()?;
    let mut reader = Reader(data.get(1..).filter(|_| data[0] == SPACE_FORMAT)?);
    let style = reader.bytes(1)?[0];
    let mut number = || reader.number().map(|value| value as f32);
    let camera = Camera {
        style,
        yaw: number()?,
        pitch: number()?,
        range: number()?,
        zoom: number()?,
    };
    let texts = (0..ENTRIES)
        .map(|_| reader.text())
        .collect::<Option<Vec<_>>>()?;
    let camera = if camera.is_valid() {
        camera
    } else {
        Camera::default()
    };
    Some((texts, camera))
}
