# Walkthrough 320 — Intruder alarm part 2: the lock-screen vignette

- **Date**: 2026-12-11
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-vignette`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 2 (§2.1 to §2.9) as revised by Revisions 5,
  6, 7 and 7b; audit `AI/auditor_constraints_intruder_alarm_2.md` (C1 to C18, with C17 option (a))
- **Matrix criteria**: ITA26 to ITA30; ADR 2026-12-10 "Intruder Alarm: Local Lock-Screen Trigger of
  the Ring Through the New `soos-intruder` Crate", amendment "PR 2, screen vignette"
- **Number**: 319 is part 1c (`319_intruder_alarm_phone.md`), the last one on `main`.

## 1. Context

Parts 1a to 1c (#744, #745, #748) made the PC ring when an armed alarm counts wrong passwords on the
lock screen. Part 2 makes the lock screen itself show it: `soos-remote` writes a runtime signal file
while the alarm rings, and a documented quickshell snippet draws a red strobing edge vignette from
it. Everything else of the light (`soos-lockstatus`, `soos-lock-widget`, hyprlock, the PR 3 RGB
adapter) stays a follow-up.

## 2. Change

- **`soos-intruder::alarm_signal`** (new module, std fs only, no new dependency): the five constants
  with the line shapes the invariants read as text, `AlarmSignal::{ringing, idle, is_live}`,
  `parse_alarm_signal` (256-byte bound before `serde_json`, unknown fields refused) and
  `write_alarm_signal`. `is_live` is `v == 1 && ringing && started − 1000 <= now < until && now <
  started + 35000`, all saturating (C5, C17).
- **`soos-intruder::state_file`**: the temp-file, rename and directory code of `write_state` became
  the private `write_atomic_owned(dir, name, uid, bytes, Durability)` (C1). The temp name is built
  from the written name (C2). `Synced` fsyncs the temp file and the directory exactly as before;
  `Volatile` skips both. The `cfg(test)` fsync counter is incremented next to each real `sync_all`
  (C4).
- **`soos-remote::intruder`**: the `AlarmLight` trait and `FileLight` (a synchronous write under the
  light mutex, no retry, one rate-gated `intruder alarm light failed` line on error; C11). The state
  `LightState { shown, closed }` lives in one mutex. `sync_light` takes that mutex first, returns
  when closed, then computes `desired = phase Ringing && owner Intruder` under it and shows or clears
  only on a change (C6, C7). It runs at the end of `on_tick`, and on every return of `on_attempt`
  and `set_armed_from_phone` after the transition lock was taken, through the inner functions
  `attempt_locked` and `set_armed_locked` (C8). `close_light` closes and clears once after the final
  `stop_owned(Shutdown)` of `run_engine` and on the `engine_failed` path of `supervise` (C9);
  `clear_light_final` closes and clears unconditionally and never takes the transition lock (C10).
  `IntruderRuntime::new` clears the light once (start-up crash recovery).
- **`soos-remote::server`**: `intruder_light` picks the test hook (adapter `HookLight`, which calls the
  hook and never `.show(`; C13) over `FileLight::new(dir, file_owner_uid)`; `serve` calls
  `clear_light_final` right after `finish_ring` on `Ok` and `Err`. `with_intruder_light_hook` is
  `#[doc(hidden)]`.
- **`soos-remote::audit`**: the field-less `WARN intruder alarm light failed` (C12).
- **`main.rs`**: `with_intruder_light_dir(dir)` from `ring_runtime_dir(uid)` only; the light hook and
  the engine probe are never wired there (C12).
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` section 12 (the warning first, the file and its reader rule,
  parts A, B and C, how to plug them into any quickshell locker and into the owner's `mono-lock`
  scene, the dry check, the limits), `Docs/REMOTE_COMPANION.md` section 2n (vignette paragraph, audit
  line), `Docs/INTRUDER_CRATE.md` (§4a `alarm_signal`), the ADR amendment, matrix ITA26 to ITA30.

## 3. Decisions and deviations

- **Terminal paths (auditor ambiguity 2, F-1).** §2.3 items 2 and 3 asked for a `sync_light` after the
  final `Shutdown` stop, but `stop_owned` leaves the machine `Ringing` and the owner `Intruder`, so
  `desired` stays true and nothing would clear. As C9 requires, a private `close_light` takes the
  light mutex, returns when already closed, otherwise sets `closed`, drops `shown` and clears. The
  machine is not stepped and the owner is not touched, so the audit lines and the status are
  unchanged. It also closes the `engine_failed` path for good (F-2: no engine runs again).
- **Forged expiry (C17).** Option (a), the owner's choice: both readers cap the window at
  `started + 35 s`. The Rust rule is pinned by `test_ita26_is_live_caps_a_forged_expiry_at_the_ttl`,
  and the QML `soosAlarmLive()` by the `ia2` needle `now < soosAlarmStarted + 35000`. V2 now reads
  "at most 35 s per write", which is true for both readers.
- **`write_state` and non-UTF-8 names.** The shared helper takes the file name as `&str`.
  `write_state` maps a non-UTF-8 file name to `Io`. Its only path is `STATE_FILE_NAME` next to
  `remote.toml`, so nothing changes in practice.
- **Photosensitivity (Q9, V6).** The strobe stays the default. The limit is recorded in the doc
  section (which opens with it), in `Docs/REMOTE_COMPANION.md` and in the ADR amendment. The mitigation
  is `SOOS_REDUCE_MOTION=1` in the locker's environment (a 1 Hz pulse, 500/500 ms).

## 4. Tests

- Contract (commits `12c2362` and `5718c85`) unchanged: `alarm_signal_tests.rs` 14/14, unit test 5b,
  `intruder_light_tests.rs` 19/19 (8(h') runs about 16 s in real time), unit tests 8(h'') and
  8(h'''), `ia2` invariants 6/6.
- `cargo test --locked -p soos-intruder`: every suite green. `cargo test --locked -p soos-remote
  --all-features`: 775 passed, 0 failed.
- Clippy `-D warnings --all-targets --all-features` on `soos-intruder`, `soos-remote` and
  `soos-invariants`; `cargo fmt --all -- --check`.

## 5. Host evidence (pending on the owner's host, after the merge)

The coordinator applies the snippet to the owner's `mono-lock` scene after the merge. Until then
these items are open:

- **E5**: the dry check of section 12.3 on the scene, with photos or a video of the on and off
  frames, and the password field still working while it flashes.
- **E6**: a real alarm (3 typos), with the vignette visible within about 1 s and gone at unlock.
- **E7**: `qmllint` against the installed quickshell 0.3.1 on the scene with parts A, B and C. The
  expected result is one "Unqualified access" warning (`root.…` inside the inline `component
  AlarmVignette`, the same pattern as the working `Face` component), with no other warning and no
  error.
- **E8**: with `export SOOS_REDUCE_MOTION=1` in `monoLockDaemon`, the dry check shows the 1 Hz pulse.

## 6. Follow-ups (not in this PR)

`soos-lockstatus` `alarm` field (with `parse_alarm_signal` and `is_live`), the `soos-lock-widget`
vignette, a hyprlock approximation, the PR 3 Legion RGB adapter (the `Option` light becomes a
list), and an optional Nix helper that ships the QML parts as files.
