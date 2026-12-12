# Walkthrough 397 — Intruder alarm part 2b: flash until disarm or unlock

- **Date**: 2026-12-12
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-flash-until-disarm`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 2b (§2b.0 to §2b.11) with Revision 8 and the
  status precedence row; owner decision of 2026-12-12 and QF1; audit
  `AI/auditor_constraints_intruder_alarm_2b.md` (C1 to C17)
- **Matrix criteria**: ITA31 to ITA35 (and the migrated ITA26/ITA27 evidence); ADR 2026-12-10
  "Intruder Alarm: Local Lock-Screen Trigger of the Ring Through the New `soos-intruder` Crate",
  amendment "Part 2b, flash until disarm or unlock"
- **Number**: 396 is the last walkthrough on `main` (`396_rlc_view_end_flake.md`).

## 1. Context

Part 2 (walkthrough 320) drew the lock-screen vignette only while the siren played (30 s). The
owner decided on 2026-12-12 that the siren keeps its 30 s, but the flash continues until the alarm
is disarmed or a successful unlock is observed, and (QF1) that the flash starts when the alarm
fires even when the siren cannot play. Disarming never unlocks the PC.

## 2. Change

- **`soos-intruder::machine`** (C1): an orthogonal `flashing` flag, set only in the `failure()`
  branch that returns `Fired`, cleared only by `Disarm` (armed), an armed `Lock{false}`
  (unconditionally, F-4), `SessionGone` (armed) and `KillSwitch{engaged: true}`. Every other input
  keeps it; releasing the kill switch never restores it. `needs_lock_polling` gains `|| flashing`,
  so the unlock that ends a flash is observed. No new `Phase`, no new `Input`.
- **`soos-intruder::alarm_signal`** (C2): signal v2. `ALARM_SIGNAL_VERSION` 2, the new
  `ALARM_SIGNAL_REFRESH_MS` 10 000 and the compile-time `3 × refresh < TTL` assert;
  `AlarmSignal::flashing(since, refreshed)` sets `until = refreshed + 35 000`; `is_live` is bounded
  by `refreshed` (skew 1 s, cap `refreshed + 35 s`), `since` never matters, `v: 1` and its `ringing`
  key are refused by `deny_unknown_fields`.
- **`soos-remote::intruder`** (C3 to C5, C7, C8): `LightState { shown: Option<since>,
  refreshed_ms, closed }`. `sync_light` keeps the Part 2 structure (light mutex first, closed check,
  then `desired = machine().flashing()` under it) and makes at most one light call: `show(now_ms)`
  when the flash begins, `refresh(since, now_ms)` when 10 s passed since the last heartbeat or the
  wall clock stepped back, `clear()` plus the new fixed line `intruder alarm flash ended` when it
  ends. `refreshed_ms` advances even when the write fails (fail-off through the reader TTL). The
  ring owner and the phase are gone from `sync_light`. `FileLight::refresh` writes
  `flashing(since, now)`; its doc now says "at most 135 bytes". The `#[expect(dead_code)]` stub on
  `AlarmLight::refresh` is removed. Start-up clear, `close_light`, `clear_light_final` and
  `trigger` are unchanged: a start failure keeps the flash (QF1), a kill switch found inside
  `trigger` clears it before the sync.
- **Status** (C6): `IntruderSnapshot.flashing`; the pure `state_word(armed, phase, flashing,
  engine_failed)` gives `disarmed`, then `triggered`/`ringing`, then `flashing` (never with
  `engine_failed`), else `watching`. A new unit test `test_ita34_state_word_precedence` covers the
  `triggered` and `ringing` precedence that an HTTP test cannot observe (tester gap 1).
- **Phone card** (C9): the fixed `INTRUDER_FLASHING_TEXT` in the warn banner while
  `state === "flashing"`, Disarm shown, Arm and Stop hidden, polling at `RING_POLL_MS` while visible;
  the hint gains "Disarming stops the alarm; it never unlocks the PC." Text through `setText` only.
- **`soos-gui`** (C10, C11): `probe_intruder_in(remote_toml, uid, runtime_dir, now)` reads the
  signal through `read_user_file_bounded_if` (the shared body of `read_user_file_bounded`, with an
  extra check on the opened descriptor's metadata: owner `uid`, `mode & 0o022 == 0`), at most 257
  bytes, no symbolic link followed, then `parse_alarm_signal` and `is_live`. Any error is
  `flashing: false`. `row_subtitle` shows `SUBTITLE_FLASHING` after the root refusal, the unreadable
  state and the kill switch. `app.rs` passes `validated_runtime_dir` (absolute `XDG_RUNTIME_DIR`, a
  real directory owned by the GUI uid, `mode & 0o077 == 0`, never as root) and the wall clock, only
  at a feature refresh. `probe_intruder` stays `probe_intruder_in(.., None, 0)`.
- **Docs** (C12, C14): `Docs/LOCKSCREEN_WIDGET.md` §12 rewritten for v2 (reader rule, heartbeat,
  warning "until the alarm is disarmed or the PC is unlocked", rollout note, "Disarming never
  unlocks the PC.", the exact §2b.6 part A diff, the dry-test `printf` in v2 form, limits);
  `Docs/REMOTE_COMPANION.md` 2n (flash section, `flashing` status value and precedence, the
  accepted residual "with no runtime directory the status may say `flashing` while nothing is
  drawn", #706, v2 signal line, card texts); `Docs/INTRUDER_CRATE.md` (the flash flag, signal v2);
  `Docs/GUI_APPLICATION.md` (the subtitle and the probe); ADR amendment; matrix ITA31 to ITA35.
  `/etc/nixos` is not touched: the coordinator applies the part A diff to `monoLockQml` after merge.

## 3. Test migrations (§2b.9) — bookkeeping rows

The §2b.9 table lists every migrated test. Its note names two more, recorded here as explicit rows
(auditor bookkeeping note); both were migrated by the tester in `2de76ed` and no test was changed in
this phase:

| Test | Why it changes | New assertion |
|---|---|---|
| `crates/remote/tests/it/intruder_engine_tests.rs`: `test_ita14_no_ring_runtime_is_visible_and_pushes_silent` | a fire without a `RingRuntime` now flashes (QF1) | `state: "flashing"` (the silent push and the other assertions kept) |
| `crates/remote/tests/it/intruder_followup_tests.rs`: `test_ita25_trigger_reports_failure_when_our_ring_never_stops` | a fire whose siren never starts now flashes (QF1) | `state: "flashing"` (the failure report kept) |

## 4. Verification

- `cargo test --locked -p soos-intruder --all-features`: all pass (machine 33, alarm signal 16,
  …); `crates/intruder/tests/machine_tests.proptest-regressions` is byte-identical to `main` (C16).
- `cargo test --locked -p soos-remote --all-features`: all pass, including the 122 `intruder_`
  integration tests and the new `test_ita34_state_word_precedence`.
- `cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime --test
  intruder_switch_tests`: 12 pass.
- **Flakiness run (C15)**: the C15 command (`intruder_light_tests intruder_status_tests intruder_engine_tests intruder_followup_tests intruder_phone_tests`) ran 20 times in a row: 20 of 20 green, 103 passed and 0 failed each time (16.59 s to 16.62 s per run).
- Invariants (`-- intruder remote ring matrix walkthrough decision`): every Part 2b invariant
  passes; the remaining failures are the pre-existing NixOS host failures, identical by name to
  the baseline.
- Host evidence E9, E10 and E11 (§2b.7) is pending on the owner's host after the snippet update.
