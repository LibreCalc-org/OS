// SPDX-License-Identifier: GPL-3.0-only

use crate::functions::{Problem, shared};
use alloc::{format, string::String, vec, vec::Vec};
use core::f32::consts::{FRAC_PI_2, PI as HALF_TURN, TAU};
use core::f64::consts::PI;
use graphite_plot::CURVES;
use librecalc_eigenmath as eigenmath;
use librecalc_math::AngleMode;
use librecalc_numeric::{Angle, Expr, Names, format as show, parse, solve, value_of};

pub const ENTRIES: usize = 3;
pub const N: usize = 23;
const LAST: usize = N - 1;
pub const POINTS: usize = N * N;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Surface,
    SolidX,
    SolidY,
}

pub struct Entry {
    pub kind: Kind,
    expr: Expr,
    body: String,
    bounds: Option<Bounds>,
}

struct Bounds {
    text: [String; 2],
    value: [f64; 2],
}

pub fn entry_color(index: usize) -> u16 {
    CURVES[index]
}

fn arguments(text: &str) -> Option<Vec<&str>> {
    let inner = text.strip_prefix("rev(")?;
    let (mut depth, mut start, mut found) = (0, 0, Vec::new());
    for (at, c) in inner.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                found.push(&inner[start..at]);
                return (at + 1 == inner.len()).then_some(found);
            }
            ')' => depth -= 1,
            ',' if depth == 0 => {
                found.push(&inner[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    found.push(&inner[start..]);
    Some(found)
}

pub fn classify(text: &str, angle: Angle) -> Result<Entry, Option<Problem>> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let names = Names {
        variables: &["x", "y"],
        constant: Some(&shared),
        ..Names::default()
    };
    let compile = |text: &str| {
        let text = graphite_ui::shared::expand(text);
        parse(&text, &names, angle).map_err(Problem::of)
    };
    if text.starts_with("rev(") {
        let arguments = arguments(&text);
        let Some([body, variable, a, b]) = arguments.as_deref() else {
            return Err(Some(Problem::Syntax));
        };
        let expr = compile(body)?;
        let kind = match (*variable, expr.uses_variable(0), expr.uses_variable(1)) {
            ("x", true, true) => return Err(Some(Problem::Unknown("y".into()))),
            ("y", true, _) => return Err(Some(Problem::Unknown("x".into()))),
            ("x", false, true) | ("y", ..) => Kind::SolidY,
            ("x", ..) => Kind::SolidX,
            _ => return Err(Some(Problem::Syntax)),
        };
        let bound = |text: &str| {
            let value = compile(text)?.eval(&[]);
            value
                .is_finite()
                .then_some(value)
                .ok_or(Some(Problem::Syntax))
        };
        let mut bounds = Bounds {
            value: [bound(a)?, bound(b)?],
            text: [(*a).into(), (*b).into()],
        };
        if bounds.value[0] > bounds.value[1] {
            bounds.value.reverse();
            bounds.text.reverse();
        }
        return Ok(Entry {
            kind,
            expr,
            body: (*body).into(),
            bounds: Some(bounds),
        });
    }
    let body = match text.split_once('=') {
        Some(("z", body)) => body,
        Some(_) => return Err(Some(Problem::Syntax)),
        None => &text,
    };
    Ok(Entry {
        kind: Kind::Surface,
        expr: compile(body)?,
        body: body.into(),
        bounds: None,
    })
}

impl Entry {
    fn radius(&self, s: f64) -> f64 {
        match self.kind {
            Kind::SolidY => self.expr.eval(&[f64::NAN, s]),
            _ => self.expr.eval(&[s, f64::NAN]),
        }
    }

    pub fn volume_text(&self, angle: Angle) -> Option<String> {
        let Bounds {
            text: [from, to],
            value: [a, b],
        } = self.bounds.as_ref()?;
        let square = &mut |s| {
            let r = self.radius(s);
            r * r
        };
        let numeric = PI * solve::integral(square, *a, *b);
        if !numeric.is_finite() {
            return Some(format!("V = {}", show(f64::NAN, 6)));
        }
        let number = show(numeric, 6);
        let variable = if self.kind == Kind::SolidX { "x" } else { "y" };
        let exact = exact(
            &format!("π*int(({})^2,{variable},{from},{to})", self.body),
            angle,
        )
        .filter(|text| {
            !text.contains('.')
                && *text != number
                && value_of(text, angle).is_some_and(|check| {
                    libm::fabs(check - numeric) <= 1e-6 * libm::fabs(numeric).max(1.0)
                })
        });
        Some(match exact {
            Some(exact) => format!("V = {exact} ≈ {number}"),
            None => format!("V ≈ {number}"),
        })
    }
}

fn exact(input: &str, angle: Angle) -> Option<String> {
    eigenmath::set_angle_mode(match angle {
        Angle::Rad => AngleMode::Rad,
        Angle::Deg => AngleMode::Deg,
        Angle::Grad => AngleMode::Grad,
    });
    for (name, value) in graphite_ui::shared::variables() {
        if name != "x" && name != "y" {
            let _ = eigenmath::assign(&name, &value);
        }
    }
    let mut out = vec![0u8; 256];
    let length = eigenmath::eval(input, &mut out).ok()?;
    out.truncate(length);
    String::from_utf8(out).ok().filter(|text| text.len() <= 48)
}

pub fn sin_cos(angle: f32) -> (f32, f32) {
    (sin(angle), sin(angle + FRAC_PI_2))
}

#[inline(never)]
fn sin(angle: f32) -> f32 {
    let mut x = angle - TAU * (angle / TAU) as i32 as f32;
    if x > HALF_TURN {
        x -= TAU;
    } else if x < -HALF_TURN {
        x += TAU;
    }
    if x > FRAC_PI_2 {
        x = HALF_TURN - x;
    } else if x < -FRAC_PI_2 {
        x = -HALF_TURN - x;
    }
    let s = x * x;
    x * (1.0 - s / 6.0 * (1.0 - s / 20.0 * (1.0 - s / 42.0 * (1.0 - s / 72.0))))
}

struct Grid {
    kind: Kind,
    ends: [f64; 2],
    values: Vec<f32>,
}

impl Grid {
    fn along(&self, i: usize) -> f64 {
        let [from, to] = self.ends;
        let (i, last) = if self.kind == Kind::Surface {
            (i, LAST)
        } else {
            (i.clamp(1, LAST - 1) - 1, LAST - 2)
        };
        from + (to - from) * i as f64 / last as f64
    }
}

pub struct Scene {
    grids: [Option<Grid>; ENTRIES],
    ring: [(f32, f32); N],
    center: [f64; 3],
    scale: [f64; 3],
    pub half: [f32; 3],
    pub min_z: f64,
    pub max_z: f64,
    pub any_surface: bool,
    pub upright: bool, // only solids about the y-axis, which then points up
}

fn evaluate(entry: &Entry, range: f64) -> Option<Grid> {
    let ends = entry
        .bounds
        .as_ref()
        .map_or([-range, range], |bounds| bounds.value);
    if ends[0] == ends[1] {
        return None;
    }
    let mut grid = Grid {
        kind: entry.kind,
        ends,
        values: Vec::new(),
    };
    let values = if entry.kind == Kind::Surface {
        (0..POINTS)
            .map(|p| entry.expr.eval(&[grid.along(p % N), grid.along(p / N)]) as f32)
            .collect()
    } else {
        (0..N)
            .map(|i| match i {
                0 | LAST => 0.0,
                _ => libm::fabs(entry.radius(grid.along(i))) as f32,
            })
            .collect()
    };
    grid.values = values;
    Some(grid)
}

impl Scene {
    pub fn compute(entries: [Option<&Entry>; ENTRIES], range: f64) -> Self {
        let grids = entries.map(|entry| evaluate(entry?, range));
        let any_surface = grids.iter().flatten().any(|g| g.kind == Kind::Surface);
        let upright = grids.iter().flatten().all(|g| g.kind == Kind::SolidY);
        let mut scene = Scene {
            grids,
            ring: core::array::from_fn(|j| sin_cos(TAU * j as f32 / (N - 1) as f32)),
            center: [0.0; 3],
            scale: [1.0; 3],
            half: [0.0; 3],
            min_z: 0.0,
            max_z: 0.0,
            any_surface,
            upright,
        };

        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut sum, mut sum2, mut n) = (0.0, 0.0, 0);
        for p in 0..ENTRIES * POINTS {
            let v = scene.raw(p);
            if v.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let surface = scene.kind(p) == Some(Kind::Surface);
            for k in 0..if surface { 2 } else { 3 } {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
            if surface {
                low = low.min(v[2]);
                high = high.max(v[2]);
                sum += v[2];
                sum2 += v[2] * v[2];
                n += 1;
            }
        }
        if lo[0] > hi[0] {
            (lo, hi) = ([-1.0; 3], [1.0; 3]);
        }
        if n > 0 {
            let mean = sum / f64::from(n);
            let sd = libm::sqrt((sum2 / f64::from(n) - mean * mean).max(0.0));
            // Cuts off the poles of surfaces, but not the solids.
            lo[2] = lo[2].min(low.max(mean - 3.0 * sd));
            hi[2] = hi[2].max(high.min(mean + 3.0 * sd));
        }
        for k in 0..3 {
            if hi[k] - lo[k] < 1e-9 {
                lo[k] -= 1.0;
                hi[k] += 1.0;
            }
        }

        let size: [f64; 3] = core::array::from_fn(|k| hi[k] - lo[k]);
        let largest = size[0].max(size[1]).max(size[2]);
        for k in 0..3 {
            scene.scale[k] = match (any_surface, k) {
                (true, 2) => 1.6 / size[2],
                (true, _) => 2.0 / size[k],
                _ => 2.0 / largest,
            };
            scene.center[k] = (lo[k] + hi[k]) / 2.0;
            scene.half[k] = (size[k] / 2.0 * scene.scale[k]) as f32;
        }
        (scene.min_z, scene.max_z) = (lo[2], hi[2]);
        scene
    }

    pub fn kind(&self, p: usize) -> Option<Kind> {
        self.grids[p / POINTS].as_ref().map(|grid| grid.kind)
    }

    pub fn outward(&self, p: usize) -> f32 {
        match self.kind(p) {
            Some(Kind::SolidY) if !self.upright => 1.0,
            Some(Kind::SolidX | Kind::SolidY) => -1.0,
            _ => 0.0,
        }
    }

    pub fn kinds(&self) -> impl Iterator<Item = Kind> {
        self.grids.iter().flatten().map(|grid| grid.kind)
    }

    fn raw(&self, p: usize) -> [f64; 3] {
        let Some(grid) = &self.grids[p / POINTS] else {
            return [f64::NAN; 3];
        };
        let p = p % POINTS;
        let (i, j) = (p % N, p / N);
        let s = grid.along(i);
        if grid.kind == Kind::Surface {
            return [s, grid.along(j), grid.values[p].into()];
        }
        let r = f64::from(grid.values[i]);
        let (sin, cos) = self.ring[j];
        let (across, up) = (r * f64::from(cos), r * f64::from(sin));
        match grid.kind {
            Kind::SolidX => [s, across, up],
            _ if self.upright => [across, up, s],
            _ => [across, s, up],
        }
    }

    #[inline(never)]
    pub fn point(&self, p: usize) -> Option<[f32; 3]> {
        let raw = self.raw(p);
        let mut point = [0.0; 3];
        for k in 0..3 {
            point[k] = ((raw[k] - self.center[k]) * self.scale[k]) as f32;
            if !point[k].is_finite() {
                return None;
            }
        }
        point[2] = point[2].clamp(-self.half[2], self.half[2]);
        Some(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Entry {
        classify(text, Angle::Rad).ok().unwrap()
    }

    fn volume(text: &str) -> String {
        entry(text).volume_text(Angle::Rad).unwrap()
    }

    fn scene(texts: [&str; 2]) -> Scene {
        let [a, b] = texts.map(entry);
        Scene::compute([Some(&a), Some(&b), None], 3.0)
    }

    fn extent(scene: &Scene, index: usize, axis: usize) -> (f64, f64) {
        (index * POINTS..(index + 1) * POINTS)
            .map(|p| scene.raw(p)[axis])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    }

    #[test]
    fn volumes() {
        assert_eq!(volume("rev(x,x,0,2)"), "V ≈ 8.37758");
        assert_eq!(volume("rev(x,x,2,0)"), "V ≈ 8.37758");
        assert_eq!(volume("rev(floor(x),x,0,3.1)"), "V ≈ 18.5354");
        assert_eq!(volume("rev(1/(x-0.3331),x,0,1)"), "V = undef");
        assert_eq!(volume("rev(1/x,x,0,1)"), "V = undef");
    }

    #[test]
    fn solids_need_one_variable_and_four_arguments() {
        let problem = |text| classify(text, Angle::Rad).err().unwrap();
        assert!(matches!(problem("rev(x+y,x,0,1)"), Some(Problem::Unknown(name)) if name == "y"));
        assert!(matches!(problem("rev(x,y,0,1)"), Some(Problem::Unknown(name)) if name == "x"));
        for text in ["rev(", "rev(x,x,0)", "rev(x,x,0,1)+1", "rev(x,z,0,1)"] {
            assert!(matches!(problem(text), Some(Problem::Syntax)), "{text}");
        }
        assert!(problem("rev(,x,,)").is_none());
    }

    #[test]
    fn surfaces_do_not_cut_solids() {
        let scene = scene(["0", "rev(2,x,0,1)"]);
        assert!(scene.min_z < -1.9 && scene.max_z > 1.9);
    }

    #[test]
    fn poles_of_surfaces_are_cut() {
        let scene = scene(["1/(x^2+y^2+0.0001)", "0"]);
        assert!(scene.max_z < 5000.0);
    }

    #[test]
    fn solids_turn_about_their_own_axis() {
        let mixed = scene(["rev(1,x,0,3)", "rev(1,y,0,3)"]);
        assert!(!mixed.upright);
        assert_eq!(extent(&mixed, 0, 0), (0.0, 3.0));
        assert_eq!(extent(&mixed, 1, 1), (0.0, 3.0));
        let upright = scene(["rev(1,y,0,3)", "rev(2,y,0,1)"]);
        assert!(upright.upright);
        assert_eq!(extent(&upright, 0, 2), (0.0, 3.0));
    }
}
