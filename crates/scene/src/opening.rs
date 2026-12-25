//! The opening: night falls on the cascade, its bands light up one by one like the pipes of an organ, then
//! the whole sky takes the note and settles into the cascade at rest.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "only floating-point numbers are cast: they saturate, and NaN becomes 0"
)]

use std::f64::consts::TAU;

use crate::bands::{dusk, opaque, scene, tide, Fit, Spot, Tone, FRAME, MIDDLE};
use crate::glass::GLASS_PALE;
use crate::paint::{clamp01, heavy, mix, mix3, rgba, seg, sm, smooth, Mesh, Rgb, BLUE, PALE};

/// Clock of the start-up when the cascade begins to come down, and when it is at rest. The logo plays
/// before and over the beginning.
pub const OPENING_START_S: f32 = 6.5;
pub const OPENING_END_S: f32 = 10.0;
/// When the bar comes down and when the status line starts to be drawn.
pub const BAR_AT_S: f32 = 8.6;
pub const STATUS_AT_S: f32 = 9.4;

/// How far an element of the interface has come to its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    /// Opacity of the glass.
    pub glass: f32,
    /// Opacity of what the glass carries, never above the one of the glass.
    pub text: f32,
    /// Way left to go, in frame pixels: from below when positive, from above when negative.
    pub rise: f32,
    /// Size around the centre of the frame, 1 in the end. It comes before `rise`.
    pub scale: f32,
}

impl Arrival {
    /// The fill of a tile in two layers: opacity of the picture of [`crate::Glass::follow`], then the
    /// premultiplied colour laid over it. The glass is clear and pink before it carries anything.
    pub fn layers(self) -> (f32, [u8; 4]) {
        let glass = clamp01(self.glass);
        let come = clamp01(self.text / glass.max(f32::MIN_POSITIVE));
        let over = glass * mix(0.13, GLASS_PALE, come);
        let tint = mix3([0.95, 0.74, 0.90], PALE, come);
        ((glass - over) / (1.0 - over), rgba(tint, over))
    }

    /// The light of the opening on a tile: the premultiplied colour laid over the fill and the rim, along
    /// the edges that face it. `light` comes from [`tile_light`]; `p` is a place of the tile in frame
    /// pixels, `deep` pixels inside an edge that looks towards `out`. Rows of corners 0, 1, 3, 5, 7, 23
    /// and 46 pixels inside, with a corner every 32 pixels along the edge, are enough to draw it.
    pub fn edge_light(self, light: f32, p: [f32; 2], out: [f32; 2], deep: f32) -> [u8; 4] {
        let [x, y] = [1280.0 - p[0], FRAME[1] - p[1]];
        let far = x.hypot(y);
        let faces = clamp01((x * out[0] + y * out[1]) / (far + 1.0));
        let edge = 0.55 * sm(46.0, 0.0, deep) + sm(7.0, 1.0, deep);
        let light = 0.62 * light * edge * faces * (-1.5 * far / FRAME[1]).exp();
        rgba([1.0, 0.93, 0.97], self.glass * light)
    }
}

/// Strength, `0.0..=0.5`, of the light that the opening throws on the tiles from the middle of the lower
/// border of the frame.
pub fn tile_light(at: f32) -> f32 {
    0.5 * sm(8.3, 8.8, at) * (1.0 - sm(9.0, 9.8, at))
}

/// A slab of glass that starts `rise` pixels away at `from` and takes `lasts` seconds to settle.
fn slab(at: f32, from: f32, lasts: f32, rise: f32) -> Arrival {
    let left = 1.0 - heavy(seg(at, from, from + lasts));
    let glass = sm(from, from + 0.45 * lasts, at);
    Arrival {
        glass,
        text: glass * sm(from + 0.38 * lasts, from + 0.95 * lasts, at),
        rise: rise * left,
        scale: 1500.0 / (1500.0 + 170.0 * left),
    }
}

/// A tile whose centre is at `centre_x`, in frame pixels: the nearer to the middle, the earlier.
pub fn tile(at: f32, centre_x: f32) -> Arrival {
    let away = (clamp01(centre_x / FRAME[0]) * FRAME[0] - 1280.0).abs() / 1280.0;
    slab(at, 8.48 + 0.24 * away, 1.25, 50.0)
}

