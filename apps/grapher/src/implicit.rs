// SPDX-License-Identifier: GPL-3.0-only

use crate::graph::{HEIGHT, WIDTH};
use alloc::{rc::Rc, vec, vec::Vec};
use graphite_plot::{Plot, Window};
use graphite_ui::{Command, Shape};
use n0120_hardware::Rect;

const CELL: usize = 2;
const COLUMNS: usize = WIDTH as usize / CELL;
const ROWS: usize = HEIGHT as usize / CELL;
const LAYERS: usize = 12;
const WORDS: usize = WIDTH as usize / 32;

type Runs = Vec<Vec<(i16, i16)>>;

#[derive(Default)]
pub struct Curve {
    edge: Rc<Vec<(u16, u8, u8)>>,
    shade: Runs,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Relation {
    Equal,
    Below,
    Above,
}

struct Mask(Vec<u32>);

impl Mask {
    fn new() -> Self {
        Mask(vec![0; WORDS * HEIGHT as usize])
    }

    fn set(&mut self, x: i32, y: i32) {
        if (0..i32::from(WIDTH)).contains(&x) && (0..i32::from(HEIGHT)).contains(&y) {
            self.0[y as usize * WORDS + x as usize / 32] |= 1 << (x % 32);
        }
    }

    fn runs(&self) -> Runs {
        let mut layers: Runs = Vec::new();
        for x in 0..WIDTH {
            let lit = |y: i16| {
                let word = self.0[y as usize * WORDS + x as usize / 32];
                word >> (x % 32) & 1 != 0
            };
            let (mut layer, mut y) = (0, 0);
            while y < HEIGHT && layer < LAYERS {
                if !lit(y) {
                    y += 1;
                    continue;
                }
                let top = y;
                while y < HEIGHT && lit(y) {
                    y += 1;
                }
                if layers.len() == layer {
                    layers.push(vec![(1, 0); WIDTH as usize]);
                }
                layers[layer][x as usize] = (top, y - 1);
                layer += 1;
            }
        }
        layers
    }
}

const BAND: usize = 8;
const MOST: usize = 8000;

struct Ink {
    rows: [[u8; WIDTH as usize]; BAND],
    first: usize,
    dashed: bool,
    points: Vec<(u16, u8, u8)>,
}

impl Ink {
    fn line(&mut self, from: (f64, f64), to: (f64, f64)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let along = if libm::fabs(dx) > libm::fabs(dy) {
            from.0 + to.0
        } else {
            from.1 + to.1
        };
        if self.dashed && (along / 2.0) as i32 / 8 % 2 == 1 {
            return;
        }
        let length = (dx * dx + dy * dy).max(1e-9);
        let range = |a: f64, b: f64, end: usize| {
            let low = libm::floor(a.min(b) - 1.5).max(0.0) as usize;
            low..(libm::ceil(a.max(b) + 2.5).max(0.0) as usize).min(end)
        };
        for y in range(from.1, to.1, HEIGHT as usize) {
            for x in range(from.0, to.0, WIDTH as usize) {
                let (u, v) = (x as f64 - from.0, y as f64 - from.1);
                let t = ((u * dx + v * dy) / length).clamp(0.0, 1.0);
                let (u, v) = (u - t * dx, v - t * dy);
                let cover = 1.5 - libm::sqrt(u * u + v * v);
                if cover > 0.0 && y >= self.first && y < self.first + BAND {
                    let alpha = (cover.min(1.0) * 255.0) as u8;
                    let ink = &mut self.rows[y % BAND][x];
                    *ink = (*ink).max(alpha);
                }
            }
        }
    }

