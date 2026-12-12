# Walkthrough 408 — Presence absence lock (maximum security mode)

- **Date**: 2026-12-12
- **Issue**: GitHub #811 (owner request of 2026-12-12) — **Branch**: `feat/presence-absence-lock`
- **ADR**: 2026-12-12 "Presence Absence Lock (Maximum Security Mode)"
- **Spec**: `AI/architect_spec_presence_absence_lock.md`
- **Matrix criteria**: ABL1–ABL8 (new, verified), ABL9 (hardware, pending)
- **Number**: 401–407 were claimed by parallel branches, so this walkthrough is 408.

## 1. Context

Presence auto-unlock (#323) opens a locked session when the owner's face is recognised. The owner
asked for the other half: an opt-in mode that locks the session when the owner's face leaves the
camera frame. The walk-away lock of #683 already locks on a Bluetooth signal through the
dedicated `ZbusLogind::lock_session`; this change adds a camera-driven trigger that reuses that
call.

## 2. Change

- `soos-presence-core` (pure, `std` only): `absence_lock` with `AbsenceLockMode`,
  `AbsenceLockConfig` (delay `3..=120` s, default 8), `MissCause` (the only thing logged),
  `WatchSample`, `WatchDecision` and the `AbsenceWatch` state machine (one lock per absence,
  re-armed by an owner match or a new unlocked period, monotonic time).
- `soos-daemon`:
  - `[presence] absence_lock` and `absence_lock_delay_s`, raw TOML values, errors naming the key;
    an unknown `[presence]` key starting with `abs` is a startup error; `"on"` needs presence
    enabled; `DaemonConfig::presence_absence_lock`.
  - `PresenceLogind::request_lock` (default: fails without I/O; `ZbusLogind`: delegates to
    `ZbusLogind::lock_session`, no new `"LockSession"` literal).
  - `PresenceWorker::with_absence_lock` and `PresenceTick::Watched(AbsenceOutcome)`. The tick
    that would end with `NoLockedSession` runs the watch step instead when the mode is on
    (`presence/worker/absence_lock.rs`, a child module of the worker); off, it is unchanged. A
    tick that does not reach the step forgets the followed period.
  - The watch step: one owner of the unlocked bound seat sessions, a usable template, one sample
    per scan interval (lid, PAM priority, camera trust, wake, consensus with the distance gate
    off), then on `Lock` a fresh `session_state` re-check and `request_lock` per session still
    unlocked, the whole action under 3 s, never retried.
  - `main.rs` wires `config.presence_absence_lock`, logs the mode at start, and warns when the
    mode is on but the worker is not started.
- `soos-admin-cli`: `presence_mode::absence_lock_summary` / `parse_absence_lock` (a new module: these are not camera settings, so they stay out of the shared camera-settings reader `daemon_config`, DGP4) (same rules;
  the delay bounds are mirrored because only `soos-daemon` may depend on `soos-presence-core`,
  and `absence_lock_contract` pins the copy) and an `Absence Lock:` line in `soos-admin status`.
- Docs: `Docs/DAEMON.md` §1.7 rows, the §1.8 example and §6.6 (behaviour, fail-closed causes,
  interplay, costs: LED, camera held, CPU and battery, false locks in poor light).

## 3. Tests

- `crates/presence-core/tests/it/absence_lock_tests.rs` (ABL1, with a property test).
- `crates/daemon/tests/it/presence_absence_lock_tests.rs` (ABL2–ABL6) over the mock camera and
  `MockPresenceLogind`, which gained a recorded `request_lock` (setup only).
- `crates/admin-cli/tests/status_tests.rs` (ABL7, appended).
- `soos-invariants::absence_lock_contract` (ABL8).

## 4. Assertions changed (old → new)

None. Existing tests are unchanged; the shared `MockPresenceLogind` fixture gained the
`request_lock` method and its counters (setup, no assertion).

Candid review follow-up (CHANGES_REQUESTED): the watch now honours the per-user presence opt-in
(new test `test_abl6_owner_without_presence_opt_in_is_not_watched`: zero camera wakes, zero lock
calls); the key-typo guard is ASCII case-insensitive, also catches keys containing `absen`, and
refuses the keys at the root or in another table (new test
`test_abl2_typo_guard_is_case_insensitive_and_table_aware`, new admin `unknown` cases); it runs
before the typed parse so a table that denies unknown fields cannot echo the value; the lock log
carries the failure count on a partial lock and says when nothing needed locking. One assertion of
this PR's own invariant changed: `test_abl8_admin_mirror_matches_the_daemon_rules` checked
`key.starts_with("abs")` in the admin copy and now checks
`lower.starts_with("abs") || lower.contains("absen")` plus `to_ascii_lowercase()` in both copies
and the `ABSENCE_LOCK_KEY_STEM` constant (stronger). No pre-existing test changed.

## 5. What only hardware or CI can verify

- The false-lock rate in poor light, with backlight and during an hour of ordinary work, and the
  power cost of the camera streaming while unlocked (ABL9).
- logind `LockSession` on a real seat session with each supported locker (shared with #683).
- That other camera applications indeed cannot open the device while the mode samples (the
  exclusivity ADR predicts it; documented as a cost).

## 6. Remaining

1. Offer the keys in the setup wizard's Advanced mode (`soos-setup-tui`).
2. The hardware measurement above, then a recommended default delay.
