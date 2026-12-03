# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/frame-debug-redaction`
- **Base (merge-base)**: `af393bd`
- **Reviewed-Diff-Fingerprint**: `da41f2dde3faff18747239009466e84e57dcf9b5329687c33d127bd88e5a83e4`
- **Audited Files**: `crates/frame/src/frame.rs`, `crates/protocol/src/types.rs`, `crates/frame/tests/debug_redaction_tests.rs`, `crates/protocol/tests/preview_debug_redaction_tests.rs`, `Docs/FRAME_CRATE.md`, `AI/walkthroughs/280_frame_debug_redaction.md`

Static review only.

## 1. Executive Summary

The change replaces the derived `Debug` of `soos_frame::Frame` and `soos_protocol::types::PreviewResponse` with hand-written impls (GitHub #645, XLOG-04). Each impl prints every field except `data`, which is rendered as `[REDACTED; <n> bytes]` (length only). The field lists match the struct definitions exactly (Frame: 7 fields; PreviewResponse: 7 fields). `{:?}` and `{:#?}` both go through `debug_struct`, so no pixel content can leak. The remaining derives (`Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`) are unchanged, as are the `Zeroize` and `Drop` impls, so serde, equality and wipe behaviour are untouched. The impls contain no `unwrap`, `expect` or panic. Enclosing types that derive `Debug` delegate to these impls. A grep of `crates/` and `tests/` found no test or code asserting on derived `Frame` or `PreviewResponse` Debug output. Only tests were added, none weakened. All text is in English.

## 2. Findings

1. **SUGGESTION** - The leak checks in the new tests are numeric-substring based (`"171"`, `"205"`). They cover the chosen fixture bytes (0xAB, 0xCD) only, and the Frame test's `"171"` guard could in principle collide with a metadata value. It does not today (metadata values are 8, 42, 7, 64). Using a distinctive byte pattern would make the check more robust. Not blocking.
2. **SUGGESTION** - Both impls could be unified through a shared redaction helper to avoid the duplicated `format_args!("[REDACTED; {} bytes]")` string. This is cosmetic.

No CRITICAL or MAJOR findings.

**VERDICT: APPROVED**
