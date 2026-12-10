# Walkthrough 305 — An unconfirmed remote unlock is reported as such

- **Date**: 2026-12-10
- **Issue**: GitHub #612 (review finding RUNLB-02, tracking #477; no backlog id) — **Branch**: `fix/remote-unlock-unconfirmed`
- **Matrix criteria**: RUU1, RUU2; RMC25 amended; ADR 2026-12-10 "An Unlock Sent to logind Without a Confirmed Reply Is `unlock_unconfirmed`, Not `unavailable`"

## 1. Context

`unlock_flow` answered `503 unavailable` both when logind refused and when the `UnlockSession` reply was late (the
per-call 500 ms or the 2 s flow deadline). A dropped future does not cancel a call already on the bus, so logind could
unlock the PC while the phone said "logind is unavailable" and cancelled its pending confirmation: an unlocked PC
reported as a failed unlock.

## 2. Change

- `crates/remote/src/server.rs`: an `AtomicBool` marks the moment the call is written; afterwards a timeout of the call
  or of the flow answers `202 unlock_unconfirmed` (`unconfirmed_unlock`, which also pushes a Funnel unlock to the
  owner). Refusals and every pre-call failure keep their answers.
- `crates/remote/assets/app.js`: on `unlock_unconfirmed` the page shows "Unlock sent, waiting for the desktop to
  confirm…" and keeps `unlockRequestedAt`, so the stream and the existing confirmation timer decide.
- `Docs/REMOTE_COMPANION.md`: the API table lists the new result.

## 3. Tests

- RMC25 (`test_rmc_unlock_flow_deadline`) migrated to expect `202 unlock_unconfirmed` (owner-approved; timing and
  single-attempt assertions unchanged).
- New `test_612_timed_out_unlock_call_is_unconfirmed_not_unavailable`: a timed-out reply is unconfirmed and counts
  against the interval; a logind refusal stays `503 unavailable`.

## 4. Verification

- `cargo test -p soos-remote --all-features`: all green; clippy clean.
