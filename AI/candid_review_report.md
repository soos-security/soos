# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/enroll-metadata-display`
- **Base (merge-base)**: `af393bd`
- **Reviewed-Diff-Fingerprint**: `ea270421e4291c9aba088dacbc28526131f67089825e789dd34b573d701248cc`
- **Audited Files**: `AI/walkthroughs/282_enroll_metadata_display.md`, `crates/enrollment-cli/src/lib.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/metadata_display_tests.rs`

Static review only.

## 1. Executive Summary

The change fixes GitHub #527 (ENRL-04). `soos-enroll list` now formats rows through `format_enrolled_table_row`, which passes username, model_id and model_version through `sanitize_display_text`. `is_unsafe_display_char` uses `char::is_control` (all of Cc, so ESC, BEL, newlines and the C1 range including U+009B CSI and U+0085) plus the bidi marks and overrides U+200E/F, U+202A-E and U+2066-9. Each is replaced 1-for-1 by `?`, so column padding is unchanged. The mismatch warning and the import "wrong model" error also sanitize model_id. Import now validates model_version (at most 64 bytes, no control character). The shipped `EMBEDDING_MODEL_VERSION` is "2.0.0", so no legitimate template is rejected. Production code adds no `unwrap` or `expect`, only tests were added, and all text is English. No CRITICAL or MAJOR issue found.

## 2. Findings

1. **MINOR** - `validate_model_version` uses `char::is_control` only, so bidi override characters (U+202E and similar) are still stored on import. They are neutralized on display by `sanitize_display_text`, so this is not exploitable, but reusing the same predicate for validation would give defense in depth.
2. **MINOR** - Two tests (`test_enrl04_import_validates_model_version`, `test_enrl04_main_prints_table_through_sanitizer`) assert on source text via `read_to_string`. They are brittle and behavioral only by proxy. An extracted pure function for the import checks would be a stronger contract.
3. **SUGGESTION** - Remaining raw prints in `crates/enrollment-cli/src` are safe. `main.rs` enroll summary prints `summary.model_id` and `summary.model_version` from CLI args, which are checked against the constants at `main.rs:150`. Import requires `model_id == MODEL_ID_EMBEDDING`. Templates imported before this fix may still hold an odd `model_version` in the store, but `list` sanitizes it on output and JSON output is escaped by serde.
4. **SUGGESTION** - The stored `username` of a template is not validated on import. It is only sanitized on display. Other crates (for example `admin-cli`) that print template metadata are out of the scope of this diff and were not audited.
5. **SUGGESTION** - The fingerprint recorded above was supplied by the caller. My own `sha256sum` of the raw `git diff origin/main...HEAD` differs from it, and I did not reproduce the project's fingerprint method (`scripts/candid_subagent.sh`). Verify it with `candid_subagent.sh` before push.

**VERDICT: APPROVED**
