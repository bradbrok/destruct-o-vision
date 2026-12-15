//! Two-ink prints for the unused part of an automatic faceplate.

use std::f32::consts::{PI, TAU};

use dov_core::{Category, ModuleDesc};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

pub fn draw(p: &Painter, area: Rect, desc: &ModuleDesc, ink: Color32, accent: Color32) {
    if area.height() < 14.0 || area.width() < 24.0 || !p.clip_rect().intersects(area) {
        return;
    }
    if desc.id == "dov.hill" {
        raster(p, area, ink, accent);
        return;
    }
    let print = Print {
        p,
        center: area.center(),
        half: area.shrink(3.0).size() * 0.5,
        ink,
        accent,
    };
    // An eye needs headroom. Thin strips can still carry a full waveform.
    let aspect = area.aspect_ratio();
    if aspect > 2.6 || area.height() < 38.0 {
        print.interference(desc.category == Category::Source);
    } else if aspect < 0.66 {
        print.stairs(desc.category == Category::Source);
    } else {
        match desc.id {
            "dov.colorize" | "dov.camera" => print.eye(),
            "dov.keyer" | "dov.displace" | "dov.blend" => print.vortex(),
            _ => match desc.category {
                Category::Color | Category::Control | Category::Space => print.orbit(),
                Category::Analog | Category::Process => print.interference(false),
                _ => print.vortex(),
            },
        }
    }
}

/// A mountain of sweeps for the deflection modules, in two inks.
pub fn raster(p: &Painter, area: Rect, ink: Color32, accent: Color32) {
    let print = Print {
        p,
        center: area.center(),
        half: area.shrink(2.0).size() * 0.5,
        ink,
        accent,
    };
    for i in 0..10 {
        let y = i as f32 / 9.0;
        let pen = Stroke::new(1.45, if i == 5 { ink } else { accent });
        print.curve(48, pen, |t| {
            let x = 2.0 * t - 1.0;
            let r = 1.0 - x * x;
            let peak = 0.68 + 0.32 * (x * 9.0 + y * 3.0).cos();
            let height = r * r * peak * (0.7 + 0.65 * (PI * y).sin());
            print.at(x, 1.28 * y - 0.34 - height)
        });
    }
}

struct Print<'a> {
    p: &'a Painter,
    center: Pos2,
    half: Vec2,
    ink: Color32,
    accent: Color32,
}

impl Print<'_> {
    // Use -1..1 for the design, keeping the line weight independent of size.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.center + self.half * vec2(x, y)
    }

    fn curve(&self, steps: usize, pen: Stroke, point: impl Fn(f32) -> Pos2) {
        let path = (0..=steps).map(|i| point(i as f32 / steps as f32)).collect();
        self.p.add(Shape::line(path, pen));
    }

    /// A solar eye rising above its rippled reflection.
    fn eye(&self) {
        for sign in [-1.0, 1.0] {
            self.curve(20, Stroke::new(3.4, self.ink), |t| {
                self.at(2.0 * t - 1.0, sign * 0.45 * (PI * t).sin())
            });
        }
        // Let the eyes watch the patch cable. Use scene coordinates so the
        // gaze still converges on the pointer when zoomed in or panned.
        let ctx = self.p.ctx();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let local = ctx
            .layer_transform_from_global(self.p.layer_id())
            .unwrap_or_default();
        let offset = pointer.map_or(Vec2::ZERO, |pos| {
            let delta = local * pos - self.center;
            delta / (delta.length() + 70.0)
        });
        let gaze = self.center + offset * self.half * vec2(0.35, 0.085);
        let iris = 0.35 * self.half.min_elem();
        self.p.circle(gaze, iris, self.accent, (2.1, self.ink));
        self.p.circle_filled(gaze, iris * 0.55, crate::theme::BG);
        self.p
            .circle_filled(gaze + vec2(0.22, -0.26) * iris, iris * 0.17, self.ink);
        for ray in -5..=5 {
            let x = ray as f32 / 5.0;
            let y = -0.56 + x * x * 0.37;
            let long = ray % 2 == 0;
            self.p.line_segment(
                [
                    self.at(x * 0.76, y),
                    self.at(x, y - if long { 0.42 } else { 0.25 }),
                ],
                if long { (3.4, self.accent) } else { (2.2, self.ink) },
            );
        }
        for band in 0..3 {
            let b = band as f32;
            self.curve(
                32,
                Stroke::new(2.3, if band == 1 { self.accent } else { self.ink }),
                |t| {
                    let x = 2.0 * t - 1.0;
                    self.at(
                        x * (0.89 - b * 0.18),
                        0.57 + b * 0.17 + (x * TAU * 1.5).cos() * 0.06,
                    )
                },
            );
        }
    }

    /// Alternating outlines of a twisting, off-centre aperture.
    fn vortex(&self) {
        for ring in 0..7 {
            let t = ring as f32 / 7.0;
            let points = (0..4)
                .map(|i| {
                    let (s, c) = (i as f32 * PI * 0.5 + t * 1.34).sin_cos();
                    self.at(c * (1.0 - t) + 0.24 * t, s * (1.0 - t))
                })
                .collect();
            let stroke = if ring % 3 == 0 {
                (2.8, self.accent)
            } else {
                (1.8, self.ink)
            };
            self.p.add(Shape::closed_line(points, stroke));
        }
    }

    /// A family of ellipses wound around a pair of suns.
    fn orbit(&self) {
        for ring in 0..7 {
            let t = ring as f32 / 6.0;
            let (s, c) = (PI * (t - 0.5) * 0.85).sin_cos();
            self.curve(32, Stroke::new(1.8, self.ink), |u| {
                let (y, x) = (u * TAU).sin_cos();
                self.at(x * c - y * s * 0.33, x * s + y * c * 0.33)
            });
        }
        let r = self.half.min_elem();
        self.p.circle_filled(self.center, r * 0.21, self.accent);
        self.p.circle_filled(self.at(0.83, -0.78), r * 0.12, self.accent);
    }

    /// Fold an ascending staircase back on itself in the tall, narrow panels.
    fn stairs(&self, ascending: bool) {
        let sign = if ascending { 1.0 } else { -1.0 };
        let count = (self.half.y / 5.0).clamp(4.0, 13.0) as usize;
        for i in 0..count {
            let y = sign * (1.52 * i as f32 / (count - 1) as f32 - 0.52);
            let points = vec![self.at(-1.0, y), self.at(0.0, y - sign * 0.38), self.at(1.0, y)];
            let stroke = if i % 4 == 0 {
                (3.8, self.accent)
            } else {
                (2.2, self.ink)
            };
            self.p.add(Shape::line(points, stroke));
        }
    }

    fn interference(&self, dense: bool) {
        let turns = if dense { 4.0 } else { 2.0 };
        let strands = (self.half.y / 3.0).clamp(2.0, 8.0) as usize;
        for i in 0..strands {
            let v = 2.0 * i as f32 / (strands - 1) as f32 - 1.0;
            let color = if v > 0.0 { self.accent } else { self.ink };
            self.curve(48, Stroke::new(1.9, color), |t| {
                let y = (turns * TAU * t + v * 0.95).sin() * 0.7 + v * 0.28;
                self.at(2.0 * t - 1.0, y)
            });
        }
    }
}
