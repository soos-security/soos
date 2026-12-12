//! Intruder alarm signal for the lock-screen adapters (GitHub #743 part 4): the reader rule of
//! `soos_intruder::alarm_signal`, the vignette geometry shared by soos-lock-widget and the
//! hyprlock SVG frames, and the hyprlock blink phase. Reads one file; never writes.
//!
//! The read goes through [`soos_intruder::alarm_signal::read_alarm_signal`] (one bounded
//! `O_NOFOLLOW | O_NONBLOCK` open of a file of at most 256 bytes) and the live rule is
//! [`soos_intruder::alarm_signal::AlarmSignal::is_live`]: this module copies neither.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use soos_intruder::alarm_signal::read_alarm_signal;

use crate::shared::runtime_dir_is_private;

pub use soos_intruder::alarm_signal::ALARM_SIGNAL_FILE_NAME;
pub use soos_intruder::strobe::steps as strobe_steps;

// The constant lines below keep exactly these shapes: `tests/invariants` reads them as text.
pub const VIGNETTE_BAND_FRACTION: f32 = 0.18;
pub const VIGNETTE_EDGE_ALPHA: f32 = 0.85;
pub const VIGNETTE_RGB: (u8, u8, u8) = (255, 0, 0);
/// Re-read period of the signal file in `--watch --alarm` and in soos-lock-widget.
pub const ALARM_WATCH_POLL_MS: u64 = 500;
/// hyprlock blink: on during the first half of every period (0.5 Hz).
pub const HYPRLOCK_BLINK_PERIOD_MS: u64 = 2000;
/// Documented upper bound of one `--alarm-frame` run (it blocks hyprlock's main loop).
pub const ALARM_FRAME_EXIT_BUDGET_MS: u64 = 50;
/// Largest side of a generated SVG frame (the widget's `MAX_SURFACE_DIM`).
pub const MAX_FRAME_DIM: u32 = 8192;
/// Longest `--on-path` / `--off-path`.
pub const MAX_FRAME_PATH_BYTES: usize = 1024;
/// Upper bound of one generated SVG document, newline included.
pub const MAX_ALARM_SVG_BYTES: usize = 2048;

const _: () = assert!(HYPRLOCK_BLINK_PERIOD_MS >= 1000); // never faster than 1 Hz (WCAG 2.3.1)

/// Wall clock in unix ms; `None` before the epoch or on overflow.
#[must_use]
pub fn unix_now_ms() -> Option<u64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// Whether the intruder alarm wants the lights to flash now: `runtime_dir_is_private`, then
/// `read_alarm_signal`, then `is_live(now)`. `false` when `now_unix_ms` is `None`, the
/// directory is absent or not private, or on any read or parse error (fail-off).
#[must_use]
pub fn alarm_live(runtime_dir: Option<&Path>, uid: u32, now_unix_ms: Option<u64>) -> bool {
    if !runtime_dir_is_private(runtime_dir, uid) {
        return false;
    }
    let (Some(dir), Some(now)) = (runtime_dir, now_unix_ms) else {
        return false;
    };
    read_alarm_signal(dir, uid).is_some_and(|signal| signal.is_live(now))
}

/// Band depth in pixels: `round(min(width, height) * VIGNETTE_BAND_FRACTION)`; 0 when either
/// side is 0. Clamped to `min(width, height) / 2` (defensive, never binding).
///
/// Integer form `(min * 18 + 50) / 100`: equal to `round(min * 0.18)` because the exact
/// product is a multiple of 0.02, so it is never within rounding error of a half.
#[must_use]
pub fn vignette_band_px(width: u32, height: u32) -> u32 {
    let min = u64::from(width.min(height));
    let band = min
        .checked_mul(18)
        .and_then(|scaled| scaled.checked_add(50))
        .and_then(|scaled| scaled.checked_div(100))
        .unwrap_or(0);
    let half = min.checked_div(2).unwrap_or(0);
    u32::try_from(band.min(half)).unwrap_or(0)
}

/// Edge alpha at `depth_px` pixels from the edge, sampled at the pixel centre:
/// `VIGNETTE_EDGE_ALPHA * (1 - (depth_px + 0.5) / band_px)` for `depth_px < band_px`, else
/// exactly 0. Always finite, in `[0, VIGNETTE_EDGE_ALPHA]`, non-increasing in `depth_px`.
#[must_use]
pub fn vignette_alpha(depth_px: u32, band_px: u32) -> f32 {
    if band_px == 0 || depth_px >= band_px {
        return 0.0;
    }
    // `depth < band <= u32::MAX`: in f64 the ratio is exact enough that `1 - ratio > 0`.
    let ratio = (f64::from(depth_px) + 0.5) / f64::from(band_px);
    let alpha = f64::from(VIGNETTE_EDGE_ALPHA) * (1.0 - ratio);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "alpha is in (0, 0.85]: narrowing to f32 only rounds, and the clamp bounds it"
    )]
    let narrowed = alpha as f32;
    if narrowed.is_finite() {
        narrowed.clamp(0.0, VIGNETTE_EDGE_ALPHA)
    } else {
        0.0
    }
}

/// The hyprlock frame: `live && now_unix_ms % HYPRLOCK_BLINK_PERIOD_MS < HYPRLOCK_BLINK_PERIOD_MS / 2`.
#[must_use]
pub fn hyprlock_frame_on(live: bool, now_unix_ms: u64) -> bool {
    let half = HYPRLOCK_BLINK_PERIOD_MS.checked_div(2).unwrap_or(0);
    live && now_unix_ms
        .checked_rem(HYPRLOCK_BLINK_PERIOD_MS)
        .is_some_and(|phase| phase < half)
}

