# Walkthrough 287 — Test-Harness Modes Are Reported as Warnings

- **Date**: 2026-12-03
- **Issue**: GitHub #540 `G303-01` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/daemon-unsafe-mode-warnings`

## 1. Context & Objectives

A production daemon accepted `[pipeline] use_mock_camera = true` and, together with it,
`[dispatcher] enforce_active_session = false` without a word. The review showed the
combination is a deny-all rather than an allow-all, but a daemon silently running in a
test-harness mode is still an operator trap.

## 2. Changes

- `crates/daemon/src/config.rs`: `from_toml_str` adds a configuration warning for
  `enforce_active_session = false` (the local-session policy is off, so remote and SSH peers
  reach the face path), shown at startup and by `--check-config`.
- `crates/daemon/src/pipeline.rs`: the simulated camera is announced with a startup `warn!`
  (no real camera; face authentication cannot succeed). It is not a configuration warning
  because contract DCC4 (`check_config_tests.rs`) requires `--check-config` to call a
  mock-camera file valid with no warning.
- `Docs/DAEMON.md` documents both.

## 3. Tests

`crates/daemon/tests/test_mode_warning_tests.rs`: the disabled session policy is a
configuration warning; the mock camera has a startup warning; the defaults raise neither.
