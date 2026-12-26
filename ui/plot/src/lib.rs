// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use graphite_ui::{FINE, Command, Font, Shape, Theme, Ui, color::*, text_size};
use librecalc_numeric::Float;
use librecalc_shared::shared;
use n0120_hardware::{Rect, keyboard::Key};

pub const CURVES: [u16; 6] = [
    RED_500,
    BLUE_500,
    EMERALD_600,
    AMBER_600,
    VIOLET_500,
    ROSE_500,
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Window {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Default for Window {
    fn default() -> Self {
        Window {
            x_min: -10.0,
            x_max: 10.0,
            y_min: -6.0,
            y_max: 6.0,
        }
    }
}

impl Window {
    pub const fn new(x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> Self {
        Window {
            x_min,
            x_max,
            y_min,
            y_max,
        }
    }

    #[shared("librecalc_plot_window_valid", Window)]
    pub fn is_valid(&self) -> bool {
        [self.x_min, self.x_max, self.y_min, self.y_max]
            .iter()
            .all(|v| v.is_finite())
            && self.x_max > self.x_min
            && self.y_max > self.y_min
    }

    #[shared("librecalc_plot_window_x_at", Window)]
    pub fn x_at(&self, column: f64, width: i16) -> f64 {
        self.x_min + (column + 0.5) * (self.x_max - self.x_min) / f64::from(width)
    }

    #[shared("librecalc_plot_window_y_at", Window)]
    pub fn y_at(&self, row: f64, height: i16) -> f64 {
        self.y_max - (row + 0.5) * (self.y_max - self.y_min) / f64::from(height)
    }

    #[shared("librecalc_plot_window_column", Window)]
    pub fn column(&self, x: f64, width: i16) -> f64 {
        (x - self.x_min) / (self.x_max - self.x_min) * f64::from(width) - 0.5
    }

    #[shared("librecalc_plot_window_row", Window)]
    pub fn row(&self, y: f64, height: i16) -> f64 {
        (self.y_max - y) / (self.y_max - self.y_min) * f64::from(height) - 0.5
    }

    #[shared("librecalc_plot_window_zoom", Window)]
    pub fn zoom(&mut self, factor: f64, x: f64, y: f64) {
        self.set(Window {
            x_min: x + (self.x_min - x) * factor,
            x_max: x + (self.x_max - x) * factor,
            y_min: y + (self.y_min - y) * factor,
            y_max: y + (self.y_max - y) * factor,
        });
    }

    fn set(&mut self, next: Window) {
        let apart =
            |low: f64, high: f64| high - low > 1e-11 * libm::fabs(low).max(libm::fabs(high));
        if next.is_valid() && apart(next.x_min, next.x_max) && apart(next.y_min, next.y_max) {
            *self = next;
        }
    }

    #[shared("librecalc_plot_window_pan", Window)]
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let (w, h) = (self.x_max - self.x_min, self.y_max - self.y_min);
        self.set(Window {
            x_min: self.x_min + dx * w,
            x_max: self.x_max + dx * w,
            y_min: self.y_min + dy * h,
            y_max: self.y_max + dy * h,
        });
    }

    /// Fits y to these values, with a margin. Leaves it if there are no finite values; the
    /// highest and lowest 2 % are left out when there are many, so poles don't flatten the rest.
    pub fn fit_y(&mut self, values: impl Iterator<Item = f64>) {
        let mut values: Vec<f64> = values.filter(|v| v.is_finite()).collect();
        if values.is_empty() {
            return;
        }
        librecalc_numeric::sort_f64(&mut values);
        let cut = if values.len() >= 50 {
            values.len() / 50
        } else {
            0
        };
        let (low, high) = (values[cut], values[values.len() - 1 - cut]);
        (self.y_min, self.y_max) = padded(low, high);
    }

    pub fn fit(&mut self, points: impl Iterator<Item = (f64, f64)> + Clone) {
        if let Some(range) = extent(points.clone().map(|p| p.0)) {
            (self.x_min, self.x_max) = range;
        }
        if let Some(range) = extent(points.map(|p| p.1)) {
            (self.y_min, self.y_max) = range;
        }
    }

    #[shared("librecalc_plot_window_navigate", Window)]
    pub fn navigate(&mut self, ui: &mut Ui) -> bool {
        let before = *self;
        let (cx, cy) = (
            0.5 * (self.x_min + self.x_max),
            0.5 * (self.y_min + self.y_max),
        );
        if ui.take(Key::Left) {
            self.pan(-0.1, 0.0);
        } else if ui.take(Key::Right) {
            self.pan(0.1, 0.0);
        } else if ui.take(Key::Up) {
            self.pan(0.0, 0.1);
        } else if ui.take(Key::Down) {
            self.pan(0.0, -0.1);
        } else if ui.take(Key::Plus) {
            self.zoom(1.0 / 1.5, cx, cy);
        } else if ui.take(Key::Minus) {
            self.zoom(1.5, cx, cy);
        }
        *self != before
    }
}

fn extent(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let (low, high) = values
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(v), h.max(v))
        });
    low.is_finite().then(|| padded(low, high))
}