/// The bar with its tabs and the logo: it comes from above and keeps its size.
pub fn bar(at: f32) -> Arrival {
    let slab = slab(at, BAR_AT_S, 1.1, -120.0);
    Arrival {
        text: slab.glass,
        scale: 1.0,
        ..slab
    }
}

/// Part of its length that the status line has, `0.0..=1.0`.
pub fn status_line(at: f32) -> f32 {
    let x = seg(at, STATUS_AT_S, STATUS_AT_S + 0.5);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        let left = 2.0 - 2.0 * x;
        1.0 - left * left * left / 2.0
    }
}

/// Slow mass of light: soft start, steady travel, soft stop.
fn glide(x: f32) -> f32 {
    0.22 * x + 0.78 * smooth(x)
}

/// A held note, `t` seconds after it starts: a sharp press, then the swell.
fn note(t: f32, attack: f32, swell: f32, press: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    press * (1.0 - (-t / attack).exp()) + (1.0 - press) * sm(0.04, swell, t)
}

/// Slow irregular breath of a flame, below 5 Hz.
fn flick(t: f32) -> f32 {
    0.5 * (11.3 * t).sin() + 0.3 * (17.9 * t + 1.0).sin() + 0.2 * (26.0 * t + 2.0).sin()
}

/// What one band does at one moment.
#[derive(Clone, Copy, Debug)]
struct Pipe {
    /// How far down the glass has come, at the outer edge and at the fold, in heights of the frame.
    front: [f32; 2],
    /// Part of its fall it has done.
    fallen: f32,
    /// How far below itself it takes its light, in frame pixels.
    lift: f32,
}

impl Pipe {
    /// `after` and `high`: when the pipe speaks in the chord, and how high its light climbs.
    fn new(at: f32, band: f32, after: f32, high: f32) -> Self {
        let fall = |band: f32| {
            let late = 0.03 * (MIDDLE - band);
            seg(at, OPENING_START_S + late, OPENING_START_S + late + 1.0)
        };
        let front = |band: f32| -0.14 + 1.9 * smooth(fall(band));
        let hold = 1.0 - sm(8.35, 9.15, at);
        let breath = 1.0 + 0.045 * flick(1.1 * at + 2.3 * band);
        Self {
            front: [front(band), front((band + 1.0).min(MIDDLE))],
            fallen: fall(band),
            lift: 1180.0 * high * note(at - 7.6 - after, 0.085, 0.75, 0.62) * hold * breath,
        }
    }
}

/// What changes from one frame of the opening to the next.
#[derive(Clone, Copy, Debug)]
struct Moment {
    pipes: [Pipe; 7],
    /// The night turning blue, the sky settling on its last gradient, the glass on its last colours.
    dawn: f32,
    calm: f32,
    settled: f32,
    /// Size of the cascade and of the sky: a short move of the camera, longer for the glass.
    zoom: f32,
    far_zoom: f32,
    /// The flames: height of their edge, strength and heat.
    edge: f32,
    lit: f32,
    heat: f32,
    /// Seconds, for what moves in the flames.
    t: f64,
}

impl Moment {
    fn new(at: f32, t: f64) -> Self {
        let pipe = |band, after, high| Pipe::new(at, band, after, high);
        let come = heavy(seg(at, 6.6, OPENING_END_S));
        let breath = flick(at);
        Self {
            pipes: [
                pipe(0.0, 0.30, 0.42),
                pipe(1.0, 0.12, 0.80),
                pipe(2.0, 0.24, 0.55),
                pipe(3.0, 0.05, 0.98),
                pipe(4.0, 0.18, 0.66),
                pipe(5.0, 0.08, 0.88),
                pipe(6.0, 0.0, 1.12),
            ],
            dawn: sm(7.2, 9.5, at),
            calm: sm(8.65, 9.95, at),
            settled: sm(8.5, OPENING_END_S, at),
            zoom: mix(1.09, 1.0, come),
            far_zoom: mix(1.02, 1.0, come),
            edge: mix(1.10, 0.78, note(at - 7.55, 0.06, 0.4, 0.7))
                - 1.42 * glide(seg(at, 7.95, 9.35))
                + 0.008 * breath,
            lit: sm(7.55, 7.7, at),
            heat: (0.70 + 0.26 * sm(7.7, 8.5, at))
                * (1.0 + 0.06 * breath)
                * (1.0 - sm(8.75, 9.85, at)),
            t: if t.is_finite() { t } else { 0.0 },
        }
    }

