//! Surface geometry and memory bounds.

use soos_lock_eyes::design::Design;
use soos_lockstatus::format::REMOTE_VIEW_TEXT;

use crate::font::{text_width, GLYPH_H};
use crate::scene::drawn;
use crate::shapes::{ISLAND_HEIGHT, ISLAND_WIDTH};

/// Layer surfaces created at most (one per output).
pub const MAX_OUTPUTS: usize = 8;
/// Largest buffer side in pixels.
pub const MAX_SURFACE_DIM: u32 = 8192;
/// Largest buffer of one surface in pixels (an 8K output fits; 128 MiB per buffer).
pub const MAX_SURFACE_PIXELS: u64 = 33_554_432;
/// Largest sum of surface pixels across outputs.
pub const MAX_TOTAL_PIXELS: u64 = 67_108_864;
/// Buffers per surface at most: one is allocated when the surface is configured, a second only
/// while the compositor still holds every allocated one (see [`needs_extra_buffer`]).
pub const MAX_BUFFERS_PER_SURFACE: usize = 2;
/// Former name of [`MAX_BUFFERS_PER_SURFACE`], kept for the LKA9 contract: the upper bound, not the
/// number of buffers allocated up front.
pub const BUFFERS_PER_SURFACE: usize = MAX_BUFFERS_PER_SURFACE;
/// Alignment of a buffer slot in a shared-memory pool (smithay-client-toolkit's
/// `SlotPool::new_slot` rounds every slot up to 64 bytes).
pub const SHM_SLOT_ALIGN: usize = 64;

/// Smallest integer label scale.
const MIN_LABEL_SCALE: u32 = 2;
/// Largest integer label scale.
const MAX_LABEL_SCALE: u32 = 9;

/// Width of the screen every size is drawn for.
const DRAWN_WIDTH: f32 = 2560.0;
/// Centre of the words of the curtain, as a share of the height.
const CURTAIN_WORD_Y: f32 = 0.69;
/// Centre of the words and of the logo of the banner, in units of the drawing.
const BANNER_WORD_Y: f32 = 46.0;
/// Centre of the logo of the banner, in units of the drawing.
const LOGO_Y: f32 = 47.0;
/// Width of a stroke of the logo, in units of the drawing.
const LOGO_STROKE: f32 = 10.0;
/// Left edge, top, length and thickness of the line of the banner, in units of the drawing.
const LINE: [f32; 4] = [200.0, 75.0, 353.0, 6.0];
/// Top of the remote camera view line when nothing hangs above it.
const NOTICE_TOP_PX: u32 = 48;
/// Space between the island and the remote camera view line.
const NOTICE_GAP_PX: u32 = 10;
/// Border of the remote camera view line.
pub const NOTICE_BORDER_PX: u32 = 2;

/// Integer pixel rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

impl Rect {
    /// Whether `(x, y)` lies inside.
    #[must_use]
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x
            && y >= self.y
            && x.saturating_sub(self.x) < self.w
            && y.saturating_sub(self.y) < self.h
    }

    /// Exclusive right edge (saturating).
    #[must_use]
    pub fn right(&self) -> u32 {
        self.x.saturating_add(self.w)
    }

    /// Exclusive bottom edge (saturating).
    #[must_use]
    pub fn bottom(&self) -> u32 {
        self.y.saturating_add(self.h)
    }

    /// Intersection with `other` (empty when disjoint).
    #[must_use]
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect {
            x,
            y,
            w: right.saturating_sub(x),
            h: bottom.saturating_sub(y),
        }
    }
}

/// Bytes of one ARGB8888 buffer of `width` × `height`; `None` when zero, above
/// [`MAX_SURFACE_DIM`] or [`MAX_SURFACE_PIXELS`], or overflowing.
#[must_use]
pub fn buffer_len(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || width > MAX_SURFACE_DIM || height > MAX_SURFACE_DIM {
        return None;
    }
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels > MAX_SURFACE_PIXELS {
        return None;
    }
    usize::try_from(pixels.checked_mul(4)?).ok()
}

/// Bytes of the shared-memory pool holding one buffer of `width` × `height`: [`buffer_len`]
/// rounded up to [`SHM_SLOT_ALIGN`] (a pool of exactly this size takes the buffer without
/// growing); `None` when `buffer_len` is `None` or on overflow.
#[must_use]
pub fn slot_len(width: u32, height: u32) -> Option<usize> {
    buffer_len(width, height)?.checked_next_multiple_of(SHM_SLOT_ALIGN)
}

/// Shared-memory bytes of one surface holding `buffers` buffers of `width` × `height`; `None`
/// when `buffers` is 0 or above [`MAX_BUFFERS_PER_SURFACE`], or when [`slot_len`] is `None`.
#[must_use]
pub fn surface_shm_bytes(width: u32, height: u32, buffers: usize) -> Option<usize> {
    if buffers == 0 || buffers > MAX_BUFFERS_PER_SURFACE {
        return None;
    }
    slot_len(width, height)?.checked_mul(buffers)
}

/// Allocation policy of a surface holding `allocated` buffers: one more is allowed only when
/// none is free (`any_free` is false: the compositor still holds every allocated buffer) and
/// fewer than [`MAX_BUFFERS_PER_SURFACE`] exist.
#[must_use]
pub const fn needs_extra_buffer(allocated: usize, any_free: bool) -> bool {
    !any_free && allocated < MAX_BUFFERS_PER_SURFACE
}

