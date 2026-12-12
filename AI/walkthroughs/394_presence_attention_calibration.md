# Walkthrough 394 — Calibrating the presence attention window

- **Date**: 2026-12-12
- **Issue**: GitHub #686 (calibration step of level 1) — **Branch**: `feat/attention-calibration`
- **Matrix criteria**: PACAL1–PACAL16 (PACAL16 pending, hardware only)
- **ADR**: 2026-12-12 "Presence Attention Window Calibration Helper"
- **Spec**: `AI/architect_spec_attention_calibration.md`

## 1. Context

Level 1 of #686 (walkthrough 354) added the opt-in attention gate: with
`[presence] attention = "head"`, presence unlock waits until the owner's head faces the screen
(`|yaw| <= attention_max_yaw_deg`, pitch within `attention_min_pitch_deg..=attention_max_pitch_deg`)
for the dwell time. The window is one global default (`20`, `-15..=30`), but cameras sit at
different heights and angles. The issue asks for a step that records the owner's normal pose while
they look at the screen and suggests the window. This walkthrough adds it.

## 2. Decisions

The owner has not answered the issue's questions; the choices take the safest option and are
recorded in the ADR:

1. **Pure logic in `soos-policy`**, next to `AttentionTracker`, so it builds and tests fast and its
   output goes straight through `AttentionConfig::new`.
2. **`soos-enroll presence calibrate-attention`**, next to `calibrate-distance` (#766): the
   enrollment CLI already has root, the camera and the detector. The daemon must be stopped, like
   `enroll`.
3. **Suggest, never write**: the command prints the `[presence]` lines; the owner pastes them.
4. **Printing the window is fine, the samples are not**: the owner reads the suggested bounds on
   purpose; no per-frame pose, median or frame is printed, logged or stored. The daemon rule of
   PATN10 (never log a pose) is unchanged.
5. **The gate stays off by default**; the owner can make it the default once measured.

## 3. Change

- `crates/policy/src/attention_calibration.rs` (new): `suggest_attention_window` (lower median
  centre, MAD spread refused above 8 degrees, margin 10 + 2 x MAD, outward integer rounding and
  clamping without casts, `NotFacingTheScreen` when the median falls outside the clamped window),
  `AttentionCalibration`, `AttentionCalibrationError` (value-free `Display`), constants; exported
  from `crates/policy/src/lib.rs`.
- `crates/enrollment-cli/src/attention_calibration.rs` (new): `frame_head_pose` (one confident
  face with keypoints → `soos_vision::estimate_head_pose`), `AttentionWindowCalibration`, the TOML
  and JSON formatters, `DEFAULT_ATTENTION_CALIBRATION_FRAMES` (30).
- `crates/enrollment-cli/src/service.rs`: `EnrollmentService::calibrate_attention`, built like
  `calibrate_distance` (root and frame-count checks, distinct frames, `Zeroizing` RGB copy,
  detector only, detector errors returned).
- `crates/enrollment-cli/src/{args,error,lib,main}.rs`: the `calibrate-attention` subcommand
  (`--frames` 5..=60, `-f table|json`), `EnrollmentCliError::AttentionCalibration`, exports, the
  report printer.
- `crates/enrollment-cli/Cargo.toml`: `toml` as a dev-dependency (already in `Cargo.lock`).
- Docs: `Docs/ENROLLMENT_CLI.md` (command section, camera-busy note), `Docs/DAEMON.md` (key table
  note and §6.4 calibration and default bullets), `Docs/POLICY_CRATE.md` §5.2.

## 4. Tests

- `crates/policy/tests/attention_calibration_tests.rs` (PACAL1–PACAL7): constants, median and
  margin arithmetic, outliers, sample-count and non-finite refusals, spread refusal, not-facing
  refusal and clamping, and two properties (every suggestion is a valid configuration that makes
  the tracker attend to the median pose; arbitrary input never panics).
- `crates/enrollment-cli/tests/presence_attention_calibration_tests.rs` (PACAL8–PACAL12): the
  one-face-with-keypoints sample rule, the service over the mock camera, every fail-closed path
  (no face, head turned away, detector failure, frame count, store-only, non-root), the CLI bounds,
  the printed lines and the five-key JSON report, and the lines parsed back as TOML.
- `tests/invariants/src/presence_attention_calibration_contract.rs` (PACAL13–PACAL15): the two
  modules print, log and write nothing, the service method and printer write no file and zeroize
  the frame copy, the docs, ADR and this walkthrough exist.

No existing test was changed.

## 5. How to use

```bash
sudo systemctl stop soos-daemon
sudo soos-enroll presence calibrate-attention   # sit at your seat, look at the middle of the screen
sudoedit /etc/soos/daemon.toml                  # merge the printed [presence] attention* lines
sudo systemctl start soos-daemon
```

## 6. Pending and still open

- **PACAL16 (hardware only, pending)**: run the helper on the real camera and check that the
  suggested window lets the owner unlock while looking at the screen and refuses a glance at a
  second screen. No numbers are claimed here.
- Still open on #686: PATN11 (real-use measurement), eye gaze (level 2, with #680), the burst
  shared with #685, a calibration step in `soos-gui`, and the owner's decision to make the gate
  the default.