    /// Colour of the sky at a place of the frame and, last, the light it sends into the glass.
    fn sky(&self, [x, y]: [f32; 2]) -> [f32; 4] {
        let down = y / FRAME[1];
        let last = dusk(down);
        let x = (x - 1280.0) / FRAME[1] / self.far_zoom;
        let y = (down - 0.62) / self.far_zoom + 0.62;
        let night = mix3([0.004, 0.080, 0.285], [0.0, 0.190, 0.56], y * y);
        let mut c = mix3(night, BLUE, self.dawn);
        let mut light = 0.0;
        if self.lit > 0.0 && self.calm < 1.0 {
            // Noise that climbs with the light, wide at the base and in tongues at the top.
            let row = |rows: f32, speed: f64| f64::from(y * rows) + self.t * speed;
            let wide = noise(x * 1.9 + 3.0, row(0.9, 0.95));
            let tall = noise(x * 4.6 + wide * 1.5, row(1.2, 1.9));
            let thin = noise(x * 9.5 + tall * 1.3, row(2.0, 2.9));
            let [d1, d2, d3] = [
                (wide - 0.5) * 0.165,
                (tall - 0.5) * 0.132,
                (thin - 0.5) * 0.066,
            ];
            let (lit, heat) = (self.lit, self.heat);
            let e = y - self.edge - 0.10 * x * x;
            let halo = sm(-0.20, 0.12, e + d1);
            let body = sm(-0.07, 0.20, e - 0.05 + d1 * 0.6 + d2);
            let heart = sm(0.0, 0.30, e - 0.12 + d1 * 0.3 + d2 * 1.2 + d3);
            let tip = (e - 0.20 + d2 * 1.5 + d3 * 1.3) / 0.12;
            let core = heart * (-(e - 0.18).max(0.0) / 0.36).exp() * heat * (0.70 + 0.55 * tall);
            let core = clamp01(core);
            let fire = clamp01((-tip * tip).exp() * heat * (0.25 + 0.95 * thin) * 0.85 * body);
            c = mix3(c, [0.17, 0.11, 0.60], lit * heat * 0.46);
            c = mix3(c, [0.50, 0.14, 0.65], lit * 0.90 * halo);
            let rose = mix3(last, [0.93, 0.37, 0.72], sm(0.0, 0.62, heat));
            c = mix3(c, rose, lit * body);
            c = mix3(c, [1.0, 0.55, 0.64], lit * core * 0.92);
            c = mix3(c, [1.0, 0.86, 0.83], lit * fire);
            light = lit * clamp01(heat * (body * 0.30 + core * 0.45 + fire * 0.6));
        }
        let [r, g, b] = mix3(c, last, self.calm);
        [r, g, b, light * (1.0 - self.calm)]
    }
}

/// Random number of a cell of the noise. This is the hash of the prototype, with the roundings of the
/// graphics card it was approved on, so that the flames stand at the same places. Every step is exact or
/// correctly rounded, and the last bits of the sine are dropped: all machines draw the same flames.
fn grain(column: f32, row: f32) -> f32 {
    let dot = f64::from(column) * f64::from(41.3_f32) + f64::from(row * 289.1);
    let turns = f64::from(dot as f32 * 0.159_154_94);
    let wave = (turns.fract() * TAU).sin() as f32 * 43_758.547;
    wave - wave.floor()
}

/// Smooth noise between 0 and 1.
fn noise(x: f32, y: f64) -> f32 {
    let (column, row) = (x.floor(), y.floor());
    let ease = |k: f32| k * k * k * (k * (k * 6.0 - 15.0) + 10.0);
    let across = ease(x - column);
    let line = |row: f64| {
        // It repeats after 1024 rows, so that no row is too large for f32 however long the light has run.
        let row = row.rem_euclid(1024.0) as f32;
        mix(grain(column, row), grain(column + 1.0, row), across)
    };
    mix(line(row), line(row + 1.0), ease((y - row) as f32))
}