/// Longest accepted `WxH` text (`8192x8192`).
const MAX_FRAME_SIZE_TEXT_BYTES: usize = 9;

/// One side of `WxH`: ASCII digits, no leading zero, in `1..=MAX_FRAME_DIM`.
fn parse_frame_side(text: &str) -> Option<u32> {
    let first = *text.as_bytes().first()?;
    if first == b'0' || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let side = text.parse::<u32>().ok()?;
    (1..=MAX_FRAME_DIM).contains(&side).then_some(side)
}

/// Parses `WxH` (ASCII digits, no sign, no leading zero, lowercase `x`, each side in
/// `1..=MAX_FRAME_DIM`, at most 9 bytes). `None` otherwise.
#[must_use]
pub fn parse_frame_size(text: &str) -> Option<(u32, u32)> {
    if text.len() > MAX_FRAME_SIZE_TEXT_BYTES {
        return None;
    }
    let (width, height) = text.split_once('x')?;
    Some((parse_frame_side(width)?, parse_frame_side(height)?))
}

/// The `#rrggbb` text of [`VIGNETTE_RGB`].
fn vignette_colour() -> String {
    let (r, g, b) = VIGNETTE_RGB;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The SVG frame of `width` × `height` (spec §4.4.2): the four gradient bands when `on`, an
/// empty transparent document when off. `None` outside `1..=MAX_FRAME_DIM`. Deterministic
/// bytes, one line per element, no trailing newline (the CLI adds it).
#[must_use]
pub fn alarm_svg(on: bool, width: u32, height: u32) -> Option<String> {
    let range = 1..=MAX_FRAME_DIM;
    if !range.contains(&width) || !range.contains(&height) {
        return None;
    }
    let (w, h) = (width, height);
    let open = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\""
    );
    if !on {
        return Some(format!("{open}/>"));
    }
    let b = vignette_band_px(w, h);
    let bottom = h.checked_sub(b)?;
    let right = w.checked_sub(b)?;
    let colour = vignette_colour();
    // `VIGNETTE_EDGE_ALPHA` printed with the shortest round-trip text (`0.85`).
    let alpha = VIGNETTE_EDGE_ALPHA;
    let stops = format!(
        "<stop offset=\"0\" stop-color=\"{colour}\" stop-opacity=\"{alpha}\"/><stop offset=\"1\" stop-color=\"{colour}\" stop-opacity=\"0\"/>"
    );
    let mut doc = String::with_capacity(MAX_ALARM_SVG_BYTES);
    let _infallible = write!(
        doc,
        "{open}>\n<defs>\n\
<linearGradient id=\"t\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">{stops}</linearGradient>\n\
<linearGradient id=\"b\" x1=\"0\" y1=\"1\" x2=\"0\" y2=\"0\">{stops}</linearGradient>\n\
<linearGradient id=\"l\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">{stops}</linearGradient>\n\
<linearGradient id=\"r\" x1=\"1\" y1=\"0\" x2=\"0\" y2=\"0\">{stops}</linearGradient>\n\
</defs>\n\
<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{b}\" fill=\"url(#t)\"/>\n\
<rect x=\"0\" y=\"{bottom}\" width=\"{w}\" height=\"{b}\" fill=\"url(#b)\"/>\n\
<rect x=\"0\" y=\"0\" width=\"{b}\" height=\"{h}\" fill=\"url(#l)\"/>\n\
<rect x=\"{right}\" y=\"0\" width=\"{b}\" height=\"{h}\" fill=\"url(#r)\"/>\n\
</svg>"
    );
    Some(doc)
}

/// Position in the step table (`strobe_steps(reduced)`) of a strobe that started at
/// `origin_ms` (monotonic ms of the caller's clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrobeCursor {
    origin_ms: u64,
    reduced: bool,
}

/// One step of the strobe at a given time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrobeStep {
    /// The light is on.
    pub on: bool,
    /// Absolute monotonic ms of the next edge: `> now_ms`, except at saturation, where it is
    /// `u64::MAX` (`>= now_ms`).
    pub next_edge_ms: u64,
}

/// The step of an empty or overflowing table: off, no edge before the end of time.
const NO_STEP: StrobeStep = StrobeStep {
    on: false,
    next_edge_ms: u64::MAX,
};

impl StrobeCursor {
    /// A cursor whose strobe started at `origin_ms`.
    #[must_use]
    pub fn new(origin_ms: u64, reduced: bool) -> Self {
        Self { origin_ms, reduced }
    }

    /// The step that contains `now_ms` (a `now_ms` before the origin reads as the origin).
    /// For the full table, `on` equals `soos_intruder::strobe_on` of the elapsed time.
    #[must_use]
    pub fn at(&self, now_ms: u64) -> StrobeStep {
        let table = strobe_steps(self.reduced);
        let Some(period) = table
            .iter()
            .try_fold(0_u64, |sum, &(_, ms)| sum.checked_add(ms))
            .filter(|period| *period > 0)
        else {
            return NO_STEP;
        };
        let now = now_ms.max(self.origin_ms);
        let Some(elapsed) = now.saturating_sub(self.origin_ms).checked_rem(period) else {
            return NO_STEP;
        };
        let mut step_end = 0_u64;
        for &(on, ms) in table {
            // The sum of the table fits (checked above), so this never saturates.
            step_end = step_end.saturating_add(ms);
            if elapsed < step_end {
                return StrobeStep {
                    on,
                    next_edge_ms: now.saturating_add(step_end.saturating_sub(elapsed)),
                };
            }
        }
        NO_STEP
    }
}
