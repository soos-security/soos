# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/tap-unlock-shared-rate-limit`
- **Base (merge-base)**: `714253a3`
- **Reviewed-Diff-Fingerprint**: `acdbde838627b8b88f0e0d5125264f5faf0ddf84d0312fc4fc64bd8a7ed133a3`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_tap_unlock_shared_rate_limit.md, AI/walkthroughs/471_tap_unlock_shared_rate_limit.md, Docs/DAEMON.md, Docs/IPC_PROTOCOL.md, Docs/PROXIMITY_CRATE.md, Docs/PROXIMITY_TAP_UNLOCK.md, Docs/REMOTE_COMPANION.md, crates/daemon/src/dispatcher.rs, crates/daemon/src/main.rs, crates/daemon/src/proximity/mod.rs, crates/daemon/src/proximity/tap_unlock.rs, crates/daemon/src/proximity/unlock_arbiter.rs, crates/daemon/tests/it/main.rs, crates/daemon/tests/it/remote_unlock_gate_tests.rs, crates/protocol/src/types.rs, crates/protocol/tests/remote_unlock_gate_tests.rs, crates/proximity/src/arbiter.rs, crates/proximity/src/lib.rs, crates/proximity/src/tap.rs, crates/proximity/tests/it/arbiter_tests.rs, crates/proximity/tests/it/main.rs, crates/remote/src/daemon_request.rs, crates/remote/src/lost_mode.rs, crates/remote/src/main.rs, crates/remote/src/server.rs, crates/remote/src/tap_notice.rs, crates/remote/src/unlock_permit.rs, crates/remote/tests/it/main.rs, crates/remote/tests/it/unlock_gate_tests.rs, tests/invariants/src/lib.rs, tests/invariants/src/tap_unlock_shared_limit_contract.rs

## 1. Executive Summary

