// SPDX-License-Identifier: GPL-3.0-only

use crate::functions::Problem;
use crate::graph::{HEIGHT, WIDTH};
use crate::problem_text;
use crate::space::{ENTRIES, Entry, Kind, N, POINTS, Scene, classify, entry_color, sin_cos};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use graphite_plot::{Plot, Window};
use graphite_ui::{
    Align, Command, Font, Mesh, Shape, Toolbox, Ui, color::*, editor::Editor, text_size,
};
use librecalc_i18n::Lang;
use librecalc_numeric::{Angle, format as show};
use n0120_hardware::{
    Rect,
    keyboard::{InputMode, Key},
};

const HEIGHTS: [u16; 5] = [VIOLET_500, BLUE_500, SKY_400, EMERALD_400, AMBER_300];
const YAW_STEP: f32 = 0.2618;
const PITCH_STEP: f32 = 0.1745;
const RIGHT_ANGLE: f32 = 1.5708;
const SOLID: &str = "rev(,x,,)";
const STYLES: u8 = 3;

#[derive(Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub range: f32,
    pub zoom: f32,
    pub style: u8,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            yaw: 0.7,
            pitch: 0.5,
            range: 3.0,
            zoom: 1.0,
            style: 0,
        }
    }
}

impl Camera {
    pub fn is_valid(&self) -> bool {
        self.yaw.is_finite()
            && (-RIGHT_ANGLE..=RIGHT_ANGLE).contains(&self.pitch)
            && (0.01..=1000.0).contains(&self.range)
            && (0.25..=4.0).contains(&self.zoom)
            && self.style < STYLES
    }
}

struct Row {
    editor: Editor,
    entry: Option<Entry>,
    problem: Option<Problem>,
    volume: Option<String>,
}

impl Row {
    fn new(text: &str, angle: Angle) -> Self {
        let mut row = Row {
            editor: Editor::from(text),
            entry: None,
            problem: None,
            volume: None,
        };
        row.compile(angle);
        row
    }

    fn compile(&mut self, angle: Angle) {
        self.volume = None;
        (self.entry, self.problem) = match classify(&self.editor.text(), angle) {
            Ok(entry) => (Some(entry), None),
            Err(problem) => (None, problem),
        };
    }
}

struct Picture {
    solid: Rc<Mesh>,
    frame: Rc<Mesh>,
    corners: [(i16, i16); 8],
}

pub struct View {
    pub camera: Camera,
    rows: [Row; ENTRIES],
    row: usize,
    graph: bool,
    scene: Option<Scene>,
    picture: Option<Picture>,
    angle: Angle,
    toolbox: Toolbox,
}

fn blend(from: u16, to: u16, t: f32) -> u16 {
    let channel = |shift: u16, mask: u16| {
        let [a, b] = [from, to].map(|color| f32::from(color >> shift & mask));
        ((a + (b - a) * t) as u16) << shift
    };
    channel(11, 31) | channel(5, 63) | channel(0, 31)
}

fn height_color(t: f32) -> u16 {
    let t = t.clamp(0.0, 1.0) * 4.0;
    let i = (t as usize).min(3);
    blend(HEIGHTS[i], HEIGHTS[i + 1], t - i as f32)
}

fn shell_sort(a: &mut [(u16, u16)]) {
    let mut gap = a.len() / 2;
    while gap > 0 {
        for i in gap..a.len() {
            let v = a[i];
            let mut j = i;
            while j >= gap && a[j - gap] > v {
                a[j] = a[j - gap];
                j -= gap;
            }
            a[j] = v;
        }
        gap /= 2;
    }
}

struct Projection {
    yaw: (f32, f32),
    pitch: (f32, f32),
    size: f32,
}

impl Projection {
    #[inline(never)]
    fn view(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw, self.pitch);
        let (x1, y1) = (x * cy - y * sy, x * sy + y * cy);
        [x1, y1 * sp + z * cp, -y1 * cp + z * sp]
    }

    fn normal(&self, [a, b, c, d]: [[f32; 3]; 4]) -> [f32; 3] {
        let [ax, ay, az] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let [bx, by, bz] = [d[0] - b[0], d[1] - b[1], d[2] - b[2]];
        self.view([ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx])
    }

    fn screen(&self, point: [f32; 3]) -> (i16, i16) {
        let [u, v, _] = self.view(point);
        let clamp = |v: f32| v.clamp(-8000.0, 8000.0) as i16;
        (
            clamp(f32::from(WIDTH) / 2.0 + self.size * u),
            clamp(f32::from(HEIGHT) / 2.0 - self.size * v),
        )
    }
}

