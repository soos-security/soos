//! CPU drawing into one ARGB8888 little-endian buffer (bytes `B, G, R, A`, alpha `0xFF`).
//!
//! Every primitive clips to the canvas and to a caller rectangle, draws nothing for non-finite or
//! non-positive geometry, and allocates nothing.

use crate::font::{self, GLYPH_GAP, GLYPH_H, GLYPH_W};
use crate::layout::{buffer_len, px_f32, to_px, Rect};
use crate::palette::{mix, Rgb};
use crate::shapes::Edge;

/// Rows of samples per pixel of a shape.
const SHAPE_ROWS: u32 = 4;
/// Edges crossed by one row at most (the wordmark crosses 16).
const MAX_CROSSINGS: usize = 32;
/// Stretches covered on the sampled rows of one pixel row at most.
const MAX_SPANS: usize = 64;
/// Upper bound of any coordinate accepted by a primitive (far outside any canvas).
const MAX_COORD: f32 = 1.0e6;

/// A borrowed drawing target of exactly `width` × `height` pixels.
#[derive(Debug)]
pub struct Canvas<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
}

impl<'a> Canvas<'a> {
    /// `None` unless `data` holds at least `buffer_len(width, height)` bytes.
    #[must_use]
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        let needed = buffer_len(width, height)?;
        (data.len() >= needed).then_some(Self {
            data,
            width,
            height,
        })
    }

    /// Canvas width.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Canvas height.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    fn bounds(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        }
    }

    fn offset(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = u64::from(y)
            .checked_mul(u64::from(self.width))?
            .checked_add(u64::from(x))?
            .checked_mul(4)?;
        usize::try_from(index).ok()
    }

    /// Colour of one pixel, `None` outside the canvas.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgb> {
        let at = self.offset(x, y)?;
        let px = self.data.get(at..at.checked_add(4)?)?;
        match px {
            [b, g, r, _] => Some(Rgb(*r, *g, *b)),
            _ => None,
        }
    }

    /// The bytes of the `count` pixels of row `y` starting at column `x` (`4 * count` bytes);
    /// `None` when the span is empty or leaves the canvas. Bounds-checked, used by the vignette
    /// row copies.
    pub(crate) fn row_span_mut(&mut self, x: u32, y: u32, count: u32) -> Option<&mut [u8]> {
        let last = x.checked_add(count)?.checked_sub(1)?;
        if last >= self.width {
            return None;
        }
        let start = self.offset(x, y)?;
        let len = usize::try_from(count).ok()?.checked_mul(4)?;
        self.data.get_mut(start..start.checked_add(len)?)
    }

    fn put(&mut self, x: u32, y: u32, color: Rgb) {
        let Some(at) = self.offset(x, y) else {
            return;
        };
        let Some(end) = at.checked_add(4) else {
            return;
        };
        if let Some(px) = self.data.get_mut(at..end) {
            px.copy_from_slice(&[color.2, color.1, color.0, 0xFF]);
        }
    }

    fn blend(&mut self, x: u32, y: u32, color: Rgb, coverage: f32) {
        // Also rejects NaN coverage.
        if coverage.is_nan() || coverage <= 0.0 {
            return;
        }
        if coverage >= 1.0 {
            self.put(x, y, color);
            return;
        }
        if let Some(old) = self.pixel(x, y) {
            self.put(x, y, mix(old, color, coverage));
        }
    }

    /// Fills `rect` (clipped to the canvas).
    pub fn fill_rect(&mut self, rect: Rect, color: Rgb) {
        let area = rect.intersect(&self.bounds());
        for y in area.y..area.bottom() {
            if let Some(row) = self.row_span_mut(area.x, y, area.w) {
                for px in row.as_chunks_mut::<4>().0 {
                    *px = [color.2, color.1, color.0, 0xFF];
                }
            }
        }
    }

    /// Fills a closed shape (nonzero winding) whose drawing is `drawn_width` units wide into
    /// `place`, `place.w` pixels wide, inside `clip`: four rows of samples per pixel, exact
    /// coverage along a row. Bad geometry draws nothing.
    pub fn shape(
        &mut self,
        edges: &[Edge],
        drawn_width: f32,
        place: Rect,
        color: Rgb,
        opacity: f32,
        clip: Rect,
    ) {
        let scale = px_f32(place.w) / drawn_width;
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let area = place.intersect(&clip).intersect(&self.bounds());
        let step = 1.0 / px_f32(SHAPE_ROWS);
        for y in area.y..area.bottom() {
            // Every stretch covered on the sampled rows of this pixel row.
            let mut spans = [(0.0_f32, 0.0_f32); MAX_SPANS];
            let mut count = 0_usize;
            for row in 0..SHAPE_ROWS {
                let at = (px_f32(y) - px_f32(place.y) + (px_f32(row) + 0.5) * step) / scale;
                count = covered(edges, at, &mut spans, count);
            }
            let spans = spans.get(..count).unwrap_or(&[]);
            for x in area.x..area.right() {
                let left = (px_f32(x) - px_f32(place.x)) / scale;
                let right = left + 1.0 / scale;
                let inside: f32 = spans
                    .iter()
                    .map(|(from, to)| (to.min(right) - from.max(left)).max(0.0))
                    .sum();
                self.blend(x, y, color, inside * scale * step * opacity);
            }
        }
    }

    /// Bitmap text centred on `cx` with its top at `top`, integer `scale`, inside `clip`.
    pub fn text(&mut self, cx: f32, top: f32, scale: u32, text: &str, color: Rgb, clip: Rect) {
        if !sane(cx) || !sane(top) || scale == 0 || text.is_empty() {
            return;
        }
        let width = px_f32(font::text_width(text, scale));
        let left = (cx - width / 2.0).round();
        let top = top.round();
        let area = clip.intersect(&self.bounds());
        let cell = px_f32(GLYPH_W.saturating_add(GLYPH_GAP).saturating_mul(scale));
        let dot = px_f32(scale);
        for (index, c) in text.chars().enumerate() {
            let Some(rows) = font::glyph(c) else {
                continue;
            };
            let origin = left + px_f32(u32::try_from(index).unwrap_or(u32::MAX)) * cell;
            for (row, bits) in (0..GLYPH_H).zip(rows) {
                for col in 0..GLYPH_W {
                    let shift = GLYPH_W.saturating_sub(1).saturating_sub(col);
                    let mask = 1u8.checked_shl(shift).unwrap_or(0);
                    if bits & mask == 0 {
                        continue;
                    }
                    let x = origin + px_f32(col) * dot;
                    let y = top + px_f32(row) * dot;
                    if x < 0.0 || y < 0.0 {
                        continue;
                    }
                    let block = Rect {
                        x: to_px(x),
                        y: to_px(y),
                        w: scale,
                        h: scale,
                    }
                    .intersect(&area);
                    self.fill_rect(block, color);
                }
            }
        }
    }
}

