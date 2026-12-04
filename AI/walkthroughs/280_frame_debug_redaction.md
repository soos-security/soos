# Walkthrough 280 — Redacted `Debug` for Camera Frames

- **Date**: 2026-12-03
- **Issue**: GitHub #645 `XLOG-04` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/frame-debug-redaction`

## 1. Context & Objectives

`soos_frame::Frame` (every capture in the daemon, the enrollment CLI and the GUI) and
`soos_protocol::types::PreviewResponse` (preview frames sent to the GUI and `soos-remote`)
derived `Debug`, so `{:?}` printed every pixel byte. No log site did this, but one
`debug!(?frame, ...)` or an error variant embedding a frame would have written face images into
the journal, against the "never log frames" rule. Other frame-bearing types already used
redacting impls (`FrameBytes`, `EvidenceFrame`, `LatestFrameData`).

## 2. Changes

- `crates/frame/src/frame.rs`: hand-written `Debug` for `Frame` printing the metadata and
  `data: [REDACTED; <n> bytes]`.
- `crates/protocol/src/types.rs`: the same for `PreviewResponse`.
- `Docs/FRAME_CRATE.md`: the derive note is replaced by the redaction rule.

## 3. Tests

- `crates/frame/tests/debug_redaction_tests.rs` and
  `crates/protocol/tests/preview_debug_redaction_tests.rs`: plain and pretty `Debug` output
  contain the metadata and the byte count, never a pixel value. Both failed before the change.
- `test_frame_types_keep_their_derives` still holds (`Frame` still implements `Debug`).

## 4. Security Notes

Formatting only; the wire codec, equality, cloning and zeroization are unchanged.