fn padded(low: f64, high: f64) -> (f64, f64) {
    if high - low <= 1e-12 * (1.0 + libm::fabs(low)) {
        let half = if low == 0.0 {
            1.0
        } else {
            libm::fabs(low) * 0.5
        };
        return (low - half, high + half);
    }
    let margin = (high - low) * 0.1;
    (low - margin, high + margin)
}

#[shared("librecalc_plot_tick_step")]
pub fn tick_step(min: f64, max: f64, count: f64) -> f64 {
    let raw = (max - min) / count.max(1.0);
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let power = libm::pow(10.0, libm::floor(libm::log10(raw)));
    let fraction = raw / power;
    let nice = if fraction < 1.5 {
        1.0
    } else if fraction < 3.5 {
        2.0
    } else if fraction < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * power
}

/// The multiples of `step` from `min` to `max`: none when there are too many, or when `step` is
/// too small to tell them apart.
pub fn ticks(min: f64, max: f64, step: f64) -> impl Iterator<Item = f64> {
    let first = libm::ceil(min / step) * step;
    let span = (max - first) / step;
    let distinct = min + step > min && max - step < max;
    let count = if distinct && (0.0..=1000.0).contains(&span) {
        span as usize + 1
    } else {
        0
    };
    (0..count).map(move |index| first + index as f64 * step)
}

#[shared("librecalc_plot_tick_label")]
pub fn tick_label(value: f64, step: f64) -> String {
    let value = if libm::fabs(value) < step * 1e-6 {
        0.0
    } else {
        value
    };
    let place = libm::floor(libm::log10(step) + 1e-9);
    let decimals = (-place).clamp(0.0, 12.0) as usize;
    if libm::fabs(value) >= 1e7 || (value != 0.0 && libm::fabs(value) < 1e-4) {
        let digits = libm::floor(libm::log10(libm::fabs(value))) - place;
        let digits = digits.clamp(0.0, 12.0) as usize;
        let text = alloc::format!("{:.digits$e}", Float(value));
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = match digits.contains('.') {
            true => digits.trim_end_matches('0').trim_end_matches('.'),
            false => digits,
        };
        return alloc::format!("{digits}E{power}");
    }
    alloc::format!("{:.decimals$}", Float(value))
}

/// The row of a curve where its domain ends, between a defined and an undefined x: a circle would
/// otherwise stop short of the axis.
fn band(center: f64, up: f64, down: f64) -> [i16; 4] {
    let reach = |slope: f64| {
        let (half, soft) = (libm::sqrt(1.0 + slope * slope), 0.5 * (1.0 + slope));
        (half - soft, half + soft)
    };
    let ((up, above), (down, below)) = (reach(up), reach(down));
    let center = center + 0.5;
    [center - above, center - up, center + down, center + below]
        .map(|row| libm::round(row * FINE).clamp(-32000.0, 32000.0) as i16)
}

