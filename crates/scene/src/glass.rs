//! The fill of the tiles: the cascade seen through thick pale glass, as a small picture.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "only floating-point numbers are cast: they saturate, and NaN becomes 0"
)]

use crate::bands::{Bands, Fit, Spot, FRAME};
use crate::opening::Opening;
use crate::paint::{clamp01, mix, Mesh, Rgb, PALE};

/// Columns and rows of the picture, which covers the design frame.
pub const GLASS_SIZE: [usize; 2] = [96, 54];
/// Share of the pale in the mix; the rest is the blurred cascade.
pub const GLASS_PALE: f32 = 0.75;

/// Texels the blur takes on each side, and in all: 240 frame pixels, like the 15 taps of the prototype
/// on its 160 columns.
const REACH: usize = 4;
const TAPS: usize = 9;
const TEXELS: usize = GLASS_SIZE[0] * GLASS_SIZE[1];

/// The three corners of the cascade around the centre of a texel, and what each one weighs there.
#[derive(Clone, Copy, Debug, Default)]
struct Texel {
    corners: [u32; 3],
    weights: [f32; 3],
}

/// The glass of the tiles.
#[derive(Clone, Debug)]
pub struct Glass {
    texels: Vec<Texel>,
    /// Number of corners of the drawing they were found on: it tells the opening from the cascade at rest.
    corners: usize,
    taps: [f32; TAPS],
    /// The picture, sharp then blurred, 0 to 255; and the same blurred one way.
    picture: Vec<Rgb>,
    side: Vec<Rgb>,
    pixels: Vec<[u8; 4]>,
}

/// The items whose number lies between the lowest and the highest of three places.
fn between<I: Iterator>(items: I, [a, b, c]: [f32; 3]) -> impl Iterator<Item = I::Item> {
    let first = a.min(b).min(c).ceil().max(0.0);
    let last = a.max(b).max(c).floor();
    items
        .skip(first as usize)
        .take((last - first + 1.0) as usize)
}

/// Twice the area of a triangle, with the sign of its direction.
fn cross(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Adds each line of `from`, as strong as its tap, to `to`. The parts are added in the order of the
/// taps, so the compiler can work on several of them at once.
fn add<'a>(from: impl Iterator<Item = &'a [Rgb]>, taps: &[f32; TAPS], to: &mut [Rgb]) {
    to.fill([0.0; 3]);
    for (line, tap) in from.zip(taps) {
        for (out, part) in to.as_flattened_mut().iter_mut().zip(line.as_flattened()) {
            *out += part * tap;
        }
    }
}

/// Blurs the lines of a picture. The first and the last texel go on beyond the border.
fn blur_lines(from: &[Rgb], taps: &[f32; TAPS], to: &mut [Rgb]) {
    let mut line = [[0.0; 3]; GLASS_SIZE[0] + TAPS - 1];
    let rows = from.as_chunks::<{ GLASS_SIZE[0] }>().0;
    let to = to.as_chunks_mut::<{ GLASS_SIZE[0] }>().0;
    for (row, to) in rows.iter().zip(to) {
        for (x, cell) in line.iter_mut().enumerate() {
            let inside = row.get(x.saturating_sub(REACH)).or(row.last());
            *cell = inside.copied().unwrap_or_default();
        }
        add(line.windows(GLASS_SIZE[0]), taps, to);
    }
}

/// Blurs the columns of a picture in the same way.
fn blur_columns(from: &[Rgb], taps: &[f32; TAPS], to: &mut [Rgb]) {
    let rows = from.as_chunks::<{ GLASS_SIZE[0] }>().0;
    let to = to.as_chunks_mut::<{ GLASS_SIZE[0] }>().0;
    for (y, to) in to.iter_mut().enumerate() {
        let around = (0..TAPS).map(|k| {
            let row = y.saturating_add(k).saturating_sub(REACH);
            let row = rows.get(row).or(rows.last());
            row.map_or(&[][..], <[Rgb; GLASS_SIZE[0]]>::as_slice)
        });
        add(around, taps, to);
    }
}

impl Glass {
    /// The glass at rest. Its picture is made by [`Glass::update`].
    pub fn new(bands: &Bands) -> Self {
        Self::over(bands.mesh(), &bands.spots)
    }

    /// The glass of the tiles that arrive. Its picture is made by [`Glass::follow`].
    pub fn of_opening(opening: &Opening) -> Self {
        Self::over(opening.mesh(), &opening.spots)
    }

    fn over(mesh: &Mesh, spots: &[Spot]) -> Self {
        // The prototype blurs 160 columns with exp(-f * f / 22).
        let mut taps = [0.0; TAPS];
        for (k, tap) in taps.iter_mut().enumerate() {
            let away = (k as f32 - REACH as f32) * 160.0 / GLASS_SIZE[0] as f32;
            *tap = (-away * away / 22.0).exp();
        }
        let sum: f32 = taps.iter().sum();
        let mut glass = Self {
            texels: vec![Texel::default(); TEXELS],
            corners: 0,
            taps: taps.map(|tap| tap / sum),
            picture: vec![[0.0; 3]; TEXELS],
            side: vec![[0.0; 3]; TEXELS],
            pixels: vec![[0, 0, 0, 255]; TEXELS],
        };
        glass.find(mesh, spots);
        glass
    }

