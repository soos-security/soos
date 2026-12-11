# Walkthrough 319 — Intruder alarm part 1c: phone arm and disarm, the card, the 1b follow-ups

- **Date**: 2026-12-11
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-alarm-phone`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 1c (§1c.1 to §1c.10) as revised by "Revision 4
  (1c)" and "Revision 4b (1c)"; audit `AI/auditor_constraints_intruder_alarm_1c.md` (C1 to C29)
- **Matrix criteria**: ITA21 to ITA25, ITA14 (F-4 addition); ADR 2026-12-10 "Intruder Alarm: Local
  Lock-Screen Trigger of the Ring Through the New `soos-intruder` Crate"
- **Number**: 317 and 318 are taken on `main` by the Android work (walkthroughs
  `317_android_twa_shell.md`, `318_remote_phone_command.md`), so this one is 319.

## 1. Context

Part 1b (#745, walkthrough 316) armed the alarm from `soos-gui` only. Part 1c lets the phone arm it
(signed-in caller, no passkey) and disarm it (fresh user-verified passkey of its own purpose), adds the
phone card, and closes the follow-ups of the 1b candid review (F-1 to F-4).

## 2. Change

- **`intruder.rs`**: a `tokio::sync::Mutex<()>` transition lock, taken only at the top of `on_tick`,
  `on_attempt` and the new `set_armed_from_phone` (C1). The file-sync step of the tick became the
  shared helper `sync_file` (C4), which also emits F-3 `intruder alarm disarmed source=file` when a
  missing or unreadable file disarms. `set_armed_from_phone` waits at most
  `INTRUDER_ROUTE_LOCK_WAIT_MS` (11 s), re-reads the state file under the lock (R4b-4), decides
  `AlreadyArmed`/`AlreadyDisarmed`, writes the file with `ArmSource::Phone` inside `spawn_blocking`
  (C5), then steps the machine; a `StopRing(Disarmed)` takes `start_lock`, runs `stop_and_wait` on
  the blocking pool only when the alarm owns a non-idle ring (never a find ring, C6), clears the
  owner and feeds `RingEnded`. F-2: the trigger now stops and waits for whatever is not idle (our own
  stopping ring included), clears the previous owner, and always clears its own owner after a failed
  start (C18); `ours_still_playing` is gone.
- **`server/intruder_handlers.rs`**: `intruder_arm` (CSRF through `check_intruder_arm_csrf` with
  `crate::ACTION_INTRUDER_ARM`, enabled, runtime, then the phone API; C8), `intruder_disarm_options`
  and `intruder_disarm` (the 12 steps of §1c.4, a private `deny_unknown_fields` body, the purpose
  literal `ChallengePurpose::IntruderDisarm`, failures counted on the unlock key, the attributed line
  after the change, every outcome matched explicitly; C7, C10 to C12, C15, C17).
- **`server.rs`**: three dispatch lines and the `intruder_refused_audit` gate.
- **`routes.rs`**: `post_route` gains the three paths, `accepts_body` gains the disarm path (ten body
  routes), `check_intruder_arm_csrf` mirrors `check_ring_csrf`.
- **`challenge.rs`**: explicit `IntruderDisarm` pool arms (caller, authenticated, per session), the
  explicit cap arm, the store-size formula.
- **`audit.rs`**: `intruder_alarm_armed_by_phone` (`PATH_ONLY`), `intruder_alarm_disarmed_by_phone`
  (`ATTRIBUTED`), `intruder_alarm_disarm_refused` (`PATH_ONLY`, WARN) and
  `intruder_alarm_disarmed_by_file` (field-less); the `intruder_meta!` macro takes an optional field
  set.
- **Assets**: the class-only card after Find my PC (no new id), fixed string tables, bounded inserted
  numbers, `PASSKEY_PROMPTS.intruderDisarm`, polling only while the alarm fires or rings and the page
  is visible, stop through `/api/ring/stop`.
- **`scripts/setup.sh`** (F-1): `CARRIED_KEYS` gains `intruder_alarm intruder_alarm_threshold`;
  `intruder_alarm` reuses the boolean grammar, the threshold takes `^(10|[1-9])$`; the render writes
  `intruder_alarm = false` unless ring and password alerts resolve on, with the plan note
  `intruder_alarm: off (needs ring and password_alerts)` only for a carried `true`. No commented key
  in the render (C21).

## 3. Decisions and deviations

- The arm route answers `503 unavailable` for a disarm outcome and the disarm route for an arm
  outcome, through explicit match arms (C7); neither can happen.
- The phone disarm writes `intruder alarm ring ended` when it stopped an alarm ring, like the engine's
  own stop.
- The re-read step of the phone API applies an outside disarm with the engine's non-waiting stop.

## 4. Tests

- Contract (commit `1519cd2`): `intruder_phone_tests.rs` 27/27, `intruder_challenge_tests.rs` 4/4,
  `intruder_followup_tests.rs` 6/7, `setup_render_tests.rs` green, `ia1c` invariants green; every
  1b test green.
- Added (C26): `test_ita22_disarm_leaves_a_find_ring_alone`.
- SRD-IA1 to SRD-IA4 need `/bin/bash` and run in CI only.

## 5. Contract findings returned to the tester (resolved in 16b5e79)

- `test_ita25_trigger_reports_failure_when_our_ring_never_stops` asserted one silent push about 22 s
  (paused time) after the first alarm's push, but §1b.8 keeps the 60 s activity spacing
  (`ACTIVITY_PUSH_MIN_INTERVAL_MS`): the silent notice is queued and leaves at 60 s. The tester now
  advances that interval plus 10 s before counting; every assertion is unchanged.
- `remote_direct_biometric_contract::test_rdb_s2_unlock_and_camera_name_the_registered_credentials`
  pinned exactly five `getAssertion(` call sites in `app.js`; the disarm ceremony the card contract
  requires is a sixth (`getAssertion(options.body, true)` in `disarmIntruder`). With the owner's
  explicit authorization (2026-12-11) the test now lists `function disarmIntruder(` and its counts
  went 4 -> 5 and 6 -> 7; nothing else changed.