The change implements the owner decision of 2026-12-23 (GitHub #684, option A): a pure
`UnlockArbiter` in `soos-proximity`, a daemon `UnlockArbiterBoard` built only with
`[proximity] tap_unlock = true`, a new wire kind `RemoteUnlockGate = 8`, the shared limit also
applied to `RemoteUnlockPermit` when the board exists (so the fallback cannot bypass it), and a
companion client that falls back to `RemoteUnlockPermit` only when the daemon closes the
connection before the first reply byte. Every failure path (poisoned board, clock failure,
unknown answer, I/O error) refuses. With `tap_unlock = false` no board exists and both kinds are
answered from the key mode alone, unchanged. No test was weakened. Findings are MINOR or
SUGGESTION only.

## 2. Test Changes

Mechanical listing from the frozen patch:
- Test files touched: `crates/daemon/tests/it/main.rs`, `crates/proximity/tests/it/main.rs`,
  `crates/remote/tests/it/main.rs`, `tests/invariants/src/lib.rs` — each gains exactly one `mod`
  line (plus a doc comment in `tests/invariants/src/lib.rs`). Allowed.
- New test files: `crates/daemon/tests/it/remote_unlock_gate_tests.rs`,
  `crates/protocol/tests/remote_unlock_gate_tests.rs`, `crates/proximity/tests/it/arbiter_tests.rs`,
  `crates/remote/tests/it/unlock_gate_tests.rs`, `tests/invariants/src/tap_unlock_shared_limit_contract.rs`.
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- Existing `remote_unlock_permit_tests` build a dispatcher without a board, so their contract
  (permit read-only with tap unlock off) is unchanged and still pinned.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: remote permit during the tap BLE read (permit time later than the step clock) →
  `saturating_sub` gives 0, tap refused `RateLimited` without consuming the answer
  (`verify` returns before `last_response` is set). PASS.
- Tried: older companion sending `RemoteUnlockPermit` during a tap lockout → the permit path now
  passes `shared_unlock_limit`, answers `Unavailable/RateLimited`, which the old client maps to a
  protocol error (refusal). PASS.
- Tried: new companion, new daemon that processes the gate, records the permit, then closes →
  fallback `RemoteUnlockPermit` is refused by the recorded permit (`Deny/RateLimited`). Fail closed. PASS.
- Tried: grant then `confirm` failure / unlock failure / task abort → `end_tap_unlock` on both
  return paths; an aborted step expires after `MAX_TAP_UNLOCK_IN_FLIGHT_MS` (15 s), with a
  compile-time assertion that the post-grant path (account check + 3 logind + 2 BLE bounds) fits. PASS.
- Tried: remote failures locking the tap path → `remote_permit` never touches failures or
  `locked_until`; `note_external_attempt` only moves the last attempt forward. PASS.
- Tried: tap step clock base change (process-relative → `CLOCK_MONOTONIC`) → all tap state is
  compared within one clock; a clock read failure skips the step. PASS.
- FINDING 1 (MINOR): tap attempt time mirrored to the arbiter is the step clock read before the
  logind listing and BLE read (up to ~5 s stale), so after a refused tap answer the shared
  interval seen by the remote side can be shorter than 2 s.
- `MAX_ARBITER_UIDS` table: stale entries pruned before the size check; a 17th fresh account is
  refused (fail closed), bounded memory. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. The board is one short `std` mutex, no await under the lock
  (`with_arbiter` closure is synchronous `verify`). Companion fallback adds at most one more
  bounded exchange, still inside the unlock flow `timeout`. PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect/panic!`/indexing in production hunks; `len_bytes.get_mut(first..)` is safe
  for `first` in 1..=4. Poisoned board → `Unavailable/InternalError` (dispatcher) or
  `TapRefusal::RateLimited` (driver). Clock failure → `Unavailable/InternalError`. Unknown
  `(verdict, reason)` pairs → `UnlockPermitError::Protocol` → 503. `Response::is_allow` is only
  read by the PAM `Auth` client, which never sends these kinds. PASS.

### Test Integrity & Anti-Weakening
- See section 2: additions only. New tests cover both directions of the interval, lockout,
  other-account isolation, in-flight expiry, fallback only on close, and the HTTP refusals not
  consuming the companion interval or counting caller failures. PASS.

### Memory, Bounds & Secrets
- Arbiter holds only UIDs and timestamps; table bounded at 16. Reply length still checked
  against `MAX_MESSAGE_SIZE` before allocation. New logs are `debug!` with UIDs only, no
  credentials, answers or device ids. PASS.
- FINDING 2 (SUGGESTION): a same-UID local process may poll `RemoteUnlockGate` every 2 s and
  keep the owner's tap answers refused (availability only, no unlock, no lockout).

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- All added code, comments and docs are English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/daemon/src/proximity/tap_unlock.rs:354-371` — `verify_tap` receives the
   step's `now_mono_ms`, read before `seat_lock()` (up to `TAP_LOGIND_TIMEOUT_MS` = 3 s) and
   `read_answer` (up to `TAP_CALL_TIMEOUT_MS` = 2 s). For a refused (non-granted) tap answer the
   mirrored `last_attempt_mono_ms` can be up to ~5 s in the past, so a remote permit less than
   2 s after the real verification is answered `Open`. Fix: after `verify_tap`, mirror the
   attempt at the verification time, e.g. call
   `board.note_tap(uid, Some(now_mono_ms.saturating_add(started.elapsed() ms)), tap.locked_until())`
   (or pass a fresh `current_monotonic_nanos()` reading as the arbiter's attempt time), as is
   already done for `end_tap_unlock`. Grants are unaffected (in-flight mark and `end_tap_unlock`).
2. **[SUGGESTION]** `crates/proximity/src/arbiter.rs:706` — every `Open` permit is recorded,
   so a same-UID local process can starve the tap path by polling the gate. Record this residual
   in `Docs/PROXIMITY_TAP_UNLOCK.md` (same-UID code already controls the session), or consider a
   per-peer quota later.
3. **[SUGGESTION]** `crates/remote/src/server.rs:3158-3185` — the remote side has no "in flight"
   mark symmetric to the tap one: a tap answer verified more than 2 s after a permit whose
   `UnlockSession` is still pending is accepted. Harmless (both paths are authenticated and
   unlock the same session); mention it in the doc for completeness.

## 5. Final Verdict

**VERDICT: APPROVED**
