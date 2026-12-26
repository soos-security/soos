//! Brand colours mirrored by name and value from `crates/gui/src/theme.rs` (ADR 2026-10-06
//! "soos Brand Direction", item 1) and the widget's colour roles. Flat colours only.

use soos_lock_eyes::design::Design;

/// One opaque sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// `theme::BLUE`.
pub const BLUE: Rgb = Rgb(0x00, 0x47, 0xBB);
/// `theme::PALE`.
pub const PALE: Rgb = Rgb(0xED, 0xF1, 0xFF);
/// `theme::INK`.
pub const INK: Rgb = Rgb(0x10, 0x18, 0x20);
/// `theme::PINK`.
pub const PINK: Rgb = Rgb(0xE5, 0x9B, 0xDC);
/// `theme::WARN_BORDER`.
pub const WARN_BORDER: Rgb = Rgb(0xF5, 0xB5, 0x47);
/// `theme::DANGER_TEXT`.
pub const DANGER_TEXT: Rgb = Rgb(0x8A, 0x14, 0x26);

/// Surface background without a design, and the bands of the curtain.
pub const BACKGROUND: Rgb = BLUE;
/// Surface background behind the banner: its blue island must be visible.
pub const BANNER_BACKGROUND: Rgb = INK;
/// Label text.
pub const LABEL: Rgb = PALE;
/// The remote camera view line (GitHub #763): the warning colour, never used by an
/// idle or scanning design.
pub const REMOTE_VIEW: Rgb = WARN_BORDER;

/// What lies behind `design`.
#[must_use]
pub fn ground(design: Design) -> Rgb {
    if design == Design::Banner {
        BANNER_BACKGROUND
    } else {
        BACKGROUND
    }
}

/// Linear mix `a·(1 − t) + b·t` per channel, rounded; `t` clamped to `[0, 1]`, non-finite = 0.
#[must_use]
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let channel = |x: u8, y: u8| -> u8 {
        let value = (f32::from(x) * (1.0 - t) + f32::from(y) * t).round();
        to_u8(value)
    };
    Rgb(channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
}

/// Saturating conversion of a finite channel value (`NaN` → 0).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to [0, 255] first; `as` saturates and maps NaN to 0"
)]
pub(crate) fn to_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}
