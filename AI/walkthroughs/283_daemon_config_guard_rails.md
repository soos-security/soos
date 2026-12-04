# Walkthrough 283 — `daemon.toml` Unknown-Key and Rate-Limit Warnings

- **Date**: 2026-12-03
- **Issues**: GitHub #522 `DRUN-04` and #523 `DRUN-05` (security review 2026-11-10, tracking
  issue #477) — no backlog id (GitHub-only review findings) — **Branch**:
  `fix/daemon-config-warnings`

## 1. Context & Objectives

- **#522**: no `daemon.toml` table rejected or reported unknown keys (only `[camera]` did). A
  misspelt opt-out such as `[presence] enable = false` or `[pressence]` left default-on presence
  unlock running, and `--check-config` called the file valid with no warning.
- **#523**: the rate limiter was only checked against zero. `max_attempts = 4294967295` per
  second disabled the face brute-force limit, and `max_tracked_uids = 1` let LRU eviction reset
  a target's history, both without a warning.

## 2. Changes

`crates/daemon/src/config.rs`:
- `KNOWN_DAEMON_KEYS` lists the accepted keys of every table (in step with the `*ConfigFile`
  structs). `unknown_key_warnings` walks the parsed TOML and adds one warning per unknown key or
  table, naming the sanitized key path, never the value. `[camera]` keeps its own check.
- `rate_limit_ceiling_warnings`: a warning above `MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE` (120,
  three times the default rate; compared in `u128` without division) and below
  `MIN_RATE_LIMIT_TRACKED_UIDS` (64).
- Both are warnings, not errors, per the ADR rule that a misplaced key must not stop face
  unlock after an upgrade; `--check-config` reports them with the existing warning count.

`Docs/DAEMON.md`: unknown-key policy and the two rate-limit rows.

## 3. Tests

`crates/daemon/tests/config_guard_rail_tests.rs`: misspelt and nested unknown keys and tables
are reported without their value; a file using known keys of every table and the setup
fixture raise no unknown-key warning; the rate ceiling (warning above, none at the ceiling),
the tracked-UID floor and the defaults.
