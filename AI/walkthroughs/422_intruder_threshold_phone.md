# Walkthrough 422 — Intruder alarm: set the threshold from the phone

GitHub #839 (Linear SOOS-62). Branch `feat/intruder-threshold-phone`. Spec
`AI/architect_spec_intruder_threshold_phone.md` revision 2, audit
`AI/auditor_constraints_intruder_threshold_phone.md` (C1 to C21), ADR 2026-12-14 "Phone-Set Intruder
Alarm Threshold", matrix ITA64 to ITA70. Follows walkthrough 421.

## 1. What the owner asked

The phone card shows the threshold (the number of wrong lock-screen passwords that fires the alarm,
1 to 10, default 3) and can change it. The value survives restarts, applies to the next failure
without a restart, needs at least the protection of a disarm, and the GUI and the docs show the
value in use and where it comes from.

## 2. Where the value lives (`soos-intruder`)

- New module `threshold_file`: `remote-intruder-threshold.json` next to `remote.toml`,
  `{"v":1,"threshold":N,"changed_unix_ms":…,"by":"phone"}`, at most 128 bytes, unknown fields
  refused, a value outside 1 to 10 is `Malformed` (never clamped).
- `read_threshold` shares the open, fstat and bounded-read body of `read_state`, extracted as
  `read_owned_bounded` in `state_file.rs` (same error order: owner, mode, size). `write_threshold`
  takes a `Threshold` and calls the shared atomic writer with fsync of the file and the directory.
- `effective_threshold(config, file)` is the precedence rule D-1: a valid file wins (`Phone`), a
  missing file gives the `remote.toml` value, an unreadable one too, flagged.
- `IntruderMachine::threshold()` and `set_threshold(t)` (D-4): store `t`; while Watching a count at or
  above `t` becomes `t - 1` (`saturating_sub`); never an action. A lowered threshold already reached
  fires at the next failure; a ring in progress is untouched.

## 3. The service (`soos-remote`)

- Engine: `IntruderRuntime` keeps the `remote.toml` value (`config_threshold`) and derives the
  threshold path from the state file's directory. `sync_threshold` reads the file (synchronous,
  bounded, like `read_armed`) at start-up (no `changed` line), on every tick after the state-file
  sync, and in the phone API after its re-read. One WARN per unreadable transition; a change the
  engine did not make gives `intruder alarm threshold changed source=file|remote_toml threshold=N`.
  The status reports the machine's threshold, so `threshold` is now the effective value.
- `set_threshold_from_phone`: the transition lock within `INTRUDER_ROUTE_LOCK_WAIT_MS`, the re-read of
  both files, `threshold_unchanged` only when a readable phone file already holds the value,
  otherwise the write on the blocking pool (`spawn_blocking`), then `set_threshold` and `sync_light`.
- Routes: `POST /api/auth/intruder-alarm/threshold/options` and `POST /api/intruder-alarm/threshold`
  with the purpose `ChallengePurpose::IntruderThreshold` (its own pool arms and its own cap arm). The
  disarm and threshold routes now share one gate function `passkey_step` in
  `server/intruder_handlers.rs` (CSRF, enabled, runtime, `rp_id`, body, host, lockout, bounded body,
  strict decode, an uncounted check, the assertion of the route's purpose, the counter) and one
  options function; the disarm keeps its gates, words and refusal line. The threshold check
  (`Threshold::new`) runs after the decode and before the assertion: `400 threshold_out_of_range`
  is neither counted nor consuming.
- Audit: `intruder alarm threshold set source=phone path=… credential=… threshold=N` (the audit
  writer gained a three-field arm), the two `changed` lines, the unreadable WARN, and the rate-gated
  `intruder alarm threshold refused path=…`.
- Size: `crates/remote/src` grows by **+260 net lines** (`git diff --numstat` against `main`
  3376ac05; 20,192 → 20,452 lines), the budget of C21, helped by the shared gate function.
- Card: a class-only row (`.intruder-threshold-row`, a `<label>` around the `.intruder-threshold`
  select with ten static options, `.intruder-threshold-save`, the hint), `saveIntruderThreshold`
  with `getAssertion(options.body, true)` and `PASSKEY_PROMPTS.intruderThreshold`; polling never
  overwrites a choice not saved yet; fixed English feedback through `textContent`.

## 4. The GUI (`soos-gui`)

`probe_intruder_in` reports the effective threshold; `probe_intruder_threshold` adds its origin and
the row shows `threshold_line` as a second detail line ("Threshold: 4 wrong passwords, set from the
phone (remote.toml: 3)." and the other texts of spec §6). The GUI never writes the threshold file.

## 5. Tests and gate

- Per crate: `soos-intruder` all green (ITA64 to ITA66); `soos-gui` `intruder_switch_tests` green
  (ITA70, run with `--no-default-features --features system-onnxruntime,readme-capture` on the NixOS
  host); invariants `ia839`, `ia1c`, `rdb_s2` and the remote-companion contracts green.
- `soos-remote`: every test green except `test_ita67_threshold_gates`. Its `no_rp_id` rig cannot be
  built: the shared harness always writes `ring = true`, and `parse_config` refuses `ring` without
  `rp_id` (`RingRequiresRpId`, pinned by `ring_config_tests` and `intruder_config_tests`). The
  production gate it targets (step 4, `403 passkeys_not_configured`) is implemented; the harness
  needs a tester fix (for example, clear `config.auth.rp_id` after the parse instead of omitting
  it from the text). Tests are contracts; none was changed.
- Full gate: see the PR body for the measured figures and the comparison with the host baseline.
- Nothing audible: the remote suites use the scripted `AlarmControl` double, paused time and temp
  directories; no real alarm, siren, light or host state file was touched.

## 6. Next

- The tester fixes the `no_rp_id` harness of `test_ita67_threshold_gates` (above).
- Owner ruling F3 of 2026-12-14: the **next #671 extraction of `soos-remote`** comes in the PR right
  after this one (`soos-remote` `src/` is past the 20,000-line threshold; ADR 2026-12-12 "Offline
  History and Lock-Screen Resolution Join the Tokio-Free Crates" names the next cuts).
- Possible follow-up: a phone or GUI "reset to remote.toml" button (out of scope; deleting the file
  does it today).