fn face(scene: &Scene, p: usize) -> Option<[[f32; 3]; 4]> {
    let mut corners = [[0.0; 3]; 4];
    for (corner, p) in corners.iter_mut().zip([p, p + 1, p + N + 1, p + N]) {
        *corner = scene.point(p)?;
    }
    Some(corners)
}

fn project(scene: &Scene, camera: &Camera, frame_color: u16) -> Picture {
    let [bx, by, bz] = scene.half;
    let radius = libm::sqrtf(bx * bx + by * by + bz * bz);
    let room = (f32::from(WIDTH) / 2.0 - 6.0).min(f32::from(HEIGHT) / 2.0 - 16.0);
    let projection = Projection {
        yaw: sin_cos(camera.yaw),
        pitch: sin_cos(camera.pitch),
        size: room / radius * camera.zoom,
    };
    let corners = core::array::from_fn(|c| {
        let side = |k: usize, half: f32| if c >> k & 1 == 1 { half } else { -half };
        projection.screen([side(0, bx), side(1, by), side(2, bz)])
    });
    let frame = Mesh {
        points: [0, 1, 3, 2, 0, 4, 5, 7, 6, 4]
            .map(|c: usize| corners[c])
            .into(),
        faces: [0, 1, 2, 3].map(|p| (frame_color, p)).into(),
        stride: 5,
        fill: false,
        edges: true,
    };

    let points = (0..ENTRIES * POINTS)
        .map(|p| {
            scene
                .point(p)
                .map_or((0, 0), |point| projection.screen(point))
        })
        .collect();
    let used = scene.kinds().count();
    let mut faces = Vec::with_capacity(used * (N - 1) * (N - 1));
    for p in 0..ENTRIES * POINTS {
        if p % N == N - 1 || p % POINTS / N == N - 1 {
            continue;
        }
        let Some(corners) = face(scene, p) else {
            continue;
        };
        if camera.style != 2 && projection.normal(corners)[2] * scene.outward(p) < 0.0 {
            continue;
        }
        let mut depth = 0.0;
        for corner in corners {
            depth += projection.view(corner)[2] / 4.0;
        }
        let t = (depth / (2.0 * radius) + 0.5).clamp(0.0, 1.0);
        faces.push(((t * 65535.0) as u16, p as u16));
    }
    shell_sort(&mut faces);
    for (color, p) in &mut faces {
        let p = usize::from(*p);
        *color = entry_color(p / POINTS);
        if camera.style == 2 {
            continue;
        }
        let Some([a, b, c, d]) = face(scene, p) else {
            continue;
        };
        if scene.kind(p) == Some(Kind::Surface) && p < POINTS {
            let z = (a[2] + b[2] + c[2] + d[2]) / 4.0;
            *color = height_color((z / bz + 1.0) / 2.0);
        }
        let [u, v, w] = projection.normal([a, b, c, d]);
        let length = libm::sqrtf(u * u + v * v + w * w);
        if length > 0.0 {
            let lit = libm::fabsf(-0.35 * u + 0.55 * v + 0.76 * w) / length;
            *color = blend(0, *color, (0.35 + 0.65 * lit).min(1.0));
        }
    }
    Picture {
        solid: Rc::new(Mesh {
            points,
            faces,
            stride: N,
            fill: camera.style != 2,
            edges: camera.style != 1,
        }),
        frame: Rc::new(frame),
        corners,
    }
}

fn label(plot: &mut Plot, text: &str, y: i16, color: u16) -> i16 {
    let size = text_size(text, Font::Small);
    plot.rect(Rect { x: 6, y, ..size }, plot.colors.background, 255);
    plot.text_at(text, 6, y, Font::Small, color);
    size.height
}

