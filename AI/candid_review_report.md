# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/vision-keypoints-in-box`
- **Base (merge-base)**: `c0e5ec42e`
- **Reviewed-Diff-Fingerprint**: `310e2c40fff5817be2643e429230fe7d3108e82cf3b554268ce786e23cfa3dd1`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/310_keypoints_bind_box.md, Docs/VISION_CRATE.md, crates/daemon/src/consensus.rs, crates/enrollment-cli/src/service.rs, crates/vision/src/error.rs, crates/vision/src/pipeline.rs, crates/vision/src/quality.rs, crates/vision/tests/keypoint_box_tests.rs

## 1. Executive Summary

Round 2 review (round 1 was CHANGES_REQUESTED). All three round-1 findings are fixed: `analyze_primary_face` now runs
`check_landmarks_bind_box` before the sharpness gate, PAD and the embedding and reports
`FaceQualityRejection::InconsistentGeometry` (KPB5 covers it through `analyze_frame`, asserting no PAD verdict, no embedding, zero PAD calls);
the non-finite test asserts `AlignmentFailed`; the ADR records the unmeasured thresholds as a known limit. No regression found.

## 2. Test Changes (mechanical listing)

- Test files touched: only `crates/vision/tests/keypoint_box_tests.rs` (new file).
- Removed or changed assertions (`^-` lines): none.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none; the file-level `#![allow(clippy::unwrap_used ...)]` is the standard contract-test allowance.
- Inline test modules added/removed: none.
- No existing test modified; the 20 % margin was chosen so existing fixtures stay untouched.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: keypoints shifted 200 px onto another face: refused in `process_frame` (before PAD, KPB2) and in `analyze_frame` (KPB5). PASS.
- Scenario: NaN keypoint or degenerate box: `process_frame` returns `AlignmentFailed` / `InconsistentFaceGeometry`; in `analyze_frame` the rejection is `InconsistentGeometry` (previously a failed alignment, still unusable). PASS.
- Scenario: boundary margin and inter-ocular ratio (inclusive range); KPB3 exercises half/one-and-a-half margins and both IOD bounds. PASS.
- Consumers: `FaceQualityRejection` is used by gui `worker.rs:195` only through `.is_some()` (maps to FaceQualityTooLow), no exhaustive match elsewhere in crates/ or tests/. `VisionError::InconsistentFaceGeometry` is mapped like `FaceTooSmall` in daemon consensus and enrollment CLI (invalid candidate, no veto, no abort). No other crate matches `VisionError` exhaustively by grep. PASS.

### PAM Concurrency & Deadlines
No change in `crates/pam`. PASS.

### Panic Safety & Fail-Closed
No unwrap/expect/indexing in production hunks; the check is pure float arithmetic, every failure is a refusal, none yields acceptance. PASS.

### Test Integrity & Anti-Weakening
See section 2. KPB2/KPB5 would fail against an implementation that skips the check (PAD call count asserted 0). PASS.

### Memory, Bounds & Secrets
No allocation, no logging of keypoints; error reasons are static strings. PASS.

### Supply Chain & Automation
No Cargo, CI or script changes. PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/vision/src/quality.rs:135` — thresholds are unmeasured on real SCRFD output; already recorded as a known limit in the ADR (item 3). Validate on the physical suite later.
- **[SUGGESTION]** `crates/vision/src/pipeline.rs:467` — in `analyze_frame` a non-finite keypoint is now reported as `InconsistentGeometry` rather than a failed alignment; harmless for the GUI (still a rejection).

Gates (NixOS, system-onnxruntime): `cargo test` soos-vision, soos-gui, soos-enrollment-cli all green (0 failed); clippy `-D warnings` on the three crates clean; soos-invariants `vision matrix_citations walkthrough adr` 70 passed.

## 5. Final Verdict

**VERDICT: APPROVED**
