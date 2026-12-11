# Walkthrough 316 — Intruder alarm part 1b: the alarm on the PC

- **Date**: 2026-12-11
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-alarm-engine`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 0, Part 1b (§1b.1 to §1b.13), revision 3 (R5, R7)
  and the owner answers Q1 to Q10; audit `AI/auditor_constraints_intruder_alarm_1b.md` (C1 to C22)
- **Matrix criteria**: ITA5 to ITA20 (component `intruder-alarm`); ADR 2026-12-10 "Intruder Alarm:
  Local Lock-Screen Trigger of the Ring Through the New `soos-intruder` Crate", with cross-references on
  ADR 2026-12-03 "Find-My-PC Ring …" and its #739 amendment

## 1. Context

Part 1a (#744, walkthrough 315) made the failed-password alerts work on the owner's NixOS host. Part 1b
adds the alarm itself: when the owner has armed it, the threshold-th wrong password on the lock screen
while the session is locked makes the PC ring at 100 % for 30 s, without a passkey. The phone arm and
disarm routes and the phone card are part 1c.

Host evidence E1 of part 1a (one real typo on the owner's quickshell locker gives one lock-screen
attempt in `GET /api/alerts`) was confirmed by the owner on 2026-12-11 and is recorded on matrix row
ITA4. E3 (follower `active` on NixOS after deployment) is still owed.

## 2. Change

- **New crate `soos-intruder`** (`crates/intruder`, `Docs/INTRUDER_CRATE.md`): `Threshold`
  (`1..=10`), the pure `IntruderMachine` of §1b.5, the armed-state file codec
  (`read_state`/`stamp` open with `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` and check the descriptor,
  C3/C4; `write_state` refuses an unsafe directory, writes a uniquely named 0600 temp file, fsyncs,
  renames and fsyncs the directory, C5) and `strobe_on`. `libc` is used for flag constants only.
- **`soos-remote`**:
  - `config.rs`: `intruder_alarm` (`Option<bool>`) and `intruder_alarm_threshold` (`Option<i64>`);
    the range is checked even with the feature off, then `password_alerts`, then `ring`, after the
    `ring` check (C20).
  - `intruder.rs`: `attempt_channel` (the alerts intruder sink: lock-screen class only, `try_send`
    into a channel of 32, one rate-gated `attempt dropped` line), `IntruderRuntime` (machine behind a
    poison-recovering `std` mutex, attempt receiver, monotonic epoch, audit gates, `engine_failed`),
    the engine loop (`interval` of 1 s with `MissedTickBehavior::Delay`; per tick: probe seam, state
    file read, kill switch, `Tick`, logind poll while `needs_lock_polling`, actions, ring-end
    detection) and the supervising wrapper (restart after 1 s, give up at 5 panics within 60 s, never
    ends `serve`, C12). The trigger is private and is the only passkey-free start: under `start_lock`
    it preempts a find ring that is playing or stopping (`abort_watcher`, `stop_and_wait` on the
    blocking pool, audit only when the owner was `Find`, C8a), re-checks the kill switch (C8b), aborts
    any left-over find watcher, sets the owner `Intruder` and starts
    `RingRequest::new(ALARM_VOLUME_PERCENT, ALARM_DURATION_S)` on the blocking pool (C8c). Stops run
    under `start_lock` and only while the alarm owns the ring (C9).
  - `ring.rs`: `RingOwner` storage, `set_owner`, `owner`, `clear_owner_if` (compare-then-clear);
    `ring_handlers::run_start` sets `Find` after an accepted start; the find watcher leaves as soon
    as another owner's ring plays and clears `Find` on exit.
  - `alerts.rs`: `setup` gains the intruder sink; `record` collects live attempts when either sink
    exists, under the unchanged `is_pushable` rule; `deliver_live` calls both after the mutex is
    released (C2); `state_and_coverage` for the status.
  - `push.rs`: `AlarmNotice` (saturating `merge`, `is_empty`), `note_alarm`, the pending activity
    notice now holds both notices under the same mutex, `activity_payload_with` (alarm sentences
    first; `intruder_alarms*` present only when the alarm notice is not empty, so `activity_payload`
    keeps its exact bytes, C16).
  - `routes.rs`, `server.rs`, `server/intruder_handlers.rs`: `Route::IntruderAlarm` (`GET|HEAD`,
    fetch-metadata gate, not Funnel-public), the read-only status with the reason priority of §1b.7
    (C14), `IntruderHost` for the server state, the wiring in `serve` (sink before the alerts set-up,
    the `RingRuntime` built before `Shared`, the engine outside `supervised`, awaited for at most
    `RING_RESTORE_DEADLINE_MS` then aborted before `finish_ring`, C13). `AuditGate` became
    `pub(crate)`.
  - `audit.rs`: the fixed intruder alarm lines of §1b.10 (field-less static metadata).
  - `main.rs`: `state_path_next_to(<loaded remote.toml>)` is wired; the engine probe never is (C7,
    C12).
- **`soos-gui`**: `intruder_switch.rs` (`probe_intruder`, `set_intruder_alarm`, `row_subtitle`) and a
  row above the tab content, probed with every feature refresh and shown only while the feature is
  on; disabled as root (C19).
- **Docs**: the ADR and its two cross-references, `Docs/REMOTE_COMPANION.md` (new section 2n, 2c, 2d
  activity notices, 2m one ring at a time and the narrowed deterrent sentence, 2l lost or stolen PC,
  section 5 keys, section 6 status route, section 8 residuals), `Docs/GUI_APPLICATION.md`,
  `Docs/INTRUDER_CRATE.md`, the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`,
  `project-facts.md` (forbid count 16 → 18, a pre-existing drift), matrix ITA5 to ITA20.