/// How the glass bends and dyes the light at one corner.
#[derive(Clone, Copy, Debug)]
struct Lens {
    /// From the corner to the place it shows, in frame pixels.
    bend: [f32; 2],
    /// Shade of the fold, light of the edge and glow beside it.
    fold: f32,
    edge: f32,
    glow: f32,
}

impl Lens {
    fn new(spot: &Spot) -> Self {
        let &Spot { band, u, out, .. } = spot;
        // The middle band is one pane; the others show their outer half, and the inner one is flat.
        let side = band < MIDDLE;
        let w = if side { clamp01(2.0 * u) } else { u };
        let a = 2.0 * w - 1.0;
        let (far, down, fold, near) = if side {
            let far = -a * (34.0 + 62.0 * a * a);
            let down = 34.0 * a * a - 30.0 * (MIDDLE - band);
            (far, down, sm(0.30, 1.0, w), 24.9 * w)
        } else {
            (a * (4.0 + 14.0 * a * a), 0.0, 0.0, 34.0 * w.min(1.0 - w))
        };
        Self {
            bend: [out[0] * far, out[1] * far + down],
            fold,
            edge: (-near * near).exp(),
            glow: 0.12 * (-26.0 * w * w).exp(),
        }
    }

    /// Colour of the glass that shows `seen`, `front` above the falling end of its band.
    fn color(&self, seen: [f32; 4], front: f32, fallen: f32) -> Rgb {
        let [r, g, b, light] = seen;
        let warm = sm(0.05, 0.6, light);
        let shine = self.edge * (0.05 + 0.50 * light) + self.glow * light;
        let e = (front - 0.187) / 0.1496;
        let end = 0.55 * (-e * e).exp() * (1.0 - fallen * fallen);
        let part = |seen: f32, cold: f32, hot: f32, fold: f32, dye: f32| {
            seen * mix(cold, hot, warm) * (1.0 - fold * self.fold) * mix(1.0, dye, light)
        };
        [
            part(r, 0.80, 1.0, 0.20, 0.985) + 0.004 + shine + 0.16 * end,
            part(g, 0.86, 0.965, 0.42, 0.875) + 0.016 + 0.84 * shine + 0.26 * end,
            part(b, 1.0, 0.985, 0.24, 0.945) + 0.045 + 0.93 * shine + 0.50 * end,
        ]
    }
}

/// Cells of the small sky, across and down, and the corners that they make.
const SKY: [u8; 2] = [63, 35];
const SKY_CORNERS: usize = 64 * 36;

/// The small sky: colour and light at its corners, row by row.
#[derive(Clone, Debug)]
struct Grid(Vec<[f32; 4]>);

impl Grid {
    /// The sky at a place of the frame, between the four corners around it.
    fn at(&self, [x, y]: [f32; 2]) -> [f32; 4] {
        // Two pixels inside the frame, so that there is always a corner after.
        let x = x.clamp(2.0, FRAME[0] - 2.0) / FRAME[0] * f32::from(SKY[0]);
        let y = y.clamp(2.0, FRAME[1] - 2.0) / FRAME[1] * f32::from(SKY[1]);
        let (column, row) = (x.floor(), y.floor());
        let first = (row * 64.0 + column) as usize;
        let around = self.0.get(first..).and_then(|cells| cells.first_chunk());
        let Some(cells): Option<&[[f32; 4]; 66]> = around else {
            return [0.0; 4];
        };
        let blend = |a: [f32; 4], b: [f32; 4], k: f32| {
            [
                mix(a[0], b[0], k),
                mix(a[1], b[1], k),
                mix(a[2], b[2], k),
                mix(a[3], b[3], k),
            ]
        };
        let across = x - column;
        let above = blend(cells[0], cells[1], across);
        let below = blend(cells[64], cells[65], across);
        blend(above, below, y - row)
    }
}

/// Columns of corners across a band: close together on the light of the edge.
const SIDE: [f32; 16] = [
    0.0, 0.012, 0.024, 0.04, 0.065, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.75, 1.0,
];
const PANE: [f32; 17] = [
    0.0, 0.015, 0.03, 0.05, 0.08, 0.13, 0.2, 0.3, 0.45, 0.6, 0.75, 0.88, 0.94, 0.96, 0.975, 0.99,
    1.0,
];

