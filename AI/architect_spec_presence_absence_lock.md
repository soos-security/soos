# Architect Spec — Presence Absence Lock (maximum security mode)

- **Issue**: GitHub #811 (owner request of 2026-12-12)
- **Branch**: `feat/presence-absence-lock`
- **ADR**: 2026-12-12 "Presence Absence Lock (Maximum Security Mode)"
- **Matrix**: ABL1–ABL9
- **Walkthrough**: 408

## 1. Goal

An opt-in mode that locks the owner's unlocked seat sessions when the owner's face has not been
matched in front of the camera for a short delay. It only ever locks; it never unlocks.

## 2. Types

### `soos-presence-core::absence_lock` (pure, `std` only)

- `AbsenceLockMode { Off (default), On }`, `parse` accepts exactly `"off"` and `"on"`.
- `MIN_ABSENCE_LOCK_DELAY_S = 3`, `MAX_ABSENCE_LOCK_DELAY_S = 120`,
  `DEFAULT_ABSENCE_LOCK_DELAY_S = 8`, `ABSENCE_LOCK_ACTION_TIMEOUT_MS = 3000`.
- `AbsenceLockConfig { mode, delay_s }` with `validate()` (range, whatever the mode) and
  `watch()` (`Some(AbsenceWatch)` only when `On`).
- `MissCause { Absent, PresentationAttack, CameraUnavailable, CameraUntrusted, LidClosed, Error }`
  with `as_str()` (the only thing logged).
- `WatchSample { Seen, Missed(MissCause) }`, `WatchDecision { Keep, Lock(MissCause), Rearmed }`.
- `AbsenceWatch`: `follow(session, uid, now)` (a new target starts an unlocked period, the
  owner counting as seen at that instant), `reset()`, `sample_due(now, interval)`,
  `record(now, sample)`. Rules: `Seen` refreshes the last-seen instant and re-arms a fired watch;
  `Missed` fires `Lock` once when `now - last_seen >= delay`; a fired watch never fires again
  until `Seen` or a new period. Clock steps back are clamped (no lock).

### `soos-daemon`

- `[presence] absence_lock` (raw TOML value, `"off" | "on"`), `absence_lock_delay_s` (integer
  `3..=120`). Errors name the key, never the value. An unknown `[presence]` key starting with
  `abs` is a hard error (a typo in this namespace must never leave the owner believing the mode
  is on); other unknown `[presence]` keys keep their warning. `absence_lock = "on"` with
  `enabled = false` is a hard error.
- `DaemonConfig::presence_absence_lock: AbsenceLockConfig`.
- `PresenceLogind::request_lock(id)`: default `Err(BusUnavailable)` (doubles); `ZbusLogind`
  delegates to the existing `ZbusLogind::lock_session` (no new `"LockSession"` literal).
- `PresenceWorker::with_absence_lock(AbsenceLockConfig)`; `PresenceTick::Watched(AbsenceOutcome)`
  with `AbsenceOutcome { Seen, Missed(MissCause), Locked { cause, sessions }, LockFailed(MissCause) }`.
- Module `presence/worker/absence_lock.rs` (child of the worker, so it uses the worker's fields).

## 3. Tick integration

The watch runs inside the presence tick, at the point where the tick would end with
`NoLockedSession` (no bound locked session tracked). With the mode off that point is unchanged,
so the off behaviour is byte-identical. Every tick that does not reach the watch step resets the
watch (kill switch, lost mode, dead-man rule, logind failure, a locked session, no enrolment).

Watch step: one bound unlocked owner (two owners: `AmbiguousCandidates`, no watch) → `follow` →
`sample_due(scan_interval)` → template (none or foreign: no watch) → lid closed (`LidClosed`, no
camera) → PAM demand (skip, state kept) → camera trust (`CameraUntrusted`) → camera wake
(`CameraUnavailable`) → consensus at background priority with the distance gate off
(`Allow` → `Seen`; `Pending` → `Absent`; `SpoofVetoed` → `PresentationAttack`; `Aborted` →
`Error`; `Preempted` → skip) → `record` → on `Lock`: fresh `session_state` per target session,
`request_lock` only on a session still unlocked and still the owner's, the whole action under
`ABSENCE_LOCK_ACTION_TIMEOUT_MS`, never retried.

No rate-limit attempt, no face back-off record, no lock-screen publication: the watch
authenticates nothing.

## 4. Invariants

- The watch never calls `unlock_session` and names no unlock call (`presence_unlock_contract`
  keeps one production `unlock_session(` call, in `worker.rs`, outside the watch module).
- Exactly one `"LockSession"` literal stays in the daemon family (`ZbusLogind::lock_session`).
- Logs carry `uid`, `cause` (enum string) and counts only.
