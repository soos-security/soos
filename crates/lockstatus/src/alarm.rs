//! Intruder alarm signal for the lock-screen adapters (GitHub #743 part 4): the reader rule of
//! `soos_intruder::alarm_signal`, the vignette geometry shared by soos-lock-widget and the
//! hyprlock SVG frames, and the hyprlock blink phase. Reads one file; never writes.
//!
//! TDD Red phase: the declarations follow the architect spec
//! (`AI/architect_spec_intruder_alarm.md` §4.2.2); the bodies are deliberately incomplete so the
//! contract tests fail on their assertions until the developer phase.

use std::path::Path;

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
    None
}

/// Whether the intruder alarm wants the lights to flash now: `runtime_dir_is_private`, then
/// `read_alarm_signal`, then `is_live(now)`. `false` on any error (fail-off).
#[must_use]
pub fn alarm_live(runtime_dir: Option<&Path>, uid: u32, now_unix_ms: Option<u64>) -> bool {
    let _unused = (runtime_dir, uid, now_unix_ms);
    false
}

/// Band depth in pixels: `round(min(width, height) * VIGNETTE_BAND_FRACTION)`; 0 when either
/// side is 0. Clamped to `min(width, height) / 2` (defensive, never binding).
#[must_use]
pub fn vignette_band_px(width: u32, height: u32) -> u32 {
    let _unused = (width, height);
    0
}

/// Edge alpha at `depth_px` pixels from the edge, sampled at the pixel centre.
#[must_use]
pub fn vignette_alpha(depth_px: u32, band_px: u32) -> f32 {
    let _unused = (depth_px, band_px);
    -1.0
}

/// The hyprlock frame: `live && now_unix_ms % HYPRLOCK_BLINK_PERIOD_MS < HYPRLOCK_BLINK_PERIOD_MS / 2`.
#[must_use]
pub fn hyprlock_frame_on(live: bool, now_unix_ms: u64) -> bool {
    let _unused = (live, now_unix_ms);
    false
}

/// Parses `WxH` (ASCII digits, no sign, no leading zero, lowercase `x`, each side in
/// `1..=MAX_FRAME_DIM`, at most 9 bytes). `None` otherwise.
#[must_use]
pub fn parse_frame_size(text: &str) -> Option<(u32, u32)> {
    let _unused = text;
    None
}

/// The SVG frame of `width` × `height`: the four gradient bands when `on`, an empty transparent
/// document when off. `None` outside `1..=MAX_FRAME_DIM`.
#[must_use]
pub fn alarm_svg(on: bool, width: u32, height: u32) -> Option<String> {
    let _unused = (on, width, height);
    None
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

impl StrobeCursor {
    /// A cursor whose strobe started at `origin_ms`.
    #[must_use]
    pub fn new(origin_ms: u64, reduced: bool) -> Self {
        Self { origin_ms, reduced }
    }

    /// The step that contains `now_ms` (a `now_ms` before the origin reads as the origin).
    #[must_use]
    pub fn at(&self, now_ms: u64) -> StrobeStep {
        let _unused = (self.origin_ms, self.reduced, now_ms);
        StrobeStep {
            on: false,
            next_edge_ms: 0,
        }
    }
}
