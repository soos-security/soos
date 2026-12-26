//! The steady lost-mode sign of the widget (GitHub #908, owner decision 4 of 2026-12-23):
//! a red frame around the whole surface and the line "Lost mode: password only" near the bottom,
//! with the owner's contact line under it when every character has a glyph in the widget's
//! bitmap font (otherwise the contact line is left out; the hyprlock and quickshell adapters show
//! it in full). It never flashes: it is painted once per full repaint and kept by every partial
//! one; it never drives the lights or the ring. Shown only while `soos-lockstatus` reports the
//! sign (lost mode armed and the sign turned on by the administrator; discreet by default).

use soos_lockstatus::lost_mode::{LostModeSignView, LOST_MODE_FRAME_RGB, LOST_MODE_SIGN_TEXT};

use crate::font::{glyph, GLYPH_H};
use crate::layout::{below_the_top, px_f32, Rect};
use crate::palette::Rgb;
use crate::raster::Canvas;

/// Colour of the frame and the text: `soos_lockstatus::lost_mode::LOST_MODE_FRAME_RGB`.
pub const LOST_FRAME: Rgb = Rgb(0xE0, 0x24, 0x24);

/// [`LOST_FRAME`] as `0xRRGGBB`, for the parity check with the shared constant.
#[must_use]
pub fn lost_frame_rgb() -> u32 {
    (u32::from(LOST_FRAME.0) << 16) | (u32::from(LOST_FRAME.1) << 8) | u32::from(LOST_FRAME.2)
}

/// Whether [`LOST_FRAME`] equals the shared constant of `soos-lockstatus`.
#[must_use]
pub fn lost_frame_matches_lockstatus() -> bool {
    lost_frame_rgb() == LOST_MODE_FRAME_RGB
}

/// Thinnest frame in pixels.
pub const MIN_FRAME_PX: u32 = 4;

/// The lines the widget shows for `view`: none when hidden; the fixed line, then the contact
/// line when it is non-empty and fully drawable.
#[must_use]
pub fn widget_lines(view: &LostModeSignView) -> Vec<String> {
    if !view.show {
        return Vec::new();
    }
    let mut lines = vec![LOST_MODE_SIGN_TEXT.to_owned()];
    if !view.contact.is_empty() && view.contact.chars().all(|c| glyph(c).is_some()) {
        lines.push(view.contact.clone());
    }
    lines
}

/// Frame thickness for a `width` × `height` surface.
#[must_use]
pub fn frame_px(width: u32, height: u32) -> u32 {
    (width.min(height) / 80).max(MIN_FRAME_PX)
}

/// The four frame bands (top, bottom, left, right), clipped to the surface.
#[must_use]
pub fn frame_rects(width: u32, height: u32) -> [Rect; 4] {
    let t = frame_px(width, height).min(width / 2).min(height / 2);
    [
        Rect {
            x: 0,
            y: 0,
            w: width,
            h: t,
        },
        Rect {
            x: 0,
            y: height.saturating_sub(t),
            w: width,
            h: t,
        },
        Rect {
            x: 0,
            y: 0,
            w: t,
            h: height,
        },
        Rect {
            x: width.saturating_sub(t),
            y: 0,
            w: t,
            h: height,
        },
    ]
}

/// Integer text scale for a surface of `height` pixels.
#[must_use]
pub fn text_scale(height: u32) -> u32 {
    (height / 270).clamp(2, 6)
}

/// The text block of `count` lines: full width inside the side bands, one frame width below
/// everything a design hangs at the top edge (GitHub #1008).
#[must_use]
pub fn text_rect(width: u32, height: u32, count: usize) -> Rect {
    let scale = text_scale(height);
    let line_px = (GLYPH_H + 3).saturating_mul(scale);
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    let frame = frame_px(width, height);
    let top = frame
        .saturating_mul(3)
        .max(below_the_top(width).saturating_add(frame))
        .min(height);
    Rect {
        x: frame.min(width),
        y: top,
        w: width.saturating_sub(frame.saturating_mul(2)),
        h: line_px
            .saturating_mul(count)
            .min(height.saturating_sub(top)),
    }
}

/// Every rectangle [`paint_lost_sign`] writes for `count` lines: the four bands and the text.
#[must_use]
pub fn sign_rects(width: u32, height: u32, count: usize) -> [Rect; 5] {
    let [a, b, c, d] = frame_rects(width, height);
    [a, b, c, d, text_rect(width, height, count)]
}

/// Paints the frame and `lines` (centred, near the top, inside [`text_rect`]) over the canvas.
/// No-op without lines.
pub fn paint_lost_sign(canvas: &mut Canvas<'_>, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let (width, height) = (canvas.width(), canvas.height());
    for band in frame_rects(width, height) {
        canvas.fill_rect(band, LOST_FRAME);
    }
    let block = text_rect(width, height, lines.len());
    let scale = text_scale(height);
    let line_px = (GLYPH_H + 3).saturating_mul(scale);
    let mut top = block.y;
    for line in lines {
        canvas.text(
            px_f32(width) / 2.0,
            px_f32(top),
            scale,
            line,
            LOST_FRAME,
            block,
        );
        top = top.saturating_add(line_px);
    }
}