    fn finish(&mut self, until: usize) {
        while self.first < until {
            let y = self.first;
            let row = core::mem::replace(&mut self.rows[y % BAND], [0; WIDTH as usize]);
            for (x, alpha) in row.into_iter().enumerate().filter(|(_, alpha)| *alpha > 0) {
                if self.points.len() < MOST {
                    self.points.push((x as u16, y as u8, alpha));
                }
            }
            self.first += 1;
        }
    }
}

pub fn trace(f: &dyn Fn(f64, f64) -> f64, relation: Relation, window: &Window) -> Curve {
    let point = |column: f64, row: f64| {
        let (x, y) = (column * CELL as f64, row * CELL as f64);
        f(window.x_at(x, WIDTH), window.y_at(y, HEIGHT))
    };
    let cross = |a: f64, b: f64, at: &dyn Fn(f64) -> (f64, f64)| {
        if !(a.is_finite() && b.is_finite()) || (a < 0.0) == (b < 0.0) {
            return None;
        }
        let place = at(a / (a - b));
        let smallest = libm::fabs(a).min(libm::fabs(b));
        let root = smallest == 0.0 || libm::fabs(point(place.0, place.1)) < smallest;
        root.then_some(place)
    };
    let mut shade = Mask::new();
    let mut edge = Ink {
        rows: [[0; WIDTH as usize]; BAND],
        first: 0,
        dashed: relation != Relation::Equal,
        points: Vec::new(),
    };
    let line = |row: usize| -> Vec<f64> {
        let columns = 0..=COLUMNS;
        columns
            .map(|column| point(column as f64, row as f64))
            .collect()
    };
    let mut above = line(0);
    for row in 0..ROWS {
        let below = line(row + 1);
        let v = row as f64;
        edge.finish((row * CELL).saturating_sub(2));
        for column in 0..COLUMNS {
            let u = column as f64;
            let [a, b, c, d] = [
                above[column],
                above[column + 1],
                below[column],
                below[column + 1],
            ];
            let inside = match relation {
                Relation::Equal => false,
                Relation::Below => a < 0.0,
                Relation::Above => a > 0.0,
            };
            if inside {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    shade.set((column * CELL) as i32 + dx, (row * CELL) as i32 + dy);
                }
            }
            let points = [
                cross(a, b, &|t| (u + t, v)),
                cross(b, d, &|t| (u + 1.0, v + t)),
                cross(c, d, &|t| (u + t, v + 1.0)),
                cross(a, c, &|t| (u, v + t)),
            ];
            let mut points = points
                .into_iter()
                .flatten()
                .map(|(x, y)| (x * CELL as f64, y * CELL as f64));
            while let (Some(from), Some(to)) = (points.next(), points.next()) {
                edge.line(from, to);
            }
        }
        above = below;
    }
    edge.finish(HEIGHT as usize);
    Curve {
        edge: Rc::new(edge.points),
        shade: shade.runs(),
    }
}

impl Curve {
    pub fn draw(&self, plot: &mut Plot, color: u16) {
        for runs in &self.shade {
            plot.push_runs(color, 70, runs.clone(), 1);
        }
        let rect = Rect {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        };
        plot.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Points(self.edge.clone()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(curve: &Curve, window: &Window, x: f64, y: f64) -> bool {
        let column = libm::round(window.column(x, WIDTH)) as i32;
        let row = libm::round(window.row(y, HEIGHT)) as i32;
        let near = |&(x, y, alpha): &(u16, u8, u8)| {
            alpha > 200 && (i32::from(x) - column).abs() <= 1 && (i32::from(y) - row).abs() <= 1
        };
        curve.edge.iter().any(near)
    }

    #[test]
    fn traces_curves_and_skips_poles() {
        let window = Window::new(-10.0, 10.0, -5.0625, 5.0625);
        let circle = trace(&|x, y| x * x + y * y - 9.0, Relation::Equal, &window);
        for angle in 0..24 {
            let (s, c) = (f64::from(angle) * 0.2618).sin_cos();
            assert!(lit(&circle, &window, 3.0 * c, 3.0 * s));
        }
        assert!(!lit(&circle, &window, 0.0, 0.0) && circle.shade.is_empty());
        let pole = trace(&|x, _| 1.0 / (x - 0.03), Relation::Equal, &window);
        assert!(pole.edge.is_empty());
        let vertical = trace(&|x, _| x - 2.0, Relation::Equal, &window);
        assert!(lit(&vertical, &window, 2.0, 4.0) && !lit(&vertical, &window, 3.0, 0.0));
        let half = trace(&|x, y| y - x, Relation::Below, &window);
        assert!(!half.shade.is_empty() && !half.edge.is_empty());
        let solid = trace(&|x, y| y - x, Relation::Equal, &window);
        for offset in 0..8 {
            let shift = f64::from(offset) * 0.0625;
            let dashed = trace(&|x, y| y - x - shift, Relation::Below, &window);
            let (dashed, solid) = (dashed.edge.len(), solid.edge.len());
            assert!(dashed * 4 > solid && dashed * 5 < solid * 4);
        }
    }
}