fn domain_edge(row: &mut dyn FnMut(f64) -> Option<f64>, inside: f64, outside: f64) -> Option<f64> {
    let (mut inside, mut outside) = (inside, outside);
    for _ in 0..20 {
        let middle = 0.5 * (inside + outside);
        if row(middle).is_some() {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    row(inside)
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub background: u16,
    pub grid: u16,
    pub axis: u16,
    pub label: u16,
    pub text: u16,
}

impl From<&Theme> for Colors {
    fn from(theme: &Theme) -> Self {
        Colors {
            background: theme.background,
            grid: theme.surface,
            axis: theme.secondary,
            label: theme.secondary,
            text: theme.text,
        }
    }
}

pub struct Plot {
    pub width: i16,
    pub height: i16,
    pub window: Window,
    pub colors: Colors,
    commands: Vec<Command>,
}

impl Plot {
    #[shared("librecalc_plot_plot_new", Plot)]
    pub fn new(width: i16, height: i16, window: Window, theme: &Theme) -> Self {
        let mut plot = Self::blank(width, height, window, theme);
        plot.axes();
        plot
    }

    #[shared("librecalc_plot_plot_blank", Plot)]
    pub fn blank(width: i16, height: i16, window: Window, theme: &Theme) -> Self {
        let colors = Colors::from(theme);
        let mut plot = Plot {
            width,
            height,
            window,
            colors,
            commands: Vec::new(),
        };
        plot.rect(
            Rect {
                x: 0,
                y: 0,
                width,
                height,
            },
            colors.background,
            255,
        );
        plot
    }

    #[shared("librecalc_plot_plot_axes", Plot)]
    pub fn axes(&mut self) {
        if !self.window.is_valid() {
            return;
        }
        let Window {
            x_min,
            x_max,
            y_min,
            y_max,
        } = self.window;
        let (w, h) = (self.width, self.height);
        let x_step = tick_step(x_min, x_max, f64::from(w) / 60.0);
        let y_step = tick_step(y_min, y_max, f64::from(h) / 40.0);
        let colors = self.colors;
        let axis_row = libm::round(self.window.row(0.0, h)).clamp(0.0, f64::from(h - 1)) as i16;
        let axis_column =
            libm::round(self.window.column(0.0, w)).clamp(0.0, f64::from(w - 1)) as i16;

        let mut labels = Vec::new();
        for x in ticks(x_min, x_max, x_step) {
            let column = libm::round(self.window.column(x, w)) as i16;
            self.rect(
                Rect {
                    x: column,
                    y: 0,
                    width: 1,
                    height: h,
                },
                colors.grid,
                255,
            );
            if libm::fabs(x) > x_step * 1e-6 {
                labels.push((tick_label(x, x_step), column, true));
            }
        }
        for y in ticks(y_min, y_max, y_step) {
            let row = libm::round(self.window.row(y, h)) as i16;
            self.rect(
                Rect {
                    x: 0,
                    y: row,
                    width: w,
                    height: 1,
                },
                colors.grid,
                255,
            );
            if libm::fabs(y) > y_step * 1e-6 {
                labels.push((tick_label(y, y_step), row, false));
            }
        }
        self.rect(
            Rect {
                x: 0,
                y: axis_row,
                width: w,
                height: 1,
            },
            colors.axis,
            255,
        );
        self.rect(
            Rect {
                x: axis_column,
                y: 0,
                width: 1,
                height: h,
            },
            colors.axis,
            255,
        );
        for (text, at, along_x) in labels {
            let size = text_size(&text, Font::Small);
            let (x, y) = if along_x {
                let below = axis_row + 3;
                let y = if below + size.height > h {
                    axis_row - size.height - 1
                } else {
                    below
                };
                (at - size.width / 2, y)
            } else {
                let right = axis_column + 4;
                let x = if right + size.width > w {
                    axis_column - size.width - 3
                } else {
                    right
                };
                (x, at - size.height / 2)
            };
            if x >= 0 && x + size.width <= w && y >= 0 && y + size.height <= h {
                self.text_at(&text, x, y, Font::Small, colors.label);
            }
        }
    }

    #[shared("librecalc_plot_plot_pixel", Plot)]
    pub fn pixel(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.window.column(x, self.width),
            self.window.row(y, self.height),
        )
    }

    #[shared("librecalc_plot_plot_rect", Plot)]
    pub fn rect(&mut self, rect: Rect, color: u16, alpha: u8) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        self.commands.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Fill { radius: 0, alpha },
        });
    }

    #[shared("librecalc_plot_plot_text_at", Plot)]
    pub fn text_at(&mut self, text: &str, x: i16, y: i16, font: Font, color: u16) {
        let size = text_size(text, font);
        let rect = Rect {
            x,
            y,
            width: size.width,
            height: size.height,
        };
        self.commands.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Text(text.into(), font),
        });
    }

    #[shared("librecalc_plot_plot_label", Plot)]
    pub fn label(&mut self, text: &str, x: f64, y: f64, color: u16) {
        let size = text_size(text, Font::Small);
        let (column, row) = self.pixel(x, y);
        let left = (column as i16 - size.width / 2).clamp(1, (self.width - size.width - 1).max(1));
        let top = (row as i16 - size.height - 3).clamp(1, (self.height - size.height - 1).max(1));
        self.text_at(text, left, top, Font::Small, color);
    }

    #[shared("librecalc_plot_plot_runs", Plot)]
    pub fn runs(&self) -> Vec<(i16, i16)> {
        alloc::vec![(1, 0); self.width.max(0) as usize]
    }

    #[shared("librecalc_plot_plot_add_run", Plot)]
    pub fn add_run(&self, runs: &mut [(i16, i16)], column: i32, a: f64, b: f64) {
        let Some(run) = usize::try_from(column)
            .ok()
            .and_then(|column| runs.get_mut(column))
        else {
            return;
        };
        if !(a.is_finite() && b.is_finite()) {
            return;
        }
        let h = f64::from(self.height);
        let (top, bottom) = (libm::round(a.min(b)), libm::round(a.max(b)));
        if bottom < 0.0 || top >= h {
            return;
        }
        let (top, bottom) = (top.max(0.0) as i16, bottom.min(h - 1.0) as i16);
        *run = if run.0 > run.1 {
            (top, bottom)
        } else {
            (run.0.min(top), run.1.max(bottom))
        };
    }

    #[shared("librecalc_plot_plot_push_runs", Plot)]
    pub fn push_runs(&mut self, color: u16, alpha: u8, runs: Vec<(i16, i16)>, thickness: u8) {
        if runs.iter().all(|run| run.0 > run.1) {
            return;
        }
        let grow = i16::from(thickness).max(1) - 1;
        let runs = runs
            .into_iter()
            .map(|(top, bottom)| {
                if top > bottom {
                    (top, bottom)
                } else {
                    (top, (bottom + grow).min(self.height - 1))
                }
            })
            .collect();
        let rect = Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        };
        self.commands.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Columns {
                runs,
                width: thickness,
                alpha,
            },
        });
    }

    /// The curve y = f(x), sampled once per pixel column, 2 pixels thick. It breaks where f is
    /// undefined and across jumps that leave the view (poles).
    #[shared("librecalc_plot_plot_curve", Plot)]
    pub fn curve(&mut self, color: u16, f: &mut dyn FnMut(f64) -> f64) {
        self.curve_between(color, f, self.window.x_min, self.window.x_max);
    }

    #[shared("librecalc_plot_plot_curve_between", Plot)]
    pub fn curve_between(&mut self, color: u16, f: &mut dyn FnMut(f64) -> f64, from: f64, to: f64) {
        if !self.window.is_valid() {
            return;
        }
        let (w, h) = (self.width, self.height);
        let limit = f64::from(h) * 4.0;
        let window = self.window;
        let row = |y: f64| Some(window.row(y, h)).filter(|row| row.is_finite());
        let clamped = |row: f64| row.clamp(-limit, limit + f64::from(h));
        let half = (window.x_max - window.x_min) / f64::from(w) / 2.0;
        let place = |column: i16| window.x_at(f64::from(column), w);
        let inside = |x: f64| x + half >= from && x - half <= to;
        let rows: Vec<Option<f64>> = (0..w)
            .map(|column| {
                let x = place(column);
                inside(x).then(|| row(f(x.clamp(from, to)))).flatten()
            })
            .collect();
        let mut runs = alloc::vec![[1, 0, 0, 0]; w as usize];
        let mut linked = false;
        for column in 0..w {
            let at = column as usize;
            let next = rows.get(at + 1).copied().flatten();
            let before = at.checked_sub(1).and_then(|at| rows[at]);
            let Some(current) = rows[at] else {
                linked = false;
                continue;
            };
            let link = next.is_some_and(|next| {
                // A jump across the whole view is a pole, unless the midpoint is between.
                libm::fabs(next - current) <= f64::from(h) || {
                    let middle = row(f(place(column) + half)).unwrap_or(f64::NAN);
                    middle > current.min(next) && middle < current.max(next)
                }
            });
            let mut edge = |outside: f64| {
                let x = place(column).clamp(from, to);
                let edge = domain_edge(&mut |x| row(f(x)), x, outside.clamp(from, to));
                let near = |edge: &f64| libm::fabs(edge - current) <= f64::from(h);
                edge.filter(near).map(|edge| 2.0 * edge - current)
            };
            let left = match before {
                Some(before) => Some(before).filter(|_| linked),
                None => edge(place(column - 1)),
            };
            let right = match next {
                Some(next) => Some(next).filter(|_| link),
                None => edge(place(column + 1)),
            };
            linked = link;
            let center = clamped(current);
            let (mut up, mut down) = (0.0f64, 0.0f64);
            for side in [left, right].into_iter().flatten() {
                let step = clamped(side) - center;
                up = up.max(-step);
                down = down.max(step);
            }
            runs[at] = band(center, up, down);
        }
        self.push_smooth(color, runs);
    }

    #[shared("librecalc_plot_plot_segment", Plot)]
    pub fn push_smooth(&mut self, color: u16, runs: Vec<[i16; 4]>) {
        let rect = Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        };
        self.commands.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Smooth { runs, alpha: 255 },
        });
    }

    pub fn segment(&mut self, color: u16, from: (f64, f64), to: (f64, f64)) {
        self.polyline(color, &[from, to]);
    }

    #[shared("librecalc_plot_plot_polyline", Plot)]
    pub fn polyline(&mut self, color: u16, points: &[(f64, f64)]) {
        let mut runs = self.runs();
        let bound = 4.0 * f64::from(self.width.max(self.height));
        for pair in points.windows(2) {
            let (x0, y0) = self.pixel(pair[0].0, pair[0].1);
            let (x1, y1) = self.pixel(pair[1].0, pair[1].1);
            if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                continue;
            }
            let ((x0, y0), (x1, y1)) = if x0 <= x1 {
                ((x0, y0), (x1, y1))
            } else {
                ((x1, y1), (x0, y0))
            };
            if x1 < -1.0 || x0 > f64::from(self.width) {
                continue;
            }
            let slope = if x1 - x0 > 1e-9 {
                (y1 - y0) / (x1 - x0)
            } else {
                0.0
            };
            if x1 - x0 >= 2.0 && libm::fabs(y1 - y0) >= 0.5 {
                let mut smooth = alloc::vec![[1, 0, 0, 0]; self.width as usize];
                for (column, run) in smooth.iter_mut().enumerate() {
                    let x = column as f64;
                    if x >= x0 - 0.5 && x <= x1 + 0.5 {
                        let y = (y0 + (x - x0) * slope).clamp(-bound, bound);
                        *run = band(y, libm::fabs(slope), libm::fabs(slope));
                    }
                }
                self.push_smooth(color, smooth);
                continue;
            }
            let y_at = |x: f64| {
                if x1 - x0 > 1e-9 {
                    y0 + (x - x0) * slope
                } else {
                    y0
                }
            };
            let first = libm::round(x0.max(-1.0)) as i32;
            let last = libm::round(x1.min(f64::from(self.width))) as i32;
            for column in first..=last {
                let left = (f64::from(column) - 0.5).max(x0);
                let right = (f64::from(column) + 0.5).min(x1);
                let (a, b) = if x1 - x0 > 1e-9 {
                    (y_at(left), y_at(right))
                } else {
                    (y0, y1)
                };
                self.add_run(
                    &mut runs,
                    column,
                    a.clamp(-bound, bound),
                    b.clamp(-bound, bound),
                );
            }
        }
        self.push_runs(color, 255, runs, 2);
    }

    #[shared("librecalc_plot_plot_dot", Plot)]
    pub fn dot(&mut self, color: u16, x: f64, y: f64, radius: i16) {
        let (column, row) = self.pixel(x, y);
        if !(column.is_finite() && row.is_finite()) {
            return;
        }
        let (column, row) = (libm::round(column) as i32, libm::round(row) as i32);
        let r = i32::from(radius);
        if column + r < 0
            || row + r < 0
            || column - r > i32::from(self.width)
            || row - r > i32::from(self.height)
        {
            return;
        }
        let rect = Rect {
            x: (column - r) as i16,
            y: (row - r) as i16,
            width: 2 * radius + 1,
            height: 2 * radius + 1,
        };
        self.commands.push(Command {
            rect,
            clip: rect,
            color,
            shape: Shape::Fill {
                radius: radius as u16 + 1,
                alpha: 255,
            },
        });
    }

    #[shared("librecalc_plot_plot_cross", Plot)]
    pub fn cross(&mut self, color: u16, x: f64, y: f64) {
        let (column, row) = self.pixel(x, y);
        if !(column.is_finite() && row.is_finite()) || column.abs() > 1e4 || row.abs() > 1e4 {
            return;
        }
        let (column, row) = (libm::round(column) as i16, libm::round(row) as i16);
        self.rect(
            Rect {
                x: column - 3,
                y: row,
                width: 7,
                height: 1,
            },
            color,
            255,
        );
        self.rect(
            Rect {
                x: column,
                y: row - 3,
                width: 1,
                height: 7,
            },
            color,
            255,
        );
    }

    #[shared("librecalc_plot_plot_bar", Plot)]
    pub fn bar(&mut self, color: u16, alpha: u8, from: (f64, f64), to: (f64, f64)) {
        let (x0, y0) = from;
        let (x1, y1) = to;
        let (c0, r0) = self.pixel(x0, y0);
        let (c1, r1) = self.pixel(x1, y1);
        let bound = 4.0 * f64::from(self.width.max(self.height));
        let c = |v: f64| libm::round(v.clamp(-bound, bound)) as i16;
        let (left, right) = (c(c0.min(c1)), c(c0.max(c1)));
        let (top, bottom) = (c(r0.min(r1)), c(r0.max(r1)));
        self.rect(
            Rect {
                x: left,
                y: top,
                width: (right - left).max(1),
                height: (bottom - top).max(1),
            },
            color,
            alpha,
        );
    }

    #[shared("librecalc_plot_plot_fill_under", Plot)]
    pub fn fill_under(
        &mut self,
        color: u16,
        alpha: u8,
        f: &mut dyn FnMut(f64) -> f64,
        from: f64,
        to: f64,
    ) {
        let (w, h) = (self.width, self.height);
        let zero = self.window.row(0.0, h);
        let mut runs = self.runs();
        for column in 0..w {
            let x = self.window.x_at(f64::from(column), w);
            if x < from || x > to {
                continue;
            }
            let row = self.window.row(f(x), h);
            self.add_run(
                &mut runs,
                i32::from(column),
                row.clamp(-1.0, f64::from(h)),
                zero.clamp(-1.0, f64::from(h)),
            );
        }
        self.push_runs(color, alpha, runs, 1);
    }

    #[shared("librecalc_plot_plot_vertical", Plot)]
    pub fn vertical(&mut self, color: u16, x: f64) {
        let column = self.window.column(x, self.width);
        if column.is_finite() && column >= -1.0 && column <= f64::from(self.width) {
            self.rect(
                Rect {
                    x: libm::round(column) as i16,
                    y: 0,
                    width: 1,
                    height: self.height,
                },
                color,
                255,
            );
        }
    }

    #[shared("librecalc_plot_plot_horizontal", Plot)]
    pub fn horizontal(&mut self, color: u16, y: f64) {
        let row = self.window.row(y, self.height);
        if row.is_finite() && row >= -1.0 && row <= f64::from(self.height) {
            self.rect(
                Rect {
                    x: 0,
                    y: libm::round(row) as i16,
                    width: self.width,
                    height: 1,
                },
                color,
                255,
            );
        }
    }

    #[shared("librecalc_plot_plot_cursor", Plot)]
    pub fn cursor(&mut self, color: u16, x: f64, y: f64) {
        let (column, row) = self.pixel(x, y);
        if !(column.is_finite() && row.is_finite()) {
            return;
        }
        let (column, row) = (libm::round(column) as i16, libm::round(row) as i16);
        let guide = self.colors.axis;
        for y in (0..self.height).step_by(4) {
            self.rect(
                Rect {
                    x: column,
                    y,
                    width: 1,
                    height: 2,
                },
                guide,
                160,
            );
        }
        if row >= 0 && row < self.height {
            for x in (0..self.width).step_by(4) {
                self.rect(
                    Rect {
                        x,
                        y: row,
                        width: 2,
                        height: 1,
                    },
                    guide,
                    160,
                );
            }
        }
        let ring = Rect {
            x: column - 5,
            y: row - 5,
            width: 11,
            height: 11,
        };
        self.commands.push(Command {
            rect: ring,
            clip: ring,
            color: self.colors.background,
            shape: Shape::Fill {
                radius: 6,
                alpha: 255,
            },
        });
        self.commands.push(Command {
            rect: ring,
            clip: ring,
            color,
            shape: Shape::Outline {
                radius: 6,
                alpha: 255,
            },
        });
        let dot = Rect {
            x: column - 2,
            y: row - 2,
            width: 5,
            height: 5,
        };
        self.commands.push(Command {
            rect: dot,
            clip: dot,
            color,
            shape: Shape::Fill {
                radius: 3,
                alpha: 255,
            },
        });
    }

    #[shared("librecalc_plot_plot_push", Plot)]
    pub fn push(&mut self, command: Command) {
        self.commands.push(command);
    }

    #[shared("librecalc_plot_plot_finish", Plot)]
    pub fn finish(self) -> Vec<Command> {
        self.commands
    }
}
