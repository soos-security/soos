# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/presence-calibration`
- **Base (merge-base)**: `2d0a0ed8`
- **Reviewed-Diff-Fingerprint**: `5a69a9d0c1ace04e78fd44a2ab5c7d7a0a9d6fd5b8b248a0c9c121a83e1369f7`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/371_presence_distance_calibration.md`, `Docs/DAEMON.md`,
  `Docs/ENROLLMENT_CLI.md`, `crates/enrollment-cli/src/args.rs`,
  `crates/enrollment-cli/src/distance_calibration.rs`, `crates/enrollment-cli/src/error.rs`,
  `crates/enrollment-cli/src/lib.rs`, `crates/enrollment-cli/src/main.rs`,
  `crates/enrollment-cli/src/service.rs`,
  `crates/enrollment-cli/tests/presence_distance_calibration_tests.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/presence_calibration_contract.rs`

## 1. Executive Summary

GitHub #766 adds `soos-enroll presence calibrate-distance [--frames 5..=60] [-f table|json]`.
It captures distinct frames, runs the face detector only, keeps a frame as a sample only with
exactly one face at or above `min_face_confidence`, takes the lower median of the
`soos_vision::face_frame_ratio` values, and suggests `floor(seat * 0.75, 0.01)` capped at `0.6`.
It refuses a suggestion below `0.05` (`CalibrationFaceTooFar`) and never writes `daemon.toml`.
The output holds the suggestion, the frame counts and a boolean. No measured value is printed,
logged or stored. The frame count is bounded twice (clap value parser and service check). The
bounds are pinned to soos-daemon by invariant PCAL13. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `crates/enrollment-cli/tests/presence_distance_calibration_tests.rs`
  (new) and `tests/invariants/src/presence_calibration_contract.rs` (new).
  `tests/invariants/src/lib.rs` changed only to add `mod presence_calibration_contract;`.
- Removed or changed assertions (`^-` with assert, `#[test]` or `should_panic`): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance or epsilon): **none**.
  The `1e-6` and `f32::EPSILON` comparisons are float equality checks on exact constants and
  floored values. They do not loosen any acceptance criterion.
- Inline `mod tests` changes: **none**.

No existing test is weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Sample source**: the ratio and the confidence rule match the daemon's gate path
  (`VisionPipeline::process_frame_with_min_face_ratio` refuses zero or more than one face, then a
  score below `min_face_confidence`). The helper reuses the same `soos_vision::face_frame_ratio`
  on the same `frame.width`. **PASS.**
- **Rounding at the floor**: a seat of 0.0667 gives `0.0500…`, floored to 0.05. `0.05f32 >= 0.05f32`
  holds, it prints as `0.05`, and the daemon parses it back to the same f32 inside
  `0.05..=0.6`. **PASS.**
- **Suggestion above the seat**: the margin is below 1 and the value is floored, then
  `min(0.6)`. PCAL7 sweeps 200 seats. **PASS.**
- **NaN or infinite input**: filtered in `suggest_min_face_ratio`. The non-finite score is
  refused in `frame_face_ratio` (`!(score >= min)` is true for NaN). **PASS.**
- **Even sample count**: uses the lower median (index `(n-1)/2`). **PASS.**
- **Single source of truth**: the floor, ceiling and default are copied from
  `crates/daemon/src/presence/config.rs`. PCAL13 parses both files and compares them. This is
  acceptable because `enrollment-cli` must not depend on `soos-daemon`. **PASS.**
- **Main dispatch**: the calibrate branch returns before `build_store_only`, and the dead
  `CalibrateDistance(_) => {}` arm keeps the match exhaustive. **PASS.**

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. The capture loop is bounded to at most 60 frames, each waiting
  at most 2 s for the first frame and 500 ms after that (`acquire_frame_after`). The worst case is
  about 32 s. **N/A / PASS.**

### Panic Safety & Fail-Closed
- No `unwrap`, `expect`, `panic!` or indexing in production code. The lower median uses
  `.get()` with `ok_or`. The JSON path uses `unwrap_or`.
- A detector error propagates with `?` and is never read as "no face" (PCAL11).
- Fewer than 5 samples returns an error. The command never suggests `0.0` (gate off).
- Root is checked in `main` and in the service. **PASS.**

### Test Integrity & Anti-Weakening
- The tests run without hardware: `MockCameraManager`, `MockFaceDetector`, mock PAD and
  embedding.
- They would fail against plausible wrong implementations:
  - a mean instead of the median (PCAL3 outliers);
  - a missing floor or cap (PCAL6, PCAL7);
  - accepting two faces or a low or NaN score (PCAL9);
  - swallowing a detector failure (PCAL11);
  - leaking extra JSON keys (PCAL12 checks the exact key set).
- **PASS.**

### Memory, Bounds & Secrets
- Allocation is bounded: one `Vec<f32>` sized by `frames` (at most 60). One frame and one RGB
  copy are alive per iteration. The RGB copy is `Zeroizing`.
- Nothing is printed except the counts and the rounded-down suggestion. The error variants carry
  counts only (`CalibrationFaceTooFar` is a unit variant).
- PCAL14 forbids print, log and fs macros in the module and in the service function body.
- No file is written. **PASS.**
- The master key is still loaded or created along the way (MINOR 1 below).

### Camera Ownership
- The command uses the same `build_full_service_with_notes` path as `enroll`. Next to a running
  daemon, `acquire_frame_after` returns the static `CameraBusy` error (GitHub #337).
- The help text and `Docs/ENROLLMENT_CLI.md` both tell the user to stop `soos-daemon` first.
  **PASS.**

### Supply Chain & Automation
- No change to `Cargo.*`, `deny.toml`, `.github/` or `scripts/`. `serde_json`, `nix` and
  `tempfile` were already dependencies. **N/A.**

### English-Only Policy
- No non-ASCII or French text in the patch. Code, docs, ADR and walkthrough are in English.
  **PASS.**

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/enrollment-cli/src/main.rs:335-337` builds the calibration service through
  `build_full_service_with_notes`. That function also takes the store key lock and runs
  `MasterKey::load_or_create` (`crates/enrollment-cli/src/service.rs:2402-2408`), and it loads
  the PAD and embedding models.
  - On a host with no key and no templates, running the calibration therefore mints the master
    key file. That is a side effect of a command documented as camera and detector only.
  - It is not a security regression: minting is refused over existing data, and `enroll` has the
    same behaviour.
  - Suggested follow-up: a camera-and-detector-only builder.
- **[MINOR]** `crates/enrollment-cli/src/service.rs:1823`: only the RGB copy is zeroized. The
  raw `Arc<Frame>` buffer follows the existing camera path's lifetime, as in `enroll` and
  `verify`. No new exposure.
- **[SUGGESTION]** `crates/enrollment-cli/tests/presence_distance_calibration_tests.rs` adds one
  more integration-test binary to `enrollment-cli`. The crate-granularity rule prefers grouping
  tests under one `tests/it` target. Fold it in when the crate's tests are consolidated.
- **[SUGGESTION]** In PCAL12, the check that the far-seat message holds no value (`!contains("0.0")`)
  is weak. The unit variant already guarantees it structurally.

## 5. Final Verdict

**VERDICT: APPROVED**
