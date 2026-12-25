//! The cascade at rest: a sky that turns from pink to blue and, over it, bands of glass that fall side
//! by side and open at the bottom. Two slow waves of light run down along them.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "only floating-point numbers are cast: they saturate, and NaN becomes 0"
)]

use std::f32::consts::TAU;

use crate::paint::{clamp01, finite, mix, mix3, sm, Mesh, Rgb, BLUE, PALE, PINK};

/// The design frame, in frame pixels.
pub const FRAME: [f32; 2] = [2559.0, 1449.0];

/// Where the design frame lands in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

impl Fit {
    /// The frame at its own size.
    pub(crate) const WHOLE: Self = Self {
        scale: 1.0,
        x: 0.0,
        y: 0.0,
    };

    /// Fills the window: centred, never distorted.
    pub fn cover(width: f32, height: f32) -> Self {
        let [w, h] = [width, height].map(|side| finite(side).max(0.0));
        let scale = (w / FRAME[0]).max(h / FRAME[1]);
        Self {
            scale,
            x: finite((w - FRAME[0] * scale) / 2.0),
            y: finite((h - FRAME[1] * scale) / 2.0),
        }
    }

    pub fn to_window(self, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = p;
        [
            finite(x * self.scale + self.x),
            finite(y * self.scale + self.y),
        ]
    }

    pub fn to_frame(self, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = p;
        [
            finite((x - self.x) / self.scale),
            finite((y - self.y) / self.scale),
        ]
    }
}

/// The band in the middle of the window. The others come in pairs, from 0 on the outside to 5.
pub(crate) const MIDDLE: f32 = 6.0;

/// Part of the height of a band where its gradient bends.
const BEND: f32 = 0.67;
/// Rows of corners above and below that bend; one row sits on it.
const ABOVE: f32 = 37.0;
const BELOW: f32 = 35.0;

/// Columns of corners, from the outer edge of a band (0) to the inner one (1). They are close together
/// where the light of the edge and the colour of the next band fade.
const SIDE: [f32; 9] = [0.0, 0.012, 0.1, 0.15, 0.25, 0.35, 0.45, 0.5, 1.0];
const PANE: [f32; 2] = [0.0, 1.0];

/// A corner of the picture in the design frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Spot {
    pub(crate) at: [f32; 2],
    pub(crate) band: f32,
    /// Place across the band, 0 at the outer edge and 1 at the inner one.
    pub(crate) u: f32,
    /// Way run along the band from the top, in heights of the frame.
    pub(crate) run: f32,
    /// Direction of the outer edge.
    pub(crate) out: [f32; 2],
    /// Physical pixels between the corner and its place, along `out`. An edge fades over one pixel, half
    /// of it on each side, because nothing else smooths the edges of a mesh.
    shift: f32,
    /// The side of that strip where nothing is left of the band.
    pub(crate) clear: bool,
}

impl Spot {
    /// The corner in the window, when its place in the frame is `at`.
    pub(crate) fn to_window(self, at: [f32; 2], fit: Fit, pixel: f32) -> [f32; 2] {
        let [x, y] = fit.to_window(at);
        let shift = self.shift * finite(pixel).max(0.0);
        [
            finite(x + self.out[0] * shift),
            finite(y + self.out[1] * shift),
        ]
    }
}

/// Height over which the gradient of a band is spread.
fn tall(band: f32) -> f32 {
    if band < MIDDLE {
        FRAME[1] + 100.0 * band
    } else {
        2050.0
    }
}

/// Middle line of a band from its top (`q` = 0) to its end (1): place, and speed along `q`.
fn line(band: f32, q: f32) -> [[f32; 2]; 2] {
    /// Second point of the curve, as a part of the height.
    const BOW: f32 = 0.397_97;
    let (top, reach) = if band < MIDDLE {
        (780.0 + 100.0 * band, 900.0)
    } else {
        (1280.0, 0.0)
    };
    let (tall, p) = (tall(band), 1.0 - q);
    [
        [
            top - reach * q * q * q,
            tall * (3.0 * p * p * q * BOW + 3.0 * p * q * q + q * q * q),
        ],
        [
            -3.0 * reach * q * q,
            tall * (3.0 * p * p * BOW + 6.0 * p * q * (1.0 - BOW)),
        ],
    ]
}

