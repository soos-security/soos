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

use eframe::egui::{self, Color32, Rect};
use soos_brand_reveal::Reveal;
pub use soos_brand_reveal::{RevealFrame, RevealPhase};

use crate::motion::MotionPrefs;

/// Splash colour of the light window theme (`Docs/UI_MOTION.md` 12.1 "Window only").
pub const SPLASH_LIGHT: Color32 = Color32::from_rgb(0x00, 0x47, 0xBB);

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

/// Coverage mask (`width × height`, row-major, 0..=255) of the wordmark union contours
/// (`soos_brand_reveal::WORDMARK_CONTOURS`) stretched over the whole mask, the fill the overlay
/// uses (architect spec 2.1 "Fills").
pub fn wordmark_union_mask(width: usize, height: usize) -> Vec<u8> {
    vec![0; width.saturating_mul(height)]
}
