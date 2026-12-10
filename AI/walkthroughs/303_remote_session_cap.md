# Walkthrough 303 — soos-remote session listing bounded by logind's own ceiling

- **Date**: 2026-12-10
- **Issue**: GitHub #609 (review finding RUNL-03, tracking #477; no backlog id) — **Branch**: `fix/remote-session-cap`
- **Matrix criteria**: RSC1, RSC2, RSC3; ADR 2026-12-10 "soos-remote Session Listing Bounded by logind's Own Ceiling"

## 1. Context

`ZbusSessionSource::own_sessions` refused the whole `ListSessions` reply when it held more than 256 rows, before
filtering on the owner's uid. A second local account opening 257 sessions (SSH to localhost, for example) made the
phone show `Unavailable` and the remote lock and unlock answer `503` (fail closed, but a denial of service of the
defensive action the companion exists for).

## 2. Design

- `MAX_LISTED_SESSIONS` = 8192, logind's default `SessionsMax`: no account can push a default system past it, and the
  decoded listing stays bounded.
- The filtering moves into the pure, testable `select_own_sessions(listing, uid)`: listing bound, owner uid and
  session-id filter, then `MAX_OWN_SESSIONS` (16, unchanged). `own_sessions` maps the D-Bus tuples to `ListedSession`
  and calls it.
- The daemon presence worker's similar 1024 cap is documented as a known limit in `Docs/DAEMON.md` and stays out of
  scope.

## 3. Tests

`crates/remote/tests/session_cap_tests.rs` (new): 300 foreign sessions plus the owner's (RSC1), the exact 8192/8193
boundary (RSC2), the own-session cap and id filter (RSC3). `config_tests.rs` asserts the new constant (owner-approved
migration, ADR item 3).

## 4. Verification

- `cargo test -p soos-remote --all-features`: all green (`session_cap_tests` 3, `config_tests` 32).
- `cargo clippy -p soos-remote --all-targets --all-features -D warnings`: clean.