/// The corner of a band at `q` along it and `u` across it.
fn spot(band: f32, q: f32, u: f32) -> Spot {
    let [[x, y], [dx, dy]] = line(band, q);
    let speed = dx.hypot(dy);
    let out = [-dy / speed, dx / speed];
    let mut away = 100.0 - 200.0 * u;
    if band < MIDDLE {
        // The middle band is not opaque while it falls: the others stop where it starts.
        away = away.max((1181.0 - x) / out[0]);
    }
    // Gauss integration of the speed on three points.
    let run = [(0.112_702, 5.0), (0.5, 8.0), (0.887_298, 5.0)].map(|(at, weight)| {
        let [_, [dx, dy]] = line(band, q * at);
        weight / 18.0 * dx.hypot(dy)
    });
    Spot {
        at: [x + out[0] * away, y + out[1] * away],
        band,
        u: (100.0 - away) / 200.0,
        run: run.iter().sum::<f32>() * q / FRAME[1],
        out,
        ..Spot::default()
    }
}

/// Where the column `u` of a band crosses the bend of its gradient, along the band.
fn bend(band: f32, u: f32) -> f32 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let q = (low + high) / 2.0;
        if spot(band, q, u).at[1] < BEND * tall(band) {
            low = q;
        } else {
            high = q;
        }
    }
    low
}

/// Corners laid row after row, each row sewn to the one above.
#[derive(Default)]
struct Weave {
    mesh: Mesh,
    spots: Vec<Spot>,
    above: Vec<u32>,
}

impl Weave {
    fn row(&mut self, spots: Vec<Spot>) {
        let mut row = Vec::with_capacity(spots.len());
        for spot in &spots {
            let alpha = if spot.clear { 0 } else { 255 };
            row.push(self.mesh.corner(0.0, 0.0, [0, 0, 0, alpha]));
        }
        for (high, low) in self.above.windows(2).zip(row.windows(2)) {
            if let (&[a, b], &[c, d]) = (high, low) {
                self.mesh.indices.extend([a, b, c, b, d, c]);
            }
        }
        self.spots.extend(spots);
        self.above = row;
    }
}

/// The sky cut in `cells` and, over it, the cascade cut in the columns `side` or, for the middle band,
/// `pane`. The corners have their opacity, but no colour and no place in the window yet.
pub(crate) fn scene(cells: [u8; 2], side: &[f32], pane: &[f32]) -> (Mesh, Vec<Spot>) {
    let mut weave = Weave::default();
    let [columns, rows] = cells;
    let part = |n: u8, of: u8| f32::from(n) / f32::from(of);
    for y in 0..=rows {
        let spot = |x| Spot {
            at: [FRAME[0] * part(x, columns), FRAME[1] * part(y, rows)],
            ..Spot::default()
        };
        weave.row((0..=columns).map(spot).collect());
    }
    // From the outside in, a band on the left, then the same on the right; the middle one is alone.
    for (band, right) in (0..13_u8).map(|n| (f32::from(n / 2), n % 2 == 1)) {
        let columns = if band < MIDDLE { side } else { pane };
        let columns: Vec<_> = columns.iter().map(|&u| (u, bend(band, u))).collect();
        weave.above.clear();
        for j in (0..=72_u8).map(f32::from) {
            let mut row = Vec::new();
            for &(u, bend) in &columns {
                let q = if j < ABOVE {
                    bend * j / ABOVE
                } else {
                    mix(bend, 1.0, (j - ABOVE) / BELOW)
                };
                let mut spot = spot(band, q, u);
                if right {
                    spot.at[0] = 2560.0 - spot.at[0];
                    spot.out[0] = -spot.out[0];
                }
                if u == 0.0 || (u == 1.0 && band == MIDDLE) {
                    let strip = [(0.5, u == 0.0), (-0.5, u == 1.0)];
                    row.extend(strip.map(|(shift, clear)| Spot {
                        shift,
                        clear,
                        ..spot
                    }));
                } else {
                    row.push(spot);
                }
            }
            let [wide, high] = FRAME;
            let hidden = |s: &Spot| s.at[1] > high || s.at[0] < 0.0 || s.at[0] > wide;
            let last = row.iter().all(hidden);
            weave.row(row);
            if last {
                break;
            }
        }
    }
    (weave.mesh, weave.spots)
}

