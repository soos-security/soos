//! Start-up brand reveal driver (GitHub #709 PR 2, ADR 2026-12-07, `Docs/UI_MOTION.md` section 12,
//! architect spec `AI/architect_spec_brand_reveal.md` 2.2 and 2.4).
//!
//! The driver owns the pure [`soos_brand_reveal::Reveal`], the two white mask textures and the
//! flattened contours. `SoosApp::ui()` calls [`RevealDriver::begin_frame`] first (input stripping,
//! start or cancel once the motion preference resolves, advance) and [`RevealDriver::paint`]
//! after `render_tour` (overlay on `Order::Tooltip`). It is testable on a bare `egui::Context`
//! with synthetic input.
//!
//! TDD Red stub: signatures only; every body is a neutral, deliberately wrong placeholder so the
//! contract tests in `tests/reveal_tests.rs` fail on their assertions. Replaced in Phase 4.

use eframe::egui::emath::TSTransform;
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{self, Color32, Rect};
use soos_brand_reveal::Reveal;
pub use soos_brand_reveal::{RevealFrame, RevealPhase};

use crate::motion::MotionPrefs;

/// Splash colour of the light window theme (`Docs/UI_MOTION.md` 12.1 "Window only").
pub const SPLASH_LIGHT: Color32 = Color32::from_rgb(0x00, 0x47, 0xBB);

/// Hard cap of the overlay in visible wall-clock seconds (unclamped frame time, not summed while
/// paused): reaching it ends the reveal like a skip, so a slow renderer never keeps the overlay
/// up for `9.5 s × (frame time / MAX_STEP_S)` (auditor constraint C4).
pub const REVEAL_HARD_CAP_S: f32 = 0.0;

/// Longest time, seconds, the pointer button of a skip press is held back after the skip when
/// its release is lost (auditor constraint C6).
pub const SKIP_HOLD_MAX_S: f32 = 0.0;

/// Smallest side of a mask texture, physical pixels (auditor constraint C8).
pub const MASK_MIN_SIDE_PX: usize = 0;

/// Largest side of a mask texture, physical pixels, before the `max_texture_side` limit of the
/// renderer (auditor constraint C8).
pub const MASK_MAX_SIDE_PX: usize = 0;

/// What the overlay needs from the app layout of the current frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RevealLayout {
    /// Main card of the opening tab, or the status banner shown instead (step 13 glint, N3).
    pub glint_target: Option<Rect>,
}

/// Drives the reveal over egui frames.
#[derive(Debug, Default)]
pub struct RevealDriver {
    reveal: Reveal,
}

impl RevealDriver {
    /// A driver in `Waiting`: only the static splash cover until the preference resolves.
    pub fn new() -> Self {
        Self {
            reveal: Reveal::new(),
        }
    }

    /// First call of `SoosApp::ui()`: strips key, text and pointer-button events while the reveal
    /// is not finished (and until the button of a skip press is released), skips on a click, a
    /// tap or any key press, starts on resolved full motion, cancels on reduced motion, and
    /// advances by the frame time (paused while the window is minimised).
    pub fn begin_frame(&mut self, _ctx: &egui::Context, _prefs: MotionPrefs, _pending: bool) {}

    /// Paints the overlay after the app and the tour (`Order::Tooltip`), requests the next frame
    /// while not finished, and frees the mask textures once finished.
    pub fn paint(&mut self, _ctx: &egui::Context, _layout: &RevealLayout) {}

    /// Current phase.
    pub fn phase(&self) -> RevealPhase {
        RevealPhase::Running
    }

    /// Values of the current instant.
    pub fn frame(&self) -> RevealFrame {
        self.reveal.frame()
    }

    /// Value for `widgets::toggle_switch(.., reveal_knob)` of the header daemon switch: `Some(k)`
    /// while the reveal is not finished (0 = undetermined, no knob; 1 = real state), `None` once
    /// finished.
    pub fn switch_knob(&self) -> Option<f32> {
        None
    }
}

/// Step 12 transform of one card block (architect spec 2.2 "Step 12", auditor constraints C2 and
/// C3): `Some` only while `Running`, a uniform scale `depth_scale(block_settle(frame.t, d))`
/// about the window centre with `d = |block centre − window centre| / (BLOCK_DISTANCE_SCALE ·
/// window width)`; `None` in `Waiting` and `Finished`, or for a non-finite or non-positive
/// `window` or `block`.
pub fn block_transform(
    _phase: RevealPhase,
    _frame: &RevealFrame,
    _window: Rect,
    _block: Rect,
) -> Option<TSTransform> {
    Some(TSTransform::IDENTITY)
}

/// Applies `transform` to the shapes `start..end` of `layer` (auditor constraint C2): only when
/// `start <= end <= next_idx()` of that layer, read in the same `graphics_mut` call, every
/// component of `transform` is finite and its scale lies in `[depth_scale(0), 1]`; otherwise it
/// does nothing (never panics).
pub fn transform_block(
    _ctx: &egui::Context,
    _layer: egui::LayerId,
    _start: ShapeIdx,
    _end: ShapeIdx,
    _transform: TSTransform,
) {
}

/// Coverage mask (`width × height`, row-major, 0..=255) of the wordmark union contours
/// (`soos_brand_reveal::WORDMARK_CONTOURS`) stretched over the whole mask, the fill the overlay
/// uses (architect spec 2.1 "Fills").
pub fn wordmark_union_mask(width: usize, height: usize) -> Vec<u8> {
    vec![0; width.saturating_mul(height)]
}
