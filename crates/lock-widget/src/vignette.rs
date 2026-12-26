//! Intruder alarm vignette of the widget (GitHub #743 part 4, spec §4.3.3): the pure strobe
//! state fed by the alarm read timer, and the precomputed red edge vignette painted over the
//! background, row by row.
//!
//! The colour rule is the one of `Docs/LOCKSCREEN_WIDGET.md` §12: for a band pixel at depths
//! `(dx, dy)` from the nearest vertical and horizontal edges, `a_x = vignette_alpha(dx, band)`,
//! `a_y = vignette_alpha(dy, band)`, `a = 1 - (1 - a_x)(1 - a_y)`, colour
//! `mix(BACKGROUND, VIGNETTE_RGB, a)`. [`VignetteCache`] stores exactly these colours once per
//! surface size, so [`paint_vignette`] does no float work per pixel and allocates nothing. Under the
//! curtain, which has no single colour behind it, the red is laid over the pixels already there.

use soos_lock_eyes::design::Design;
use soos_lockstatus::alarm::{vignette_alpha, vignette_band_px, StrobeCursor, VIGNETTE_RGB};

use crate::layout::{buffer_len, Rect};
use crate::palette::{ground, mix, Rgb, BACKGROUND};
use crate::raster::Canvas;

/// Upper bound of the vignette caches of every surface together (spec §4.3.4); a surface whose
/// cache would pass it gets no vignette (fail-off).
pub const MAX_VIGNETTE_CACHE_BYTES: usize = 9_000_000;

/// Pure strobe state of the widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VignetteState {
    live: bool,
    cursor: Option<StrobeCursor>,
    reduced: bool,
}

impl VignetteState {
    /// Not live.
    #[must_use]
    pub fn new(reduced: bool) -> Self {
        Self {
            live: false,
            cursor: None,
            reduced,
        }
    }

    /// Returns whether the visible state may have changed. A live -> live update keeps the
    /// origin; not live -> live sets the origin to `now_ms`; live -> not live clears it.
    pub fn set_live(&mut self, live: bool, now_ms: u64) -> bool {
        if live == self.live {
            return false;
        }
        self.live = live;
        self.cursor = live.then(|| StrobeCursor::new(now_ms, self.reduced));
        true
    }

    /// On iff live and the cursor's step at `now_ms` is on.
    #[must_use]
    pub fn on(&self, now_ms: u64) -> bool {
        self.cursor.is_some_and(|cursor| cursor.at(now_ms).on)
    }

    /// The next edge while live, `None` otherwise.
    #[must_use]
    pub fn next_edge_ms(&self, now_ms: u64) -> Option<u64> {
        self.cursor.map(|cursor| cursor.at(now_ms).next_edge_ms)
    }
}

/// Colours of the vignette over `BACKGROUND` for one surface size, built once per size.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteCache {
    width: u32,
    height: u32,
    band: u32,
    /// What lies behind the design (GitHub #1008): the colour the red is mixed with.
    ground: Rgb,
    /// Mixed with the pixels already there instead of `ground` (see [`Self::veil`]).
    veil: bool,
    /// `band` ARGB pixels: column colour at depth d of the side bands (also the row colour of
    /// the top and bottom bands outside the corners).
    edge: Vec<[u8; 4]>,
    /// `band × band` ARGB pixels: the corner tile, row = depth from the horizontal edge,
    /// column = depth from the vertical edge; the other three corners are its mirror images.
    corner: Vec<[u8; 4]>,
}

/// Bytes of the cache of a `width` × `height` surface, `4 * (band + band * band)`, computed
/// before any allocation; `None` when the size is over the layout budgets, the band is 0, or the
/// product overflows. The budget [`MAX_VIGNETTE_CACHE_BYTES`] is not applied here.
#[must_use]
pub fn vignette_cache_bytes(width: u32, height: u32) -> Option<usize> {
    buffer_len(width, height)?;
    let band = usize::try_from(vignette_band_px(width, height)).ok()?;
    if band == 0 {
        return None;
    }
    band.checked_mul(band)?.checked_add(band)?.checked_mul(4)
}

/// The composed alpha of two overlapping bands, `1 - (1 - a_x)(1 - a_y)`, in this operand order
/// (the reference expression; the far axis of an edge pixel passes `0.0`).
fn compose(a_x: f32, a_y: f32) -> f32 {
    1.0 - (1.0 - a_x) * (1.0 - a_y)
}

/// The exact byte layout of one canvas pixel (`B, G, R, 0xFF`).
fn argb(color: Rgb) -> [u8; 4] {
    [color.2, color.1, color.0, 0xFF]
}