/// The sky at rest, from the top of the frame (0) to its bottom (1).
pub(crate) fn dusk(down: f32) -> Rgb {
    mix3(PINK, BLUE, down)
}

/// Cosine and sine of the part of a turn that each of the two waves of light has made.
pub(crate) type Tide = [[f32; 2]; 2];

pub(crate) fn tide(t: f64) -> Tide {
    [0.105, 0.163].map(|turns_per_second| {
        // Down to one turn before f32: the light is as smooth after a week as after a second.
        let turn = clamp01((t * turns_per_second).rem_euclid(1.0) as f32);
        let (sin, cos) = (turn * TAU).sin_cos();
        [cos, sin]
    })
}

/// What gives a corner of the cascade its colour at rest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tone {
    /// Cosine and sine of the place of the corner in each wave.
    waves: Tide,
    /// Colour of the glass, and share of the sky seen through it.
    own: Rgb,
    through: f32,
    /// Share of the waves that it takes, and light that never leaves the outer edge.
    gain: f32,
    edge: f32,
    /// Height in the frame, 0 at the top and 1 at the bottom.
    down: f32,
}

impl Tone {
    pub(crate) fn new(spot: &Spot) -> Self {
        let &Spot { band, u, run, .. } = spot;
        let y = spot.at[1];
        let hue = |band: f32| {
            let down = clamp01(y / tall(band));
            if down < BEND {
                mix3(BLUE, PINK, down / BEND)
            } else {
                mix3(PINK, PALE, (down - BEND) / (1.0 - BEND))
            }
        };
        let turn = |turns: f32| {
            let (sin, cos) = (turns * TAU).sin_cos();
            [cos, sin]
        };
        let late = 0.13 * (MIDDLE - band);
        let mut tone = Self {
            waves: [turn(0.72 * run + late), turn(1.23 * run + 1.7 * late + 0.3)],
            own: hue(band),
            through: 0.0,
            // One light over the whole width: that is the middle band.
            gain: 0.87,
            edge: 0.0,
            down: clamp01(y / FRAME[1]),
        };
        if band < MIDDLE {
            // A tenth of the colour is what lies behind: the next band outwards, then the sky.
            let sky = if band > 0.0 { sm(0.08, 0.48, u) } else { 1.0 };
            for (own, next) in tone.own.iter_mut().zip(hue(band - 1.0)) {
                *own = 0.9 * *own + 0.1 * (1.0 - sky) * next;
            }
            tone.through = 0.1 * sky;
            tone.gain = mix(1.12, 0.62, clamp01(2.0 * u));
            tone.edge = 0.13 * clamp01(1.0 - (u - 0.012) / 0.088);
        }
        tone
    }

    /// Colour of the corner with the waves at `tide` and `sky` behind the glass.
    pub(crate) fn color(&self, tide: &Tide, sky: Rgb) -> Rgb {
        let [[a, b], [c, d]] = self.waves;
        let [[e, f], [g, h]] = tide;
        let long = 0.5 + 0.5 * (a * e + b * f);
        let long = long * long * long;
        let short = 0.5 + 0.5 * (c * g + d * h);
        let short = short * short * short * short;
        let light = (0.40 * long + 0.22 * short) * self.gain + self.edge;
        self.lit(0.10 * (1.0 - long), light, sky)
    }

