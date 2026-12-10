# Walkthrough 302 — Detailed reason class for root peers only

- **Date**: 2026-12-10
- **Issue**: GitHub #573 (review finding PROT-01, tracking #477; no backlog id) — **Branch**: `fix/reason-class-oracle`
- **Matrix criteria**: RDS1, RDS2, RDS3; ADR 2026-12-10 "Detailed Reason Class on the Wire for Root Peers Only"

## 1. Context

`ReasonClass` is documented as "never exposed to unprivileged users", yet the daemon returned the detailed reason to
every peer allowed to run `Auth` for its own UID, and `soos-admin test-pam` printed it. A process of the user could
present an artifact in a loop and read `PadFailed` versus `ScoreBelowThreshold`: a presentation-attack tuning oracle.

## 2. Design

- `ReasonDisclosure { RootOnly (default), AllPeers }` and `disclosed_reason(policy, peer_uid, reason)` in
  `crates/daemon/src/dispatcher.rs`. Under `RootOnly`, a non-root peer receives `PadFailed` as `ScoreBelowThreshold`;
  root keeps the detail; every other reason is unchanged (operational, used by `soos-gui` and `soos-remote`).
- `build_response` and `refuse_preview` take the peer UID; all 30 response paths go through `disclosed_reason`. The
  detailed reason stays in a debug log line.
- `with_reason_disclosure` is a test hook only; the daemon binary never calls it and no config key exists.
- `test-pam` is unchanged: it now prints only what the user's own peer may see.

## 3. Tests and Migration

- New `crates/daemon/tests/reason_disclosure_tests.rs` (RDS1, RDS2) over every `ReasonClass` variant, and the end-to-end
  `test_573_non_root_peer_cannot_tell_a_pad_rejection_from_a_non_match` (RDS3) in `pipeline_integration_tests.rs`.
- Owner-approved migration (ADR item 3): four existing fixtures opt into `AllPeers` because they verify the PAD gate
  through the wire reason; no assertion changed.

## 4. Verification

- `cargo test -p soos-daemon --no-default-features --features system-onnxruntime`: all green (the five touched suites:
  16, 15, 6, 17 and 3 tests).
- `cargo clippy -p soos-daemon ... --lib --bins -D warnings`: clean. `--tests` reports only the pre-existing
  `arithmetic_side_effects` in the untouched `status_memory_locked_tests.rs:69` on this NixOS host.
