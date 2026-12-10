# Walkthrough 313 — No cooldown and no hourly cap for the find-my-PC ring

- **Date**: 2026-12-10
- **Issue**: GitHub #739 (no backlog id; follows #678) — **Branch**: `feat/ring-no-cooldown`
- **Matrix criteria**: RNG8 (amended), RNG15 wording; amendment of ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"

## 1. Context

The ring refused a start for 10 s after any end (`429 ring_too_soon`, "Ready again in N s" on the card) and after 12
starts in a sliding hour (`429 ring_hourly_cap`). Looking for a PC means ringing again at once; the owner asked to
remove both limits (2026-12-10, "cooldown + hourly cap", separate PR from the PASS tone of #737).

## 2. Change

- `crates/remote/src/lib.rs`: `RING_COOLDOWN_MS`, `MAX_RINGS_PER_HOUR`, `RING_HOURLY_WINDOW_S` deleted.
- `crates/remote/src/ring.rs`: `RingGate`, `GateRefusal`, `gate_refusal_body` and `RingRuntime::gate` deleted;
  `status_document` has no `since_last_end` parameter and no `retry_after_s` key.
- `crates/remote/src/server/ring_handlers.rs`: the pre-check is the busy check only (before and after the passkey,
  under `start_lock`); no start is recorded.
- `crates/remote/assets/app.js`: no `ring_too_soon` / `ring_hourly_cap` texts, no "Ready again" state; the start
  button depends only on WebAuthn support and reachability; the card polls only while a ring is busy.
- Unchanged: `soos-ring` (its `since_last_end` stays, now without a consumer in `soos-remote`), one ring at a time,
  the `Ring` passkey per start, the shared lockout, the options limiter, kill switch and restore guarantees.

## 3. Risk

Stated in the ADR amendment and `Docs/REMOTE_COMPANION.md` section 2m: whoever holds a user-verified assertion of the
owner's passkey can now keep the PC ringing (one assertion per ring of at most 120 s) instead of 24 minutes per hour.
The same holder can already unlock the PC; any signed-in caller can stop a ring.

## 4. Tests

Removed with owner authorization: the four `RingGate` tests (`ring_gate_tests.rs` deleted, its constants test moved
to `ring_routes_tests.rs`) and four cooldown/cap server tests. Migrated: `refused_start_does_not_burn_budget`,
`audit_lines` (second ring then a refused third; the original one-second watcher tick kept after a first migration
dropped it), `start_failed_then_immediate_start_accepted`, `two_concurrent_starts_one_rings` (T-10), the route status
tests and invariant F5 (`polls_while_busy_and_never_disables_after_an_end`). New: `restart_right_after_end_accepted`,
`thirteenth_start_in_an_hour_accepted`, `status_has_no_retry_after`, invariant `test_rng_no_cooldown_or_hourly_cap`.

## 5. Process

Spec `AI/architect_spec_ring_no_cooldown.md` (plan evaluation APPROVED, five minor findings folded in), red contract
0ab6667, audit `AI/auditor_constraints_ring_no_cooldown.md` CLEARED, implementation 73fa354.
