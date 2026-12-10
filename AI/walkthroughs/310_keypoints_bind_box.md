# Walkthrough 310 — Face keypoints must belong to the detection box

- **Date**: 2026-12-10
- **Issue**: GitHub #508 (review finding DDECB-01, tracking #477; no backlog id) — **Branch**: `fix/vision-keypoints-in-box`
- **Matrix criteria**: KPB1–KPB5; ADR 2026-12-10 "Face Keypoints Must Belong to the Detection Box"

## 1. Context

Per capture, PAD ran on a context crop of the detection box and the identity embedding on a crop warped from the five
keypoints. The detector clamps box and keypoints independently and nothing tied them together, so an adversarial
presentation could pass PAD on one face and match on another.

## 2. Change

- `crates/vision/src/quality.rs`: `check_landmarks_bind_box` and its constants (20 % margin, inter-ocular distance 0.2–0.7
  of the box width); non-finite keypoints keep the `AlignmentFailed` error.
- `crates/vision/src/error.rs`: `VisionError::InconsistentFaceGeometry { reason }`.
- `crates/vision/src/pipeline.rs`: the check runs after the landmarks are read, before PAD and the embedding, in
  `process_frame` and in `analyze_frame` (soos-gui guided enrollment: `FaceQualityRejection::InconsistentGeometry`,
  added after candid review round 1).
- `crates/daemon/src/consensus.rs` and `crates/enrollment-cli/src/service.rs`: mapped like the other pre-PAD quality gates.
- `Docs/VISION_CRATE.md` step 5.

A 10 % margin (the issue's example) refused existing fixtures whose keypoints sit up to about 13 % outside their box;
20 % still excludes keypoints on another face and changes no existing test (ADR item 2).

## 3. Tests

`crates/vision/tests/keypoint_box_tests.rs` (new): canonical geometry passes, another face is refused before PAD, the
margin and inter-ocular bounds, non-finite keypoints.

## 4. Verification

System ONNX Runtime build (`--no-default-features --features system-onnxruntime`) on the NixOS host: `soos-vision`,
`soos-enrollment-cli`, `soos-gui` and `soos-daemon` test suites green; clippy clean.