    /// The glass darkened by `shade`, then carried towards the colour of the light.
    fn lit(&self, shade: f32, light: f32, sky: Rgb) -> Rgb {
        let part = |own: f32, sky: f32, shade: f32, lit: f32| {
            mix((own + self.through * sky) * (1.0 - shade), lit, light)
        };
        [
            part(self.own[0], sky[0], shade, mix(0.588, 1.0, self.down)),
            part(self.own[1], sky[1], shade, mix(0.698, 0.965, self.down)),
            part(self.own[2], sky[2], 0.35 * shade, 1.0),
        ]
    }
}

/// Bytes of a colour without transparency.
pub(crate) fn opaque(c: Rgb) -> [u8; 4] {
    let [r, g, b] = c.map(|k| (k * 255.0 + 0.5) as u8);
    [r, g, b, 255]
}

/// The sky at rest is a straight gradient: its four corners are enough.
const SKY_CELLS: [u8; 2] = [1, 1];
const SKY_CORNERS: usize = 4;

/// The cascade at rest, with the sky behind it.
#[derive(Clone, Debug)]
pub struct Bands {
    mesh: Mesh,
    pub(crate) spots: Vec<Spot>,
    /// One for each corner of the cascade.
    tones: Vec<Tone>,
}

impl Default for Bands {
    fn default() -> Self {
        Self::new()
    }
}

impl Bands {
    pub fn new() -> Self {
        let (mut mesh, spots) = scene(SKY_CELLS, &SIDE, &PANE);
        for (corner, spot) in mesh.vertices.iter_mut().zip(&spots).take(SKY_CORNERS) {
            corner.color = opaque(dusk(spot.at[1] / FRAME[1]));
        }
        let mut bands = Self {
            tones: spots.iter().skip(SKY_CORNERS).map(Tone::new).collect(),
            mesh,
            spots,
        };
        bands.place(Fit::WHOLE, 1.0);
        bands.rest(0.0);
        bands
    }

    /// Puts the picture in the window. `pixel` is the size of one physical pixel in points.
    pub fn place(&mut self, fit: Fit, pixel: f32) {
        for (corner, spot) in self.mesh.vertices.iter_mut().zip(&self.spots) {
            [corner.x, corner.y] = spot.to_window(spot.at, fit, pixel);
        }
    }

    /// Lights the cascade as it is `t` seconds after any fixed moment.
    pub fn rest(&mut self, t: f64) {
        let tide = tide(t);
        self.paint(|tone| opaque(tone.color(&tide, dusk(tone.down))));
    }

    fn paint(&mut self, color: impl Fn(&Tone) -> [u8; 4]) {
        let cascade = self.mesh.vertices.iter_mut().skip(SKY_CORNERS);
        for (corner, tone) in cascade.zip(&self.tones) {
            if corner.color[3] > 0 {
                corner.color = color(tone);
            }
        }
    }

    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
}

#[cfg(test)]
impl Bands {
    /// Gives each corner the darkest or the brightest colour that any light can give it. A colour is a
    /// straight line in the shade and in the light, so it is there when each of them is at one end.
    pub(crate) fn extreme(&mut self, brightest: bool) {
        self.paint(|tone| {
            let full = tone.edge + 0.62 * tone.gain;
            let ends = [(0.0, tone.edge), (0.1, tone.edge), (0.0, full), (0.1, full)];
            let colors = ends.map(|(shade, light)| opaque(tone.lit(shade, light, dusk(tone.down))));
            let end = |k: fn(&[u8; 4]) -> u8| {
                let all = colors.iter().map(k);
                if brightest { all.max() } else { all.min() }.unwrap_or(0)
            };
            [end(|c| c[0]), end(|c| c[1]), end(|c| c[2]), 255]
        });
    }
}
