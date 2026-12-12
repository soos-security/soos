# Architect Spec — Presence Attention Window Calibration (GitHub #686)

- **Branch**: `feat/attention-calibration` — **Walkthrough**: 394 — **Matrix**: PACAL1–PACAL16
- **ADR**: 2026-12-12 "Presence Attention Window Calibration Helper"

## 1. Goal

The attention gate of #686 level 1 (`[presence] attention = "head"`) ships one global window
(`|yaw| <= 20`, pitch `-15..=30`). The issue asks that "enrollment or `soos-gui` records the owner's
normal yaw/pitch while looking at the screen and suggests the window". This slice adds that step.

## 2. Types

`crates/policy/src/attention_calibration.rs` (pure, std only):

```rust
pub const MIN_ATTENTION_CALIBRATION_SAMPLES: usize = 5;
pub const MAX_ATTENTION_CALIBRATION_SAMPLES: usize = 120;
pub const ATTENTION_CALIBRATION_BASE_MARGIN_DEG: f32 = 10.0;
pub const ATTENTION_CALIBRATION_SPREAD_FACTOR: f32 = 2.0;
pub const MAX_ATTENTION_CALIBRATION_SPREAD_DEG: f32 = 8.0;

pub enum AttentionCalibrationError {
    TooFewSamples { samples: usize }, TooManySamples, NonFinitePose,
    TooMuchSpread, NotFacingTheScreen,
}
pub struct AttentionCalibration { pub window: AttentionConfig, pub samples: usize }
pub fn suggest_attention_window(&[AttentionPose]) -> Result<AttentionCalibration, AttentionCalibrationError>;
```

`crates/enrollment-cli/src/attention_calibration.rs`: `DEFAULT_ATTENTION_CALIBRATION_FRAMES = 30`,
`AttentionWindowCalibration { suggestion, evaluated_frames }`, `frame_head_pose`,
`format_attention_window_toml`, `format_attention_calibration_json`.
`EnrollmentService::calibrate_attention(&CalibrateAttentionArgs)`; `PresenceSubcommand::CalibrateAttention`;
`EnrollmentCliError::AttentionCalibration(AttentionCalibrationError)` (too few samples maps to the
existing `CalibrationInsufficientFrames`).

## 3. Rule

Lower median per axis; MAD per axis (> 8 refused); margin `10 + 2 * MAD`; yaw bound
`ceil(|median| + margin)`, pitch `floor(median - margin)..=ceil(median + margin)`; clamp to
`5..=45` / `-60..=60` by integer search; median outside the clamped window refused; final check
through `AttentionConfig::new` with the default dwell.

## 4. Invariants

- No panic (`get`, `total_cmp`, no casts); bounded input (120 samples; CLI 60 frames).
- No per-frame pose, median or frame leaves the helper; only the window and counts are printed.
- Never writes `daemon.toml`; same camera rule as `enroll` (daemon stopped).
- Gate, defaults (off), bounds, daemon and PAM unchanged.

## 5. Out of scope

`soos-gui` step, per-user window, calibrated dwell, eye gaze (level 2), hardware measurement.