impl View {
    pub fn new(texts: Vec<String>, camera: Camera, angle: Angle) -> Self {
        let mut texts = texts.into_iter();
        View {
            camera,
            rows: [(); ENTRIES].map(|_| Row::new(&texts.next().unwrap_or_default(), angle)),
            row: 0,
            graph: false,
            scene: None,
            picture: None,
            angle,
            toolbox: Toolbox::default(),
        }
    }

    pub fn texts(&self) -> [String; ENTRIES] {
        self.rows.each_ref().map(|row| row.editor.text())
    }

    pub fn enter(&mut self, ui: &mut Ui) {
        self.graph = false;
        ui.set_focus(self.row);
    }

    fn recompute(&mut self) {
        let entries = self.rows.each_ref().map(|row| row.entry.as_ref());
        self.scene = Some(Scene::compute(entries, self.camera.range.into()));
        self.picture = None;
    }

    fn open_graph(&mut self, ui: &mut Ui) {
        for row in &mut self.rows {
            if let (Some(entry), None) = (&row.entry, &row.volume) {
                row.volume = entry.volume_text(self.angle);
            }
        }
        self.graph = true;
        ui.set_focus(0);
        self.recompute();
    }

    pub fn menus(&mut self, ui: &mut Ui, changed: &mut bool) {
        let solid = Lang::current().t("grapher.revolution");
        if let Some(snippet) = self.toolbox.show(ui, false, &[(solid, SOLID)]) {
            let row = &mut self.rows[self.row];
            row.editor.insert(&snippet);
            row.compile(self.angle);
            *changed = true;
        }
    }

    pub fn keys(&mut self, ui: &mut Ui, changed: &mut bool) -> bool {
        if self.toolbox.is_open() {
            return false;
        }
        if self.graph {
            self.graph_keys(ui, changed);
            return false;
        }
        self.row = ui.focus.min(ENTRIES - 1);
        let row = &mut self.rows[self.row];
        let before = row.editor.text();
        row.editor.keys(ui);
        self.toolbox.keys(ui);
        while let Some(text) = ui.typed(InputMode::Math) {
            row.editor.type_str(text);
        }
        if row.editor.text() != before {
            row.compile(self.angle);
            *changed = true;
        }
        if ui.take(Key::Back) || (self.row == 0 && ui.take(Key::Up)) {
            return true;
        }
        if (ui.take(Key::OK) || ui.take(Key::EXE))
            && self.rows[self.row].problem.is_none()
            && self.rows.iter().any(|row| row.entry.is_some())
        {
            self.open_graph(ui);
        }
        false
    }

    fn graph_keys(&mut self, ui: &mut Ui, changed: &mut bool) {
        if ui.take(Key::Back) {
            (self.scene, self.picture) = (None, None);
            self.enter(ui);
            return;
        }
        let before = self.camera;
        let camera = &mut self.camera;
        if ui.take(Key::Left) {
            camera.yaw -= YAW_STEP;
        }
        if ui.take(Key::Right) {
            camera.yaw += YAW_STEP;
        }
        if ui.take(Key::Up) {
            camera.pitch = (camera.pitch + PITCH_STEP).min(RIGHT_ANGLE);
        }
        if ui.take(Key::Down) {
            camera.pitch = (camera.pitch - PITCH_STEP).max(-RIGHT_ANGLE);
        }
        if ui.take(Key::Plus) {
            camera.zoom = (camera.zoom * 1.25).min(4.0);
        }
        if ui.take(Key::Minus) {
            camera.zoom = (camera.zoom / 1.25).max(0.25);
        }
        if ui.take(Key::Multiplication) {
            camera.range = (camera.range * 1.5).min(1000.0);
        }
        if ui.take(Key::Division) {
            camera.range = (camera.range / 1.5).max(0.01);
        }
        if ui.take(Key::OK) || ui.take(Key::EXE) {
            camera.style = (camera.style + 1) % STYLES;
        }
        if ui.take(Key::Zero) {
            *camera = Camera {
                style: camera.style,
                ..Camera::default()
            };
        }
        if *camera != before {
            *changed = true;
            self.picture = None;
            if self.camera.range != before.range {
                self.recompute();
            }
        }
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if !self.graph {
            return [
                ("Toolbox", "calculation.toolbox"),
                ("EXE", "grapher.open"),
                ("Back", "grapher.back_tabs"),
            ]
            .into();
        }
        let mut hints = alloc::vec![("OK", "grapher.style"), ("+-", "grapher.zoom")];
        if self.scene.as_ref().is_some_and(|scene| scene.any_surface) {
            hints.push(("×÷", "grapher.range"));
        } else {
            hints.push(("Back", "grapher.back_list"));
        }
        hints
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.graph {
            self.show_graph(ui);
        } else {
            self.show_list(ui);
        }
    }

