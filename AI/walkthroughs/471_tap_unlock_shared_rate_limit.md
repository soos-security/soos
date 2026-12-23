# Walkthrough 471 — Tap unlock: the rate limit shared with the remote unlock

- **Date**: 2026-12-23
- **Issue**: GitHub #684 (no backlog id; the issue stays open) — **Branch**: `feat/tap-unlock-shared-rate-limit`
- **Spec**: `AI/architect_spec_tap_unlock_shared_rate_limit.md` (with its section 9, "Revision 1") — **Doc**:
  `Docs/PROXIMITY_TAP_UNLOCK.md` section 2, "Rate limit"
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", new item (16) (owner decision of
  2026-12-23, option A); closes open point (11)(e) and amends item (7)
- **Matrix criteria**: PTS1–PTS12 (new)

## 1. Context & Objectives

The tap unlock (PC side #887, phone side #896, activity notice #905) kept its own limiter in the root daemon: one
verified attempt per 2 s and a 5-minute lockout after 5 suspicious answers. The remote unlock of `soos-remote` kept
another one in the companion's process: a global 2 s interval and a per-caller lockout (#584, #607). The ADR listed a
combined budget as open point (11)(e). The owner chose option A on 2026-12-23:

1. the 2 s interval between two unlocks is shared by both paths;
2. a tap lockout also refuses the remote unlock for its duration;
3. a remote caller's failures stay with that caller and never count against the tap path;
4. the daemon arbitrates through a new permit kind next to `RemoteUnlockPermit`, without a new write surface, failing
   closed, and an older daemon makes the companion fall back to today's behaviour;
5. with `tap_unlock = false` the remote unlock is exactly today's.

## 2. Architect Design

- **Wire**: `RequestKind::RemoteUnlockGate` = 8, a plain `Response`: `Allow`/`PolicyRefused` (permitted and recorded),
  `Deny`/`PolicyRefused` (key mode), `Deny`/`RateLimited` (interval or tap unlock in flight), `Unavailable`/
  `RateLimited` (tap lockout).
- **Pure state** (`soos_proximity::arbiter`, `std` only): `UnlockArbiter` keeps a mirror of the tap limiter (account,
  last attempt, lockout end, unlock in flight) and the newest remote permit of up to 16 accounts. `verify_tap` is the
  tap step under the shared limit; `remote_permit` is the remote side; `end_tap_unlock` closes a granted tap.
  `TapUnlock` gains `last_attempt_at`, `locked_until` and `note_external_attempt` (additions only).
- **Daemon**: `UnlockArbiterBoard` (one `std` mutex) exists only with `tap_unlock = true`; the tap driver and the
  dispatcher share it. One helper, `shared_unlock_limit`, serves both permit kinds after the key-mode decision.
- **Companion**: `DaemonUnlockPermitClient::with_tap_gate` (wired by the service binary) asks with the new kind and
  falls back to kind 5 only on a connection closed before a reply; `unlock_flow` answers both new refusals with the
  existing `429 rate_limited`.

## 3. Plan evaluation (one revision)

The first plan evaluation answered REVISION_REQUIRED with two major findings, both fixed before any production code was
kept:

- **The interval could be crossed.** The driver read its clock once per step and the calls before an unlock can take
  seconds, and reading the board, verifying and writing back were three steps a permit could slip between. Fix: the
  whole tap step runs under the board's lock (`verify_tap`), a grant is "unlock in flight" (remote permits refused)
  until its `UnlockSession` call returned, and the interval then starts at the step clock plus the time the step took.
  A mark never ended counts for at most 15 s, pinned above the post-grant path by a `const` assertion.
- **The fallback could skip the lockout.** A new daemon also closes connections unanswered (the per-UID connection cap,
  the auth-reserve connection), so a fallback to kind 5 would have bypassed the tap lockout. Fix: with the board, kind 5
  applies the same limit; the fallback is therefore harmless, and no "served once" memory is needed (a daemon
  downgrade keeps working).

Minor findings: a rate-limited tap answer is refused, not delayed (the phone serves an answer once; the test double
models it), the 16-account table refuses a new account instead of evicting a fresh entry, the pins to respect are
listed, and the doc comments of kind 5 say that it records an attempt when tap unlock is on. The second pass approved.

## 4. Tests (Red, then Green)

New files only; existing test files gained one `mod` line each.

- `crates/protocol/tests/remote_unlock_gate_tests.rs` (PTS1).
- `crates/proximity/tests/it/arbiter_tests.rs` (PTS2–PTS4).
- `crates/daemon/tests/it/remote_unlock_gate_tests.rs` (PTS5–PTS7): a real dispatcher on a socket; a tap driver with
  doubles, including a logind double that asks for a remote permit while the tap's `UnlockSession` runs.
- `crates/remote/tests/it/unlock_gate_tests.rs` (PTS8–PTS10): a fake daemon scripted per kind, and the HTTP harness.
- `tests/invariants/src/tap_unlock_shared_limit_contract.rs` (PTS11–PTS12).

## 5. Audit Constraints

- Fail closed: a clock failure or a poisoned board refuses both sides; a protocol error, a timeout or a missing daemon
  never falls back.
- No await under the board's lock; no logging in the board or the pure crate; `debug!` only in the dispatcher; the
  existing fixed-text audit line in the companion.
- Bounded: 16 accounts, one tap mirror, the in-flight mark capped at 15 s.
- No oracle: the two refusals reuse `429 rate_limited`, only after a verified passkey.
- PAM untouched; no new dependency; `unsafe` forbidden as before.

Pins kept without any edit: HWK42/HWK43/HWK45 (the permit kind and its needles; the binary keeps the pinned
`.with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new(` call, laid out by hand under `#[rustfmt::skip]` because
the trailing `.with_tap_gate()` would otherwise be reflowed), PTU21–PTU23, PTN12, PTN14 (section 6 of the tap unlock page
no longer lists the shared rate limit; the delivered item moved to a new section 7 after it, where PTN14 still finds
the phrase), PXY13, PXY14, SPL20, RMC-S4.

## 6. Implementation

- `crates/protocol/src/types.rs`: the new kind; the kind 5 documentation.
- `crates/proximity/src/arbiter.rs` (new), `tap.rs` (three methods), `lib.rs` (exports).
- `crates/daemon/src/proximity/unlock_arbiter.rs` (new), `tap_unlock.rs` (the step under the board, the end of the
  unlock in flight, `CLOCK_MONOTONIC` in `run`, the `const` assertion), `dispatcher.rs` (step, two handlers, helper),
  `main.rs` (one board for both sides, only with tap unlock on).
- `crates/remote/src/daemon_request.rs` (`ExchangeError::Closed`), `unlock_permit.rs` (`with_tap_gate`, fallback,
  `permit_of`), `server.rs` (two arms), `main.rs` (wiring), `lost_mode.rs` and `tap_notice.rs` (map `Closed` to `Io`).

## 7. Verification

Per crate, under the shared build lock: `soos-protocol` and `soos-proximity` green; `soos-daemon` full suite green
(`--no-default-features --features system-onnxruntime`); `soos-remote` permit, gate, notice and lost-mode tests green;
the new invariant module green. The workspace clippy, test and deny gate runs in CI (local rustc 1.95, CI 1.98.1).

## 8. Residuals and next steps

Residuals (ADR item (16)(e)): a process of the owner's UID can keep both paths rate limited (it can already arm lost
mode); 16 accounts asking within 2 s refuse a 17th; a lost permitted answer delays the retry by 2 s; an older companion
answers `503` for the two new refusals until it is restarted; the interval is measured in the daemon. Still open on
#684: hardware validation and Wear OS.
