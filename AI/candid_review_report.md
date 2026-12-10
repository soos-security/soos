# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/vision-keypoints-in-box`
- **Base (merge-base)**: `c0e5ec42e`
- **Reviewed-Diff-Fingerprint**: `97fe7a500c0635d951bd7f8f9aff2fc3e165c0cf34065049d9fb75f221cc8408`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/310_keypoints_bind_box.md, Docs/VISION_CRATE.md, crates/daemon/src/consensus.rs, crates/enrollment-cli/src/service.rs, crates/vision/src/error.rs, crates/vision/src/pipeline.rs, crates/vision/src/quality.rs, crates/vision/tests/keypoint_box_tests.rs

## 1. Executive Summary

The check is correct and fail-closed on the `process_frame` path used by the daemon consensus and the enrollment CLI. One path still scores PAD and the embedding without it: `VisionPipeline::analyze_frame` (GUI guided enrollment). That is a MAJOR gap against the issue's goal, so changes are requested. Gates run on the NixOS host (system ORT) are green.

## 2. Test Changes (mechanical listing)

- Test files touched: `crates/vision/tests/keypoint_box_tests.rs` (new, added only).
- Removed or changed assertions (`^-.*assert|#[test]`): none. New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules touched: none. No existing test was modified or weakened; the ADR claim that existing fixtures are unchanged holds (full soos-vision and soos-enrollment-cli suites pass unmodified).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Real SCRFD 500M decoding (`crates/inference-ort/src/detector.rs` ~l.640-690): box from distance-to-border, keypoints from anchor offsets, both clamped to the frame independently. Real eyes sit at roughly 0.3-0.45 of box width apart, nose and mouth inside the box; the 20 % margin has ample slack for frontal and moderately yawed faces. Yaw scales the IOD by about cos(yaw): frontal ~0.4 gives ~0.28 at 45 degrees (accepted), ~0.2 near 60 degrees (borderline). Profiles beyond that are refused as an unusable capture, which is acceptable for face unlock (fail-closed, not a veto). PASS, with a caveat: no real-model fixture exists in the repository, so the 0.2-0.7 range is analytical, not measured (MINOR below).
- Attack from the issue (keypoints regressed onto another face): shifting by 200 px on a 100 px box is refused before PAD (`test_508_keypoints_on_another_face_are_refused_before_pad` asserts zero PAD calls). A larger or smaller second face fails the IOD ratio or the margin. A neighbouring face within 20 % of the box side is not excluded, but the single-face invariant (more than one detection is refused) already covers that. PASS.
- Non-finite keypoints: `AlignmentFailed` as before; non-finite or degenerate box: `InconsistentFaceGeometry`. NaN fails every comparison, so the ordering is safe. PASS.
- `analyze_frame` (GUI diagnostics and guided enrollment): `analyze_primary_face` (`crates/vision/src/pipeline.rs` ~l.440-495) does not call the check. It runs PAD on the box and aligns and embeds from the keypoints, and `feed_guided_enrollment` (`crates/gui/src/worker.rs` l.195-215) samples that embedding for enrollment. FINDING (MAJOR).
- Daemon presence path: it goes through `run_face_consensus` to `process_frame`, so it is covered (`crates/daemon/src/consensus.rs` l.278). PASS.
- Other `match` on `VisionError`: only `consensus.rs` and `enrollment-cli/src/service.rs` match the quality variants; GUI, admin-cli and remote have no exhaustive match (grep), and the build/clippy of vision, enrollment-cli and daemon pass. PASS. If a `FaceQualityRejection` variant is added for the fix, the GUI matches on it must be updated.
- ADR justification (20 % vs 10 %): honest about the cause (existing mock fixtures place keypoints up to ~13 % outside the box), but the statement "real SCRFD keypoints sit well inside the box" is asserted, not measured; the margin was in effect fitted to mocks. Acceptable as a conservative bound, see MINOR.

### PAM Concurrency & Deadlines
No PAM code touched. PASS.

### Panic Safety & Fail-Closed
No unwrap/expect/indexing in the new function; comparisons are NaN-safe; every failure is an error, never a pass. PASS.

### Test Integrity & Anti-Weakening
New tests fail against a no-op implementation (another-face and bounds tests). `test_508_non_finite_keypoints_fail_closed` only asserts `is_err()`, not `AlignmentFailed`, although matrix KPB4 states `AlignmentFailed` (MINOR). No test covers the `analyze_frame` path.

### Memory, Bounds & Secrets
No allocation, no logging of keypoints or frames (the error carries a static reason). PASS.

### Supply Chain & Automation
No Cargo, CI or script changes. PASS.

### English-Only Policy
All new text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `crates/vision/src/pipeline.rs` (`analyze_primary_face`, ~l.452-495) — `analyze_frame` never calls `check_landmarks_bind_box`; the GUI guided enrollment (`crates/gui/src/worker.rs:195`) takes PAD and the embedding from a detection whose keypoints may belong to another face, which is the exact split-decision the issue closes. Add the check before PAD (new `FaceQualityRejection::InconsistentGeometry` or reuse a variant, update the GUI matches and the `worker.rs` feedback), add a test with shifted keypoints through `analyze_frame` asserting no PAD call and no embedding, and add a matrix row. Or, if deliberately out of scope, state it in the ADR and Docs/VISION_CRATE.md and open a follow-up issue.
- **[MINOR]** `crates/vision/tests/keypoint_box_tests.rs` (non-finite test) — assert `AlignmentFailed` explicitly so it matches KPB4.
- **[MINOR]** `crates/vision/src/quality.rs` constants / ADR item 2 — IOD range and margin are not validated on real SCRFD output (no real-model fixture); record this as a known limit, and consider a field-capture check before tightening.
- **[SUGGESTION]** `walkthrough 310` section 4 says the GUI suite is green but the review gate did not run soos-gui; fine if the author ran it.

Gates run here: soos-vision tests (all green), soos-enrollment-cli tests (green), clippy vision and enrollment-cli all-targets -D warnings (clean), clippy daemon lib+bins (clean), soos-invariants `vision matrix_citations walkthrough adr` (70 passed).

## 5. Final Verdict
**VERDICT: CHANGES_REQUESTED**