    fn show_list(&self, ui: &mut Ui) {
        let s = Lang::current();
        let theme = ui.theme;
        ui.column()
            .scroll()
            .grow(1)
            .padding(10, 4)
            .gap(4)
            .show(|ui| {
                for (index, row) in self.rows.iter().enumerate() {
                    let swatch = if row.entry.is_some() {
                        entry_color(index)
                    } else {
                        theme.track
                    };
                    ui.row().gap(8).align(Align::Center).show(|ui| {
                        ui.column().width(4).height(24).radius(2).background(swatch);
                        ui.column().grow(1).gap(2).show(|ui| {
                            ui.math_editor("", "z = f(x,y)", &row.editor);
                            if let Some(problem) = &row.problem {
                                ui.text(&problem_text(problem))
                                    .font(Font::Small)
                                    .color(RED_500);
                            } else if let Some(entry) = &row.entry {
                                let name = s.t(match entry.kind {
                                    Kind::Surface => "grapher.surface",
                                    _ => "grapher.solid",
                                });
                                let text = match &row.volume {
                                    Some(volume) => format!("{name}: {volume}"),
                                    None => name.into(),
                                };
                                ui.text(&text).font(Font::Small).color(theme.secondary);
                            }
                        });
                    });
                }
                if self.rows.iter().all(|row| row.editor.root.is_empty()) {
                    for line in s.list("grapher.space_help") {
                        ui.text(line).font(Font::Small).color(theme.secondary);
                    }
                }
            });
    }

    fn show_graph(&mut self, ui: &mut Ui) {
        let Some(scene) = &self.scene else { return };
        let camera = self.camera;
        let theme = ui.theme;
        let picture = self
            .picture
            .get_or_insert_with(|| project(scene, &camera, theme.track));
        let mut plot = Plot::blank(WIDTH, HEIGHT, Window::default(), &theme);
        let rect = Rect {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        };
        for mesh in [&picture.frame, &picture.solid] {
            plot.push(Command {
                rect,
                clip: rect,
                color: 0,
                shape: Shape::Mesh(mesh.clone()),
            });
        }

        let names = if scene.upright {
            ["x", "z", "y"]
        } else {
            ["x", "y", "z"]
        };
        for (k, name) in names.into_iter().enumerate() {
            let bit = 1 << k;
            let middle = (0..8usize)
                .filter(|c| c & bit == 0)
                .map(|c| {
                    let (a, b) = (picture.corners[c], picture.corners[c | bit]);
                    ((a.0 + b.0) / 2, (a.1 + b.1) / 2)
                })
                .max_by_key(|&(x, y)| if k == 2 { -x } else { y });
            let Some((x, y)) = middle else { continue };
            let size = text_size(name, Font::Small);
            let (x, y) = if k == 2 {
                (x - 2 * size.width, y - 12)
            } else {
                (x - size.width / 2, y + 2)
            };
            plot.text_at(name, x, y, Font::Small, theme.secondary);
        }

        let mut y = 2;
        for (index, row) in self.rows.iter().enumerate() {
            if let Some(volume) = &row.volume {
                y += label(&mut plot, volume, y, entry_color(index));
            }
        }
        if scene.any_surface {
            let range = f64::from(camera.range);
            let text = format!(
                "x,y: {}..{}  z: {}..{}",
                show(-range, 3),
                show(range, 3),
                show(scene.min_z, 3),
                show(scene.max_z, 3)
            );
            let y = HEIGHT - text_size(&text, Font::Small).height;
            label(&mut plot, &text, y, theme.secondary);
        }
        ui.shapes(WIDTH, HEIGHT, plot.finish());
    }
}
