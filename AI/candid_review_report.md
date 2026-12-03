# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/admin-log-redaction`
- **Base (merge-base)**: `eae91a418`
- **Reviewed-Diff-Fingerprint**: `0d206d76d32bd60f3c8b615b07a8efb62e53e032352bc1dbe5912468ecb782b3`
- **Audited Files**: `crates/admin-cli/src/redact.rs`, `crates/admin-cli/src/logs.rs`, `crates/admin-cli/tests/redact_shapes_tests.rs`, `AI/walkthroughs/284_admin_log_redaction_shapes.md`

Static review only.

## 1. Executive Summary

The change closes the #496 (ADMN-02) redaction gaps and neutralizes terminal control characters on both log output paths. Offset handling uses only `.get()` slicing over `ascii_lowered` (layout-preserving, #229-safe); the new loops make strict progress and neither duplicate nor drop text; no existing test is modified or removed; no `unwrap`/`expect` in production code; all text is English. Only minor, documented-trade-off findings remain.

Verified points:
- `redact_auth_scheme`: `cursor` always advances by at least `scheme.len()`; the leading-space skip is pushed back through the `gap` push, so no text is lost or duplicated; a zero-length token (end of line, or quote right after the scheme) pushes nothing and still advances.
- `redact_long_base64`: `char_indices` offsets are valid boundaries; only ASCII bytes can belong to a run, so `run.len()` equals the char count; `=` padding is consumed only for a run that is redacted; `last` is monotonic and the tail is flushed.
- `redact_kv_field` quote skip: applies only to the first char after the key; no infinite loop; `credentials:` and `"token" is` do not match falsely.
- `sanitize_log_line`: whole-string char map, keeps tab, maps C0/C1 and bidi controls to `?`.

## 2. Findings

1. **MINOR** - `redact_cookie_header` drops everything after the first `cookie:` substring on a line (also `set-cookie:`, `invalid cookie: ...`, or JSON fields that follow). Intended and fail-closed; an ordinary daemon line is unlikely to contain it, but diagnostic tail text would be lost. Mention it in the walkthrough "Limits" section.
2. **MINOR** - `redact_long_base64` excludes `/`, so a standard-base64 secret containing `/` (about half of 32-byte keys) is split into runs under 40 characters and is not redacted. This is documented in the docstring; the walkthrough "Limits" section should state it. The test that claims "standard base64" uses a `+`-only sample.
3. **MINOR** - Over-redaction: a long (40+ char) identifier mixing upper case, lower case and digits with `_` or `-` (for example a long constant or unit name) is replaced with `[REDACTED]`. Acceptable for a defence-in-depth filter.
4. **MINOR** - `Bearer`/`Basic` matching requires a literal space: `Bearer<TAB>token` and a quoted credential (`Bearer "x"`, token length 0) are left as they are. Low likelihood in daemon logs.
5. **SUGGESTION** - `test_admn02_logs_output_goes_through_sanitizer` greps `logs.rs` source text, which is brittle against refactors; a behavioral test of the output writer would be sturdier.
6. **SUGGESTION** - Walkthrough number 284 follows 280 (gap 281-283); confirm this is intentional (numbers reserved by other branches).

**VERDICT: APPROVED**
