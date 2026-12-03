# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/daemon-unsafe-mode-warnings`
- **Base (merge-base)**: `eda095dff`
- **Reviewed-Diff-Fingerprint**: `2d25210c041a9e5b60f41f1f4a431177c371cb3df28163e9d78703051e2f3bd3`
- **Audited Files**: `AI/walkthroughs/287_daemon_test_mode_warnings.md`, `Docs/DAEMON.md`, `crates/daemon/src/config.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/tests/test_mode_warning_tests.rs`

Static review only.

## 1. Executive Summary

The change adds a configuration warning for `[dispatcher] enforce_active_session = false` in
`DaemonConfig::from_toml_str` and upgrades the mock-camera startup log to `tracing::warn!`.
No existing test, fixture or Docker script is affected: the only TOML configs containing
`enforce_active_session = false` are in `daemon_review_minor_tests.rs` (which asserts
acceptance or refusal, never the warning list) and the new test file. Every other occurrence
in `crates/daemon/tests` is a struct literal that bypasses `from_toml_str`. DCC4 and DCC5 stay
valid (mock-camera-only files raise no config warning). The Docker scripts only write
`use_mock_camera = true` and no script greps the removed `Initializing mock camera` info text.
Warning texts contain only static key names and values, no secrets. No `unwrap` in production
code, English only, tests only added.

## 2. Findings

1. **MINOR** `test_g30301_mock_camera_is_reported_at_startup` greps `src/pipeline.rs` for an exact rustfmt-dependent string (`warn!(\n            "[pipeline]...`); a reformat or message tweak breaks it, and it proves the source text rather than behavior. Acceptable given `initialize_pipeline` needs real models, but fragile.
2. **MINOR** `Docs/DAEMON.md` near line 43 ("Non-fatal problems ...") enumerates the config warnings; it was not extended with the new `enforce_active_session` warning (the table row at line 83 does document it).
3. **SUGGESTION** The warning is reachable only together with `use_mock_camera = true` (otherwise refused at config.rs:774), so the text "test harnesses only" is accurate; no change needed.
4. **SUGGESTION** Walkthrough number 287 skips 285/286 on this branch; confirm no collision with other open branches before merge.

**VERDICT: APPROVED**
