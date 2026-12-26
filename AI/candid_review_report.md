# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/ir-lamp-drive`
- **Base (merge-base)**: `58ce053b`
- **Reviewed-Diff-Fingerprint**: `b46df17858a91f2c9ec48c569c3460eb8d007b2c23f74b1ec267ed1bb953c241`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_ir_lamp_drive.md`, `AI/walkthroughs/486_ir_lamp_drive.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `crates/camera-v4l/src/{capture,config,ir_emitter,ir_emitter_config,ir_lamp,lib,uvc_xu,v4l_impl}.rs`, `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`, `crates/camera-v4l/tests/ir_lamp_tests.rs`, `crates/daemon/src/config.rs`, `crates/daemon/tests/it/ir_emitter_daemon_config_tests.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/virtual_camera_optin_tests.rs`

## 1. Executive Summary

Third review, for the whole diff. The first review had two major findings (a slow fade starved the
stream; the specification denied that the filter removes vetoes); both are fixed. The three small
points of the second review are applied in the last commit, which adds one test assertion, edits
documentation and changes no production code. No finding remains.

The change stays off by default, writes only to the configured infrared camera, and restores the
original value on every return path. No error becomes an `Allow`.

## 2. Test Changes (mechanical listing)

- Touched: `supervisor_tests.rs`, `ir_lamp_tests.rs` (new), `ir_emitter_daemon_config_tests.rs`,
  `virtual_camera_optin_tests.rs`, one inline test in `uvc_xu.rs`, and `lamp_lit: false` in three
  `StreamSettings` literals of the inline tests of `capture.rs`.
- Removed or changed assertions compared with the base branch: none. The last commit adds one.
- New `#[ignore]`, tolerance or other escape hatch: none.
- The proptest regression file of the first commit was removed. Accepted: it was never on the base
  branch, and the real defect it held (a saturated steady stream) is an explicit case of
  `test_ilp4_steady_stream_is_published`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Slow fade: a frame clearly brighter than the one before it is published, and at most 3 are
  withheld in a row. At 30 fps a frame comes every 133 ms and is judged while fresh. PASS.
- The rules do not publish an unlit frame of a strobe, also with two frames lost in a row. PASS.
- Wrong camera: sensor type, driver, format, USB id and device number are checked before the first
  request. PASS.
- Double blink at half the frame rate: both causes of a rejection are documented, and the owner
  check covers it. PASS.
- Enrolment reads the configuration once and reaches the same checks. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. The delay a module that stops answering can add to the shutdown is
  recorded in the specification (C9), the ADR and the crate page. PASS.

### Panic Safety & Fail-Closed
- Lamp missing, refused, wrong id or not applied: one warning, stream without the lamp, all face
  checks unchanged. PASS.
- C4 states the removed vetoes, the influence of the light and the reason for accepting it. This
  matches the consensus code. PASS.
- No new `unwrap`, indexing or unchecked arithmetic in production code. PASS.

### Test Integrity & Anti-Weakening
- `ir_lamp_tests` passes on this commit. The whole `soos-camera-v4l` suite and its clippy run were
  executed on a copy of the previous commit, whose production code is the same, and pass.
- Deliberate defects on that copy: no limit on withheld frames, no brighter-than-previous rule,
  read back ignored. Each one is caught.
- The ramp test now counts the published frames (at least 50 of 201), so a stream that stops after
  its first frames fails it. PASS.
- The device number check of the production path is not tested; the matrix says so. PASS.
- `test_camera_device_path_uses_stable_by_id` is reported to fail on the development machine. It
  depends on the real camera list, and this diff does not change the function it calls. It was not
  run in this review, nor compared with the base branch.

### Memory, Bounds & Secrets
- No allocation per frame, no new `unsafe`, no payload, luma or frame in a log line. PASS.

### Supply Chain & Automation
- No dependency, workflow or script change. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

ILP10, the check on the real module, is still pending and is correctly marked so.

**VERDICT: APPROVED**