impl VignetteCache {
    /// [`Self::over`] the brand background.
    #[must_use]
    pub fn for_size(width: u32, height: u32) -> Option<Self> {
        Self::over(width, height, BACKGROUND)
    }

    /// `None` when either side is 0, the band is 0, or the size is over the layout budgets
    /// (also when the cache would pass [`MAX_VIGNETTE_CACHE_BYTES`] or cannot be allocated).
    #[must_use]
    pub fn over(width: u32, height: u32, ground: Rgb) -> Option<Self> {
        let bytes = vignette_cache_bytes(width, height)?;
        if bytes > MAX_VIGNETTE_CACHE_BYTES {
            return None;
        }
        let band = vignette_band_px(width, height);
        let len = usize::try_from(band).ok()?;
        let tile = len.checked_mul(len)?;
        let red = Rgb(VIGNETTE_RGB.0, VIGNETTE_RGB.1, VIGNETTE_RGB.2);

        let mut alphas: Vec<f32> = Vec::new();
        alphas.try_reserve_exact(len).ok()?;
        alphas.extend((0..band).map(|depth| vignette_alpha(depth, band)));

        let mut edge: Vec<[u8; 4]> = Vec::new();
        edge.try_reserve_exact(len).ok()?;
        edge.extend(
            alphas
                .iter()
                .map(|&a| argb(mix(ground, red, compose(a, 0.0)))),
        );

        let mut corner: Vec<[u8; 4]> = Vec::new();
        corner.try_reserve_exact(tile).ok()?;
        for &a_y in &alphas {
            corner.extend(
                alphas
                    .iter()
                    .map(|&a_x| argb(mix(ground, red, compose(a_x, a_y)))),
            );
        }
        Some(Self {
            width,
            height,
            band,
            ground,
            veil: false,
            edge,
            corner,
        })
    }

    /// The cache `design` needs: a veil for the curtain, else the red mixed with the one colour
    /// behind the design.
    #[must_use]
    pub fn for_design(design: Design, width: u32, height: u32) -> Option<Self> {
        if design == Design::Curtain {
            Self::veil(width, height)
        } else {
            Self::over(width, height, ground(design))
        }
    }

    /// A vignette laid over the pixels already there (the curtain has no single colour behind it).
    /// Over black each stored colour is pure red whose value is also its opacity.
    #[must_use]
    pub fn veil(width: u32, height: u32) -> Option<Self> {
        Self::over(width, height, Rgb(0, 0, 0)).map(|cache| Self {
            veil: true,
            ..cache
        })
    }

    /// Exactly `4 * (band + band * band)` bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.edge
            .len()
            .saturating_add(self.corner.len())
            .saturating_mul(4)
    }

    /// The four band rectangles (top, bottom, left, right; the side bands exclude the corners),
    /// the damage of a vignette edge.
    #[must_use]
    pub fn band_rects(&self) -> [Rect; 4] {
        let (w, h, b) = (self.width, self.height, self.band);
        let side = h.saturating_sub(b.saturating_mul(2));
        [
            Rect {
                x: 0,
                y: 0,
                w,
                h: b,
            },
            Rect {
                x: 0,
                y: h.saturating_sub(b),
                w,
                h: b,
            },
            Rect {
                x: 0,
                y: b,
                w: b,
                h: side,
            },
            Rect {
                x: w.saturating_sub(b),
                y: b,
                w: b,
                h: side,
            },
        ]
    }
}

