//! A small painter for the tests: it draws a mesh the way egui does (triangles in order, colours
//! interpolated, premultiplied alpha), so a test can look at pixels and a person can look at a picture.
//!
//! `SOOS_SCENE_SHOTS=<directory>` makes [`Canvas::save`] write a PPM picture; without it nothing is written.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "test support works on small, checked sizes"
)]

use soos_scene::Mesh;

pub struct Texture<'a> {
    pub size: [usize; 2],
    pub pixels: &'a [[u8; 4]],
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Premultiplied, `0.0..=1.0`.
    pub pixels: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(width: usize, height: usize, back: [f32; 3]) -> Self {
        Self {
            width,
            height,
            pixels: vec![[back[0], back[1], back[2], 1.0]; width * height],
        }
    }

    /// Paints a mesh given in points, `scale` pixels to a point.
    pub fn paint(&mut self, mesh: &Mesh, scale: f32, texture: Option<&Texture<'_>>) {
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[t[k] as usize]);
            let p = [a, b, c].map(|v| [f64::from(v.x * scale), f64::from(v.y * scale)]);
            let area = edge(p[0], p[1], p[2]);
            if area == 0.0 {
                continue;
            }
            let span = |k: usize, max: usize| {
                let lo = p.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min);
                let hi = p.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max);
                let lo = lo.floor().clamp(0.0, max as f64) as usize;
                let hi = hi.ceil().clamp(0.0, max as f64) as usize;
                lo..hi
            };
            for y in span(1, self.height) {
                for x in span(0, self.width) {
                    let q = [x as f64 + 0.5, y as f64 + 0.5];
                    let w = [
                        edge(p[1], p[2], q) / area,
                        edge(p[2], p[0], q) / area,
                        edge(p[0], p[1], q) / area,
                    ];
                    // Shared edges belong to one side only, like a graphics card does.
                    if w.iter().any(|&k| k < 0.0) || on_far_edge(&p, area, &w) {
                        continue;
                    }
                    let w = w.map(|k| k as f32);
                    let mut color = [0.0_f32; 4];
                    for (k, v) in [a, b, c].iter().enumerate() {
                        for (out, byte) in color.iter_mut().zip(v.color) {
                            *out += w[k] * f32::from(byte) / 255.0;
                        }
                    }
                    if let Some(t) = texture {
                        let u = w[0] * a.u + w[1] * b.u + w[2] * c.u;
                        let v = w[0] * a.v + w[1] * b.v + w[2] * c.v;
                        let s = sample(t, u, v);
                        for (out, k) in color.iter_mut().zip(s) {
                            *out *= k;
                        }
                    }
                    let under = &mut self.pixels[y * self.width + x];
                    for (k, out) in under.iter_mut().enumerate() {
                        *out = (color[k] + *out * (1.0 - color[3])).min(1.0);
                    }
                }
            }
        }
    }

    pub fn at(&self, x: usize, y: usize) -> [f32; 4] {
        self.pixels[y * self.width + x]
    }

    /// Writes `<name>.ppm` in the directory of `SOOS_SCENE_SHOTS`, when it is set.
    pub fn save(&self, name: &str) {
        let Some(dir) = std::env::var_os("SOOS_SCENE_SHOTS") else {
            return;
        };
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        for p in &self.pixels {
            out.extend(
                p[..3]
                    .iter()
                    .map(|k| (k.clamp(0.0, 1.0) * 255.0).round() as u8),
            );
        }
        let path = std::path::Path::new(&dir).join(format!("{name}.ppm"));
        std::fs::write(path, out).expect("write the picture");
    }
}

fn edge(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn on_far_edge(p: &[[f64; 2]; 3], area: f64, w: &[f64; 3]) -> bool {
    (0..3).any(|k| {
        if w[k] != 0.0 {
            return false;
        }
        let (a, b) = (p[(k + 1) % 3], p[(k + 2) % 3]);
        let (dx, dy) = ((b[0] - a[0]) * area.signum(), (b[1] - a[1]) * area.signum());
        !(dy < 0.0 || (dy == 0.0 && dx > 0.0))
    })
}

fn sample(t: &Texture<'_>, u: f32, v: f32) -> [f32; 4] {
    let [w, h] = t.size;
    let x = (u * w as f32 - 0.5).clamp(0.0, w as f32 - 1.0);
    let y = (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |x: usize, y: usize| t.pixels[y * w + x].map(|b| f32::from(b) / 255.0);
    let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
    [0, 1, 2, 3].map(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let low = c[k] + (d[k] - c[k]) * fx;
        top + (low - top) * fy
    })
}