    /// Finds what each texel shows of a drawing.
    fn find(&mut self, mesh: &Mesh, spots: &[Spot]) {
        self.corners = spots.len();
        let size = GLASS_SIZE.map(|n| n as f32);
        // Counted in texels, a whole number at the centre of each one.
        let place = |corner: u32| {
            let [x, y] = spots.get(corner as usize)?.at;
            Some([x / FRAME[0] * size[0] - 0.5, y / FRAME[1] * size[1] - 0.5])
        };
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let &[i, j, k] = triangle;
            let (Some(a), Some(b), Some(c)) = (place(i), place(j), place(k)) else {
                continue;
            };
            let area = cross(a, b, c);
            if area == 0.0 {
                continue;
            }
            // In painting order: the last triangle over a texel is the one that shows.
            let rows = self
                .texels
                .as_chunks_mut::<{ GLASS_SIZE[0] }>()
                .0
                .iter_mut()
                .enumerate();
            for (y, row) in between(rows, [a[1], b[1], c[1]]) {
                for (x, texel) in between(row.iter_mut().enumerate(), [a[0], b[0], c[0]]) {
                    let at = [x as f32, y as f32];
                    let weights = [cross(b, c, at), cross(c, a, at), cross(a, b, at)];
                    let weights = weights.map(|part| part / area);
                    if weights.iter().all(|&part| part >= 0.0) {
                        *texel = Texel {
                            corners: [i, j, k],
                            weights,
                        };
                    }
                }
            }
        }
    }

    /// Makes the picture from the colours the bands hold at that moment.
    pub fn update(&mut self, bands: &Bands) {
        self.show(bands.mesh(), &bands.spots, GLASS_PALE);
    }

    /// Makes the picture from the colours the opening holds at that moment, without the pale: each tile
    /// adds its own share of it, see [`crate::Arrival::layers`]. It is right once the bands are down and
    /// opaque, which is before the first tile comes.
    pub fn follow(&mut self, opening: &Opening) {
        self.show(opening.mesh(), &opening.spots, 0.0);
    }

    fn show(&mut self, mesh: &Mesh, spots: &[Spot], pale: f32) {
        // The app has gone on to the other drawing.
        if self.corners != spots.len() {
            self.find(mesh, spots);
        }
        let corners = &mesh.vertices;
        for (out, texel) in self.picture.iter_mut().zip(&self.texels) {
            *out = [0.0; 3];
            for (corner, weight) in texel.corners.iter().zip(texel.weights) {
                let color = corners.get(*corner as usize).map_or([0; 4], |c| c.color);
                for (out, byte) in out.iter_mut().zip(color) {
                    *out += f32::from(byte) * weight;
                }
            }
        }
        blur_lines(&self.picture, &self.taps, &mut self.side);
        blur_columns(&self.side, &self.taps, &mut self.picture);
        for (pixel, color) in self.pixels.iter_mut().zip(&self.picture) {
            for ((out, blurred), tint) in pixel.iter_mut().zip(color).zip(PALE) {
                *out = (mix(*blurred, tint * 255.0, pale) + 0.5) as u8;
            }
        }
    }

    /// Opaque, row by row from the top.
    pub fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    /// The place in the picture, `0.0..=1.0`, of a point of the window.
    pub fn uv(fit: Fit, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = fit.to_frame(p);
        [clamp01(x / FRAME[0]), clamp01(y / FRAME[1])]
    }

    /// The darkest and the brightest value that each part of the colour can ever take at rest, after
    /// [`Glass::update`]. The opening goes beyond both.
    pub fn bounds() -> ([u8; 3], [u8; 3]) {
        ([179, 197, 236], [238, 239, 254])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dui4_a_frame_of_glass_allocates_nothing() {
        let (mut opening, mut bands) = (Opening::new(), Bands::new());
        let mut glass = Glass::of_opening(&opening);
        let memory = |g: &Glass| {
            let sizes = [&g.picture, &g.side].map(|v| (v.as_ptr(), v.capacity()));
            let texels = (g.texels.as_ptr(), g.texels.capacity());
            (sizes, texels, g.pixels.as_ptr(), g.pixels.capacity())
        };
        let first = memory(&glass);
        // The opening, then the cascade at rest: the change of drawing allocates nothing either.
        for frame in 0..200_u8 {
            opening.light(6.4 + f32::from(frame) * 0.02, f64::from(frame));
            glass.follow(&opening);
            assert_eq!(memory(&glass), first);
        }
        for frame in 0..200_u8 {
            bands.rest(f64::from(frame) * 1.7);
            glass.update(&bands);
            assert_eq!(memory(&glass), first);
        }
    }

    #[test]
    fn test_dui4_the_texels_are_only_searched_when_the_drawing_changes() {
        let (opening, bands) = (Opening::new(), Bands::new());
        let mut glass = Glass::new(&bands);
        // A search costs several times the rest of the frame. It fills the emptied texels again.
        let mut searched = |show: &dyn Fn(&mut Glass)| {
            glass.texels.fill(Texel::default());
            show(&mut glass);
            glass.texels.iter().any(|texel| texel.weights != [0.0; 3])
        };
        assert!(!searched(&|glass| glass.update(&bands)));
        assert!(searched(&|glass| glass.follow(&opening)));
        assert!(!searched(&|glass| glass.follow(&opening)));
        assert!(searched(&|glass| glass.update(&bands)));
    }

    #[test]
    fn test_dui5_no_light_can_bring_the_glass_out_of_its_bounds() {
        let mut bands = Bands::new();
        let mut glass = Glass::new(&bands);
        let (dark, bright) = Glass::bounds();
        // Every step from the corners to the picture grows with the colours it is given: weights, blur,
        // mix and roundings. So the extreme colours of the corners give the extreme pictures.
        bands.extreme(false);
        glass.update(&bands);
        for texel in glass.pixels() {
            assert!(texel.iter().zip(dark).all(|(k, b)| *k >= b), "{texel:?}");
        }
        bands.extreme(true);
        glass.update(&bands);
        for texel in glass.pixels() {
            assert!(texel.iter().zip(bright).all(|(k, b)| *k <= b), "{texel:?}");
        }
    }
}