## 3. Decisions and deviations

- **C6 instead of stamp detection.** The engine reads the state file every tick and derives `Arm` or
  `Disarm` from the decoded value; `stamp` stays in the API. Audit `armed`/`disarmed source=…` only
  when `armed()` flips and the file names its source; `state unreadable` once per transition.
- **The failure's own `now_us` never moves the floor.** Machine test 3
  (`test_ita7_unlock_resets_count_and_late_attempt_is_before_floor`) feeds a late failure whose wall
  clock is before the floor and expects the following, later, line to stay `BeforeFloor`; applying the
  clock rule to the failure input would lower the floor under it. The clock rule applies to every
  other input with `now_us`, and the engine feeds one every tick.
- **An unlocked read resets only after a locked one.** With the lock `Unknown` (no poll while the count
  is 0), the fresh read made for a lock-screen failure said "unlocked" and moved the floor to now, so
  the failure became `BeforeFloor` and `lock_state_not_reported` could never rise (status test 25,
  `test_ita14_reason_lock_state_not_reported`). `Lock{false}` now resets the count, moves the floor
  and stops a ring only after a `Locked` observation or with a ring in flight; with `Unknown` or
  `Unlocked` the count is already 0 (counting needs `Locked`), so only the floor movement differs.
- **The `version` watch of §1b.6 is not added**: nothing subscribes to it in 1b (the phone card of 1c
  polls).
- **Status without an engine** (feature on but no alerts runtime, impossible through the
  configuration): armed `false`, reason `null`.

## 4. Migrations (reviewed by the auditor)

- **M3** `tests/invariants/src/lib.rs::test_business_crates_forbid_unsafe_code`: `intruder` added, 17
  → 18.
- **M4** `remote_companion_contract::test_rmc_s4_remote_is_a_leaf_crate`: the allowed `soos-*` keys
  of `crates/remote/Cargo.toml` gain `soos-intruder`; every forbidden entry and the "no crate depends
  on `soos-remote`" loop are kept.
- **M5** (added by the tester, not in the spec) `remote_battery_contract::test_rbs_s6_no_new_dependency`:
  the exact dependency set of `crates/remote` gains `soos-intruder`; still exact set equality.
- **Additive literals**: `intruder: soos_remote::config::IntruderConfig::default(),` in the
  `RemoteConfig` struct literals of 11 test files (`alerts_server_tests.rs`, `android_app_tests.rs`,
  `android_push_tests.rs`, `battery_server_tests.rs`, `common/camera.rs`, `common/harness.rs`,
  `lock_screen_reresolve_tests.rs`, `offline_server_tests.rs`, `passkey_visibility_server_tests.rs`,
  `push_server_tests.rs`, `server_tests.rs`); the value is "feature off", so behaviour is identical.

## 5. Tests

The red contract of commit `0821905` is unchanged. `cargo test --locked -p soos-intruder` (27 machine
tests with a 512-case proptest, 16 state-file, 3 strobe), `-p soos-remote --all-features` (every
binary, the intruder engine, status, config and push tests included), the `soos-gui` intruder tests
(`--no-default-features --features system-onnxruntime` on NixOS) and the `ia1b` invariants pass, with
one exception:

- **`test_ita9_real_supervisor_unlock_restores_volume` (test 27) failed first, and the cause was in
  the test (fixed by the tester in 9ba3244: the typos are spaced while idle, the clock moves in 250 ms
  steps and waits in real time for `Ringing`; 10/10 runs; assertions unchanged).** The third typo pairs at once, so the trigger starts while `flush_attempts` then advances the
  rig's manual ring clock by 4.5 s in a few milliseconds of real time. The real supervisor needs about
  75 ms of real time for a start (it fsyncs its restore record), its `guard` sees the clock past
  `START_DEADLINE_MS` (3 s) and answers `StartFailed`. It passes only when `control.start` runs
  synchronously on the runtime thread (verified with a temporary change), which §1b.6 and auditor
  constraint C3 forbid on the single-thread production runtime. The production code keeps
  `spawn_blocking`; the test needs the tester's fix (for example waiting in real time for `Ringing`
  before advancing the manual clock).

## 6. Build timings (`cargo build --locked --timings -p soos-remote -p soos-gui --no-default-features --features soos-gui/system-onnxruntime`, fresh target directory, dev profile, 24 threads)

- **Before** (`8d8a666`, no `soos-intruder`): 44.6 s; critical path ends with `soos-remote` lib
  (6.1 s) → `soos-gui` lib (2.9 s) → `soos-gui` bin (3.2 s).
- **After** (`1d3f5aa`): 41.3 s; same tail, `soos-remote` lib 6.0 s, `soos-gui` lib 2.9 s, `soos-gui`
  bin 3.5 s. `soos-intruder` compiles in 1.1 s (20.1 s to 21.2 s), about 10 s before `soos-remote`
  starts, so it is off the critical path; the difference between the runs is noise.

## 7. Owed

- Host evidence E3 (part 1a) after deployment; a real lock-screen alarm on the owner's host after
  deployment (arm from `soos-gui`, three typos on the quickshell locker).
- Part 1c (phone arm and disarm, `IntruderDisarm`, the card), then PR 2 (vignette) and PR 3 (Legion
  ITE RGB).
- A commented `intruder_alarm` line in `scripts/setup.sh` (§1b.13) was not added; the
  `scripts/install_remote.sh` template carries the commented keys.
