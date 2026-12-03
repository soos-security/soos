# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/daemon-config-warnings`
- **Base (merge-base)**: `0d1d45f29`
- **Reviewed-Diff-Fingerprint**: `de208367d015b4e2240090025c9c21239828d3ca7f22d9d0a6ed2c5476c3091b`
- **Audited Files**: `crates/daemon/src/config.rs`, `crates/daemon/tests/config_guard_rail_tests.rs`, `Docs/DAEMON.md`, `AI/walkthroughs/283_daemon_config_guard_rails.md`

Static review only.

## 1. Executive Summary

The change adds non-fatal warnings for unknown `daemon.toml` keys (#522) and for a weak rate limiter (#523). `KNOWN_DAEMON_KEYS` was compared field by field with every `*ConfigFile` struct (root, auth, presence, preview, peer_limits, socket, dispatcher, pipeline, evidence, thresholds, rate_limit, face_backoff): all keys match, no `serde(rename/alias/flatten)` exists, and no table is missing. `[camera]` is skipped. The u128 comparison is exact (attempts * 60e9 > 120 * window_ns, max about 2^96, no overflow; 40/60 s default does not warn, 120/60 s does not warn, 4294967295/1 s warns). Warnings name only sanitized key paths, never values. No unwrap in production code; tests were only added; text is English. Existing fixtures (tests/fixtures/setup/daemon.toml, docker `[pipeline] use_mock_camera`, Docs/DAEMON.md example, nix module example) use only known keys; existing tests asserting exact warning counts use known keys and are unaffected.

## 2. Findings

1. SUGGESTION: `collect_unknown_keys` does not bound the length of the key path echoed in the warning (only control/bidi characters are sanitized). A very long key in a root-owned file only produces a long warning line; consider truncating.
2. SUGGESTION: A known table key whose value is not a table (or arrays of tables) is rejected earlier by serde, so the walker's `Value::Table` guard is only defensive; behavior is sane. No change needed.
3. SUGGESTION: `saturating_mul` on u128 in `rate_limit_ceiling_warnings` is unnecessary (products cannot overflow) but harmless.
4. SUGGESTION: There is no test that a quoted dotted key (e.g. `"pipeline.evidence" = 1`) is reported; behavior is correct (reported as unknown), coverage only.
5. SUGGESTION: The fingerprint in this header was supplied by the caller and not recomputed here (static review); `git diff origin/main...HEAD | sha256sum` gave a different value, so confirm the script's own hashing convention before push.

**VERDICT: APPROVED**