/// The opening, sky included.
#[derive(Clone, Debug)]
pub struct Opening {
    mesh: Mesh,
    pub(crate) spots: Vec<Spot>,
    /// One for each corner of the cascade: its colour at rest, and what it does to the light before.
    glass: Vec<(Tone, Lens)>,
    sky: Grid,
    fit: Fit,
    pixel: f32,
}

impl Default for Opening {
    fn default() -> Self {
        Self::new()
    }
}

impl Opening {
    pub fn new() -> Self {
        let (mesh, spots) = scene(SKY, &SIDE, &PANE);
        let cascade = spots.iter().skip(SKY_CORNERS);
        let mut opening = Self {
            glass: cascade.map(|s| (Tone::new(s), Lens::new(s))).collect(),
            sky: Grid(vec![[0.0; 4]; SKY_CORNERS]),
            fit: Fit::WHOLE,
            pixel: 1.0,
            mesh,
            spots,
        };
        opening.light(OPENING_START_S, 0.0);
        opening
    }

    /// Where the next [`Opening::light`] draws. `pixel` is the size of a physical pixel in points.
    pub fn place(&mut self, fit: Fit, pixel: f32) {
        self.fit = fit;
        self.pixel = pixel;
    }

    /// The picture at `at` on the clock of the start-up. `t` is the time of the light, the one that
    /// [`crate::Bands::rest`] goes on with.
    pub fn light(&mut self, at: f32, t: f64) {
        // The first picture stays before the start, the last one after the end.
        let part = seg(at, OPENING_START_S, OPENING_END_S);
        let now = Moment::new(mix(OPENING_START_S, OPENING_END_S, part), t);
        let (fit, pixel) = (self.fit, self.pixel);
        let mut corners = self.mesh.vertices.iter_mut().zip(&self.spots);
        for (cell, (corner, spot)) in self.sky.0.iter_mut().zip(corners.by_ref()) {
            *cell = now.sky(spot.at);
            let [r, g, b, _] = *cell;
            corner.color = opaque([r, g, b]);
            [corner.x, corner.y] = spot.to_window(spot.at, fit, pixel);
        }
        let tide = tide(t);
        for ((corner, spot), (tone, lens)) in corners.zip(&self.glass) {
            let Some(pipe) = now.pipes.get(spot.band as usize) else {
                continue;
            };
            // The camera moves around a point low in the middle band.
            let place = [
                (spot.at[0] - 1280.0) * now.zoom + 1280.0,
                (spot.at[1] - 900.0) * now.zoom + 900.0,
            ];
            [corner.x, corner.y] = spot.to_window(place, fit, pixel);
            let front = mix(pipe.front[0], pipe.front[1], clamp01(2.0 * spot.u)) - spot.run;
            let alpha = if spot.clear {
                0.0
            } else if pipe.fallen < 1.0 {
                sm(-0.04, 0.34, front)
            } else {
                1.0
            };
            corner.color = if alpha > 0.0 {
                let [r, g, b, _] = self.sky.at(place);
                let rest = tone.color(&tide, [r, g, b]);
                let [x, y] = place;
                let seen = [x + lens.bend[0], y + lens.bend[1] + pipe.lift];
                let glass = lens.color(self.sky.at(seen), front, pipe.fallen);
                rgba(mix3(glass, rest, now.settled), alpha)
            } else {
                [0; 4]
            };
        }
    }

    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dui9_a_frame_of_the_opening_allocates_nothing() {
        let mut opening = Opening::new();
        let memory = |o: &Opening| {
            (
                (o.mesh.vertices.as_ptr(), o.mesh.vertices.capacity()),
                (o.mesh.indices.as_ptr(), o.mesh.indices.capacity()),
                (o.sky.0.as_ptr(), o.sky.0.capacity()),
            )
        };
        let first = memory(&opening);
        for frame in (0..200_u8).map(f32::from) {
            opening.place(Fit::cover(900.0 + frame, 700.0), 0.5);
            opening.light(6.4 + frame * 0.02, f64::from(frame) * 1.7);
            assert_eq!(memory(&opening), first);
        }
    }
}