/// Finite and within `±MAX_COORD`.
fn sane(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAX_COORD
}

/// Adds the stretches of the row `at` inside the shape (nonzero winding) after the first `count`
/// of `spans`; returns the new count. More than fits is left out.
fn covered(edges: &[Edge], at: f32, spans: &mut [(f32, f32); MAX_SPANS], count: usize) -> usize {
    let mut crossings = [(0.0_f32, 0_i32); MAX_CROSSINGS];
    let mut found = 0_usize;
    for &[x0, y0, x1, y1] in edges {
        let turn = match (y0 <= at, y1 <= at) {
            (true, false) => 1,
            (false, true) => -1,
            _ => continue,
        };
        if let Some(slot) = crossings.get_mut(found) {
            *slot = (x0 + (at - y0) / (y1 - y0) * (x1 - x0), turn);
            found = found.saturating_add(1);
        }
    }
    let Some(crossings) = crossings.get_mut(..found) else {
        return count;
    };
    crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let (mut winding, mut from, mut count) = (0_i32, 0.0, count);
    for &(x, turn) in crossings.iter() {
        let before = winding;
        winding = winding.saturating_add(turn);
        if before == 0 {
            from = x;
        } else if winding == 0 {
            if let Some(slot) = spans.get_mut(count) {
                *slot = (from, x);
                count = count.saturating_add(1);
            }
        }
    }
    count
}
