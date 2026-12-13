//! Intruder alarm vignette of the widget (GitHub #743 part 4, spec §4.3.3): the pure strobe
//! state fed by the alarm read timer, and the precomputed red edge vignette painted over the
//! background by row copies only.
//!
//! TDD Red stub (PR 4b): the signatures of the spec with wrong values; the implementation lands
//! in the developer phase.

use soos_lockstatus::alarm::StrobeCursor;

use crate::layout::Rect;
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
        let _ = (live, now_ms, self.live, self.cursor, self.reduced);
        false
    }

    /// On iff live and the cursor's step at `now_ms` is on.
    #[must_use]
    pub fn on(&self, now_ms: u64) -> bool {
        let _ = now_ms;
        false
    }

    /// The next edge while live, `None` otherwise.
    #[must_use]
    pub fn next_edge_ms(&self, now_ms: u64) -> Option<u64> {
        let _ = now_ms;
        None
    }
}

/// Colours of the vignette over `BACKGROUND` for one surface size, built once per size.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteCache {
    width: u32,
    height: u32,
    band: u32,
    /// `band` ARGB pixels: column colour at depth d of the side bands (also the row colour of
    /// the top and bottom bands outside the corners).
    edge: Vec<[u8; 4]>,
    /// `band × band` ARGB pixels: the corner tile, row = depth from the horizontal edge,
    /// column = depth from the vertical edge; the other three corners are its mirror images.
    corner: Vec<[u8; 4]>,
}

impl VignetteCache {
    /// `None` when either side is 0, the band is 0, or the size is over the layout budgets.
    #[must_use]
    pub fn for_size(width: u32, height: u32) -> Option<Self> {
        let _ = (width, height);
        None
    }

    /// Exactly `4 * (band + band * band)` bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        let _ = (
            self.width,
            self.height,
            self.band,
            self.edge.len(),
            self.corner.len(),
        );
        0
    }

    /// The four band rectangles (top, bottom, left, right; the side bands exclude the corners),
    /// the damage of a vignette edge.
    #[must_use]
    pub fn band_rects(&self) -> [Rect; 4] {
        [Rect::default(); 4]
    }
}

/// Writes the vignette (`on`) or the plain background (`!on`) into the band pixels inside
/// `clip`. Row copies and fills only (`copy_from_slice`), no float maths per pixel; nothing
/// outside `clip` or the bands is written. A cache of another size writes nothing.
pub fn paint_vignette(canvas: &mut Canvas<'_>, cache: &VignetteCache, on: bool, clip: Rect) {
    let _ = (canvas, cache, on, clip);
}