/// Where the colours of one row segment come from.
#[derive(Clone, Copy)]
enum Source<'a> {
    /// One colour for every pixel.
    Fill([u8; 4]),
    /// Pixel `x` takes `table[x]` (left corner, left band).
    Forward(&'a [[u8; 4]]),
    /// Pixel `x` takes `table[w - 1 - x]` (right corner, right band).
    Reverse(&'a [[u8; 4]]),
}

/// What one frame owes the bands when they should be `wanted`: whether the buffer in hand holds
/// another state (`painted`) and must be painted, and whether the compositor must be told, which
/// also depends on what the output shows (`shown`, maybe from the other buffer).
#[must_use]
pub fn vignette_work(painted: Option<bool>, shown: Option<bool>, wanted: bool) -> (bool, bool) {
    let paint = painted != Some(wanted);
    (paint, paint || shown != Some(wanted))
}

const _: () = assert!(VIGNETTE_RGB.0 == 255 && VIGNETTE_RGB.1 == 0 && VIGNETTE_RGB.2 == 0);

/// Writes `px`, or lays it over the pixel already there: a veil is red on black, so its red is its
/// opacity.
fn put(dst: &mut [u8; 4], px: [u8; 4], veil: bool) {
    if !veil {
        *dst = px;
        return;
    }
    let [blue, green, red, _] = *dst;
    let [_, _, over, _] = px;
    let keep = |c: u8| {
        let part = u16::from(c).saturating_mul(u16::from(u8::MAX.saturating_sub(over)));
        u8::try_from(part.saturating_add(127) / 255).unwrap_or(u8::MAX)
    };
    *dst = [
        keep(blue),
        keep(green),
        keep(red).saturating_add(over),
        0xFF,
    ];
}

/// Writes the pixels `[lo, hi) ∩ [clip_lo, clip_hi)` of row `y` from `source`; a
/// lookup outside the table or the canvas writes nothing.
fn write_segment(
    canvas: &mut Canvas<'_>,
    y: u32,
    (lo, hi): (u32, u32),
    (clip_lo, clip_hi): (u32, u32),
    source: Source<'_>,
    veil: bool,
) {
    let x0 = lo.max(clip_lo);
    let x1 = hi.min(clip_hi);
    let Some(count) = x1.checked_sub(x0).filter(|count| *count > 0) else {
        return;
    };
    let width = canvas.width();
    let Some(row) = canvas.row_span_mut(x0, y, count) else {
        return;
    };
    match source {
        Source::Fill(px) => {
            for dst in row.as_chunks_mut::<4>().0 {
                put(dst, px, veil);
            }
        }
        Source::Forward(table) => {
            let (Ok(start), Ok(end)) = (usize::try_from(x0), usize::try_from(x1)) else {
                return;
            };
            let Some(colours) = table.get(start..end) else {
                return;
            };
            for (dst, px) in row.as_chunks_mut::<4>().0.iter_mut().zip(colours) {
                put(dst, *px, veil);
            }
        }
        Source::Reverse(table) => {
            // Pixels x0..x1 map to the depths w-1-x0 down to w-x1.
            let (Some(first), Some(last)) = (width.checked_sub(x1), width.checked_sub(x0)) else {
                return;
            };
            let (Ok(start), Ok(end)) = (usize::try_from(first), usize::try_from(last)) else {
                return;
            };
            let Some(colours) = table.get(start..end) else {
                return;
            };
            for (dst, px) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(colours.iter().rev())
            {
                put(dst, *px, veil);
            }
        }
    }
}

/// The corner row and the edge colour of a top or bottom band row at depth `dy`.
fn band_row(cache: &VignetteCache, dy: u32) -> Option<(&[[u8; 4]], [u8; 4])> {
    let depth = usize::try_from(dy).ok()?;
    let band = usize::try_from(cache.band).ok()?;
    let start = depth.checked_mul(band)?;
    let row = cache.corner.get(start..start.checked_add(band)?)?;
    let edge = cache.edge.get(depth)?;
    Some((row, *edge))
}

/// Writes the vignette (`on`) or the plain background (`!on`) into the band pixels inside
/// `clip`. No float maths per pixel; nothing
/// outside `clip` or the bands is written. A cache of another size writes nothing.
pub fn paint_vignette(canvas: &mut Canvas<'_>, cache: &VignetteCache, on: bool, clip: Rect) {
    let (w, h, b) = (cache.width, cache.height, cache.band);
    if canvas.width() != w || canvas.height() != h || b == 0 || (cache.veil && !on) {
        return;
    }
    let area = clip.intersect(&Rect { x: 0, y: 0, w, h });
    let span = (area.x, area.right());
    let right_band = w.saturating_sub(b);
    let background = Source::Fill(argb(cache.ground));
    for y in area.y..area.bottom() {
        let dy = y.min(h.saturating_sub(1).saturating_sub(y));
        if dy < b {
            // Top or bottom band: corner, middle, corner.
            let (left, middle, right) = if on {
                let Some((row, edge)) = band_row(cache, dy) else {
                    continue;
                };
                (
                    Source::Forward(row),
                    Source::Fill(edge),
                    Source::Reverse(row),
                )
            } else {
                (background, background, background)
            };
            write_segment(canvas, y, (0, b), span, left, cache.veil);
            write_segment(canvas, y, (b, right_band), span, middle, cache.veil);
            write_segment(canvas, y, (right_band, w), span, right, cache.veil);
        } else {
            // Side bands only.
            let (left, right) = if on {
                (
                    Source::Forward(cache.edge.as_slice()),
                    Source::Reverse(cache.edge.as_slice()),
                )
            } else {
                (background, background)
            };
            write_segment(canvas, y, (0, b), span, left, cache.veil);
            write_segment(canvas, y, (right_band, w), span, right, cache.veil);
        }
    }
}
