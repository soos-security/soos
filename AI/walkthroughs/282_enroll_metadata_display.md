# Walkthrough 282 — Template Metadata Sanitized Before the Root Terminal

- **Date**: 2026-12-03
- **Issue**: GitHub #527 `ENRL-04` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/enroll-metadata-display`

## 1. Context & Objectives

`soos-enroll import` of a CBOR `BiometricTemplate` kept the file's `model_version` verbatim
(only blank strings were refused), and `soos-enroll list` (table format) printed the username,
model identifier and model version raw. An ANSI/OSC escape sequence in an imported template
therefore reached the administrator's root terminal. The JSON format was already escaped
(GitHub #232).

## 2. Changes

- `crates/enrollment-cli/src/service.rs`: `validate_model_version` (at most
  `MAX_MODEL_VERSION_LEN` = 64 bytes, no control character) runs on every import;
  `format_enrolled_table_row` sanitizes the text fields with
  `soos_camera_v4l::diagnostics::sanitize_display_text`; the "not the loaded model" import
  error shows a sanitized model identifier.
- `crates/enrollment-cli/src/main.rs`: the table and the re-enrollment warning print through
  the sanitizer.

## 3. Tests

`crates/enrollment-cli/tests/metadata_display_tests.rs`: a row built from escape-laden
metadata contains no control character and keeps the printable text; plain metadata is
unchanged; `validate_model_version` accepts ordinary versions and refuses control characters
and over-long values; import and `main.rs` go through the validator and the row formatter.

## 4. Security Notes

Display and import validation only. Templates already stored with a control character in
their metadata stay readable and are shown sanitized.