/// Saturating float-to-pixel conversion (`NaN` and negatives → 0).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`as` saturates to [0, u32::MAX] and maps NaN to 0: the documented semantics"
)]
pub(crate) fn to_px(value: f32) -> u32 {
    value as u32
}

/// Exact conversion of a pixel count to `f32` (every count used here is below 2^24).
#[allow(
    clippy::cast_precision_loss,
    reason = "surface sizes are at most MAX_SURFACE_DIM (8192) and label widths far below 2^24"
)]
pub(crate) fn px_f32(value: u32) -> f32 {
    value as f32
}

/// Widget geometry of one surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Surface width.
    pub width: u32,
    /// Surface height.
    pub height: u32,
    /// What is drawn: the curtain, the banner or nothing (never the eyes, see
    /// [`crate::scene::drawn`]).
    pub design: Design,
    /// Pixels per unit of the drawing, in `[0.5, 2]`.
    pub k: f32,
    /// Centre of everything drawn.
    pub cx: f32,
    /// Integer scale of the words of the state.
    pub word_scale: u32,
    /// Top of the words of the state.
    pub word_top: f32,
    /// The island of the banner.
    pub island: Rect,
    /// The logo of the banner; its height is four strokes, so every straight edge is sharp.
    pub logo: Rect,
    /// The line of the banner.
    pub line: Rect,
    /// The remote camera view line (GitHub #763), border included.
    pub notice: Rect,
    /// Everything the widget may repaint: the whole surface for the curtain, else the smallest box
    /// around the island and the remote camera view line.
    pub widget: Rect,
}

/// Pixels per unit of the drawing.
fn unit(width: u32) -> f32 {
    (px_f32(width) / DRAWN_WIDTH).clamp(0.5, 2.0)
}

/// Integer scale of the bitmap font for capitals about 0.72 `size` high.
fn font_scale(size: f32) -> u32 {
    to_px((size * 0.72 / px_f32(GLYPH_H)).round()).clamp(MIN_LABEL_SCALE, MAX_LABEL_SCALE)
}

fn island_height(width: u32) -> u32 {
    to_px((ISLAND_HEIGHT * unit(width)).round())
}

fn notice_height(width: u32) -> u32 {
    let scale = font_scale(20.0 * unit(width));
    GLYPH_H
        .saturating_mul(scale)
        .saturating_add(scale.saturating_mul(4))
        .saturating_add(2 * NOTICE_BORDER_PX)
}

/// First row below everything any design hangs at the top edge.
#[must_use]
pub fn below_the_top(width: u32) -> u32 {
    island_height(width)
        .saturating_add(NOTICE_GAP_PX)
        .max(NOTICE_TOP_PX)
        .saturating_add(notice_height(width))
}

impl Layout {
    /// Geometry of `design` on a `width` × `height` surface; `None` when either is zero.
    #[must_use]
    pub fn for_surface(width: u32, height: u32, design: Design) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let design = drawn(design);
        let all = Rect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        };
        let k = unit(width);
        let cx = px_f32(width) / 2.0;
        // Centred on the surface and never wider; the right half is the mirror of the left one.
        let centred = |w: u32, y: u32, h: u32| {
            let x = width.saturating_sub(w) / 2;
            let y = y.min(height);
            Rect { x, y, w, h }.intersect(&all)
        };
        let scaled = |value: f32| to_px((value * k).round());
        let island = centred(scaled(ISLAND_WIDTH), 0, island_height(width));
        let stroke = scaled(LOGO_STROKE).max(1);
        let logo = centred(
            stroke.saturating_mul(32),
            scaled(LOGO_Y).saturating_sub(stroke.saturating_mul(2)),
            stroke.saturating_mul(4),
        );
        let line = Rect {
            x: island.x.saturating_add(scaled(LINE[0])),
            y: scaled(LINE[1]),
            w: scaled(LINE[2]),
            h: scaled(LINE[3]).max(2),
        }
        .intersect(&all);
        let (word_scale, word_y) = if design == Design::Curtain {
            (font_scale(45.0 * k), px_f32(height) * CURTAIN_WORD_Y)
        } else {
            (font_scale(35.0 * k), BANNER_WORD_Y * k)
        };
        let word_top = (word_y - px_f32(GLYPH_H.saturating_mul(word_scale)) / 2.0).max(0.0);
        let notice_scale = Self::notice_scale(width);
        let notice = centred(
            text_width(REMOTE_VIEW_TEXT, notice_scale)
                .saturating_add(notice_scale.saturating_mul(8))
                .saturating_add(2 * NOTICE_BORDER_PX),
            if design == Design::Banner {
                island.h.saturating_add(NOTICE_GAP_PX)
            } else {
                NOTICE_TOP_PX
            },
            notice_height(width),
        );
        let widget = match design {
            Design::Curtain => all,
            Design::Banner => Rect {
                x: island.x.min(notice.x),
                y: 0,
                w: island.w.max(notice.w),
                h: notice.bottom().max(island.h).min(height),
            },
            _ => notice,
        };
        Some(Self {
            width,
            height,
            design,
            k,
            cx,
            word_scale,
            word_top,
            island,
            logo,
            line,
            notice,
            widget,
        })
    }

    /// Integer scale of the words of the remote camera view line.
    #[must_use]
    pub fn notice_scale(width: u32) -> u32 {
        font_scale(20.0 * unit(width))
    }
}
