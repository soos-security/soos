# Walkthrough 371 — Calibrating the presence face distance gate

- **Date**: 2026-12-12
- **Issue**: GitHub #766 (follow-up of #685) — **Branch**: `feat/presence-calibration-helper`
- **Matrix criteria**: PCAL1–PCAL15
- **ADR**: 2026-12-12 "Presence Face Distance Calibration Helper"

## 1. Context

The presence face distance gate of #685 (walkthrough 353) ships one global
`[presence] min_face_ratio = 0.10`: the smaller face-box side divided by the frame width. That is
about 1.2 m from a common 60-degree webcam, but cameras, screens and chairs differ. A higher value
protects better against an accidental unlock from across the room, yet nothing helped the owner
pick one. The ADR of #685 deferred a calibration helper to a follow-up, and this is it.

## 2. Decisions

The owner decisions file of 2026-12-10 has no section for #766. The choices below follow the
owner's standing instruction (safest option) and are recorded in the ADR:

1. **`soos-enroll presence calibrate-distance`**, next to `presence on|off|status`. The enrollment
   CLI already has the camera and the face detector; `soos-admin` is non-biometric. No daemon,
   protocol or IPC change.
2. **Suggest, never write**: the command prints a `[presence]` snippet; the administrator edits
   `/etc/soos/daemon.toml`. No new privileged write path.
3. **Lower median × 0.75, rounded down to 0.01, capped at 0.6**; at least five frames with exactly
   one confident face; a seat that would need less than `0.05` is refused ("move closer"), never
   answered with "turn the gate off".
4. **No face size leaves the helper**: output is the suggestion, the frame counts and whether the
   shipped default would refuse that seat.

## 3. Change

- `crates/enrollment-cli/src/distance_calibration.rs` (new, pure): the constants,
  `frame_face_ratio` (one confident face → `soos_vision::face_frame_ratio`),
  `suggest_min_face_ratio`, `DistanceCalibration`, `format_suggested_ratio`,
  `format_distance_calibration_json`. No printing, logging or file I/O.
- `crates/enrollment-cli/src/service.rs`: `EnrollmentService::calibrate_distance`. It checks root and
  the frame count, reads distinct frames (`acquire_frame_after`), converts each frame to RGB in a
  `Zeroizing` buffer, runs the detector only, and builds the suggestion. Detector errors are
  returned, so a broken model never looks like "no face".
- `crates/enrollment-cli/src/error.rs`: `CalibrationInsufficientFrames { evaluated, usable }`,
  `CalibrationFaceTooFar` (unit), `InvalidCalibrationFrames`.
- `crates/enrollment-cli/src/args.rs`: `PresenceSubcommand::CalibrateDistance(CalibrateDistanceArgs)`
  with `--frames` (clap range `5..=60`, default 15) and `-f table|json`.
- `crates/enrollment-cli/src/main.rs`: builds the camera service (not the store) for this
  subcommand and prints the report.
- Docs: `Docs/ENROLLMENT_CLI.md` (command section, camera-busy note), `Docs/DAEMON.md`
  (`min_face_ratio` row points at the helper).

## 4. Tests

- `crates/enrollment-cli/tests/presence_distance_calibration_tests.rs` (PCAL1–PCAL12): constants,
  median and margin arithmetic, outliers, too few frames, invalid ratios, far and close seats, a
  grid property (every suggestion is within the daemon range, at most the seat, two decimals),
  the default-rejects flag, the one-face sample rule, the service over the mock camera, every
  fail-closed path (no face, detector failure, frame count, store-only, non-root), the CLI bounds
  and the four-key JSON report.
- `tests/invariants/src/presence_calibration_contract.rs` (PCAL13–PCAL15): the copied bounds equal
  the daemon constants, the calibration module and service method print, log and write nothing and
  zeroize the frame copy, docs, ADR and this walkthrough exist.

No existing test was changed.

## 5. How to use

```bash
sudo systemctl stop soos-daemon
sudo soos-enroll presence calibrate-distance      # sit alone at your usual seat, facing the screen
sudoedit /etc/soos/daemon.toml                    # [presence] min_face_ratio = <suggestion>
sudo systemctl start soos-daemon
```

## 6. Still open on #766

- A calibration step in `soos-gui`: while the daemon runs it owns the camera, so the GUI would need
  a daemon-side measurement over the preview IPC.
- A per-user value (today one global `min_face_ratio`).
