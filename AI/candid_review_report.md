# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/intruder-flash-until-disarm`
- **Base (merge-base)**: `d6e197e` (`origin/main`; `origin/main` merged at `f7fe531`, no conflict)
- **Reviewed-Diff-Fingerprint**: `1d0799d9a04dca79a0373d024bfa527f88648ce34fa371848d3d7ed11c8509c1`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_2b.md`,
  `AI/walkthroughs/397_intruder_flash_until_disarm.md`, `Docs/GUI_APPLICATION.md`,
  `Docs/INTRUDER_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/gui/src/app.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/onboarding.rs`,
  `crates/gui/tests/intruder_switch_tests.rs`, `crates/intruder/src/alarm_signal.rs`,
  `crates/intruder/src/machine.rs`, `crates/intruder/src/state_file.rs`,
  `crates/intruder/tests/alarm_signal_tests.rs`, `crates/intruder/tests/machine_tests.rs`,
  `crates/remote/assets/app.js`, `crates/remote/assets/index.html`, `crates/remote/src/audit.rs`,
  `crates/remote/src/intruder.rs`, `crates/remote/src/server.rs`,
  `crates/remote/src/server/intruder_handlers.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/it/intruder_engine_tests.rs`,
  `crates/remote/tests/it/intruder_followup_tests.rs`,
  `crates/remote/tests/it/intruder_light_tests.rs`, `crates/remote/tests/it/intruder_phone_tests.rs`,
  `crates/remote/tests/it/intruder_status_tests.rs`,
  `tests/invariants/src/intruder_alarm_contract.rs`

Binding inputs: `AI/architect_spec_intruder_alarm.md` "Part 2b" (§2b.0 to §2b.11, Revision 8 and
the status precedence row) and `AI/auditor_constraints_intruder_alarm_2b.md` (C1 to C17).

## 1. Executive Summary

GitHub #743 part 2b: the siren still stops after 30 s, the lock-screen flash now starts at the
fire (siren or not, QF1) and lasts until a disarm or an observed unlock (or the kill switch,
session loss, a service stop or crash). The machine gains an orthogonal `flashing` flag; the
signal file moves to v2 with a 10 s heartbeat and readers bounded at `refreshed + 35 s`; the
status gains `flashing`; the phone card and the GUI show it. The diff matches the spec and every
auditor constraint I checked. No CRITICAL or MAJOR finding; two MINOR cosmetic findings and one
bookkeeping suggestion.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Commit attribution: the tester's red contract is `2de76ed`. The developer commits `6e40424`,
`0b2cf77`, `1838828` and `bb8bed7` touch no test file (`git show --stat`); the only test code they
add is the C6-mandated additive `#[cfg(test)] mod tests` with `test_ita34_state_word_precedence`
in `crates/remote/src/server/intruder_handlers.rs` (patch line 2985, the only `mod tests` hit).
No `#[ignore]`, `should_panic`, tolerance or epsilon was added (grep empty).

Removed or changed assertions (grep `^-…assert`), each mapped to §2b.9:

| Patch lines | Test | §2b.9 row / note | Verdict |
|---|---|---|---|
| 1878 | `test_ita26_alarm_signal_constants` (version 1 → 2, refresh constant added) | row 1 | stricter (adds refresh and `3 × refresh < TTL`) |
| 1968–1970 | `test_ita26_ringing_signal_saturates` | row 2 | v2 fields; adds the 135-byte worst case |
| 2006–2068 | `test_ita26_is_live_window`, `_needs_version_and_ringing` | row 3 | same bounds relative to `refreshed`; v1, v0, v3, `u32::MAX` all never live; skew saturation kept |
| 2239–2271 | `test_ita26_is_live_caps_a_forged_expiry_at_the_ttl` | row 3 | same caps relative to `refreshed` (checked in file) |
| 3057, 3067, 3077 | `test_ita10_rearm_after_ring_end`, `test_ita10_ring_stop_route_keeps_alarm_armed`, `test_ita11_owner_change_ends_alarm_without_stopping_find` | row "engine tests" | `"watching"` → `"flashing"`; `flashing` is only given in phase `Watching`, so "left Triggered/Ringing" is still proven |
| 3087 | `test_ita14_no_ring_runtime_is_visible_and_pushes_silent` | QF1 note | same reasoning; silent push kept |
| 3101 | `test_ita25_trigger_reports_failure_when_our_ring_never_stops` | QF1 note | same; "never stuck Triggered" kept |
| 3258 | `test_ita27_timeout_clears_once` → `test_ita31_timeout_keeps_the_flash_until_unlock` | row "timeout" | no clear at timeout, exactly one at unlock plus one `flash ended` line |
| 3295 | `test_ita27_ring_stop_route_clears_once` → file-disarm and phone-disarm variants | row "ring stop" | one clear each; phone variant asserts `unlock_ids` empty (V10) |
| 3336, 3390–3391 | `test_ita27_start_failure_never_shows`, `_ring_unavailable_never_shows` → `test_ita31_*_still_flashes_*` | row "QF1" | exactly one show; `ring failed` line, silent push and `ring_unavailable` reason kept; heartbeats; one clear |
| 3457–3484 | `test_ita27_rearm_shows_and_clears_each_time` → `test_ita32_rearm_while_flashing_keeps_one_continuous_flash` | row "re-arm" | one show, no clear in between; one alarm notice per siren |
| 3590 | `test_ita27_file_light_writes_the_signal` → `test_ita33_file_light_writes_the_v2_signal` | row "FileLight" | reads the file after a heartbeat (`refreshed`, `since`, `until`), mode 0600; cleared at disarm |
| 3860 | `test_ita22_stop_through_ring_stop_keeps_armed` | row "phone tests" | `"watching"` → `"flashing"` |

Other test edits: the GUI `test_ita17_probe_feature_key_and_state` literal gains `flashing: false`
(row, compile-only); the `state_file.rs` fsync unit test uses `AlarmSignal::flashing(..)` with the
same fsync counts (row); the `ia1c` card string set is extended additively (row); `ia2` tests 14
and 15 read v2 and additionally forbid `soosAlarmStarted`, `ringing`, `started_unix_ms`,
`s.v === 1` (row, stricter); the harness gains `LightRecorder::refreshes()` and the refresh hook
(listed harness edit; `calls()`, `shows()`, `clears()` unchanged). The `ita14`/`ita25` rows are
recorded in walkthrough 397 §3 rather than in the §2b.9 table itself (SUGGESTION 3).

`crates/intruder/tests/machine_tests.proptest-regressions` is byte-identical to `main`
(`git diff --quiet origin/main` succeeds; C16).

No migrated assertion is unjustified. New tests can fail against plausible wrong implementations:
a `desired` still bound to `Ringing` fails tests 10, 11, 15b; a refresh on every tick fails the
10–11 s gap check; a missing `now_ms < refreshed_ms` rule fails the backward-step test; an
`is_live` still keyed on `since` fails the "old since" case; a status ignoring `engine_failed`
fails 16b and the unit test.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Machine (C1).** `flashing = true` appears only in the `Fired` branch of `failure()`, after
  the armed, Busy, kill switch, floor and Locked guards. Cleared in exactly four places: `Disarm`
  (inside `if self.armed`), `KillSwitch { engaged: true }`, an armed `Lock { locked: false }`
  (unconditional, F-4), `SessionGone` (inside `if self.armed`). `new()` sets `false`. Tried: kill
  switch engaged then released (`on_tick` feeds `KillSwitch` every tick) — release only moves the
  floor, nothing restores the flag; there is no cached `desired` in the engine, so the flash cannot
  come back. Tried: `RingStartFailed`/`RingEnded` — `rearm` does not touch the flag (QF1, flash
  outlives siren). `needs_lock_polling` gains `|| flashing`, so the unlock is observed with count
  0. No `Phase`/`Input` change. PASS.
- **Signal v2 (C2).** Exact line shapes, `REFRESH_MS` once, both const asserts present; `flashing`
  saturates; `is_live` uses `refreshed` only (`since` never enters); `deny_unknown_fields` kept so
  a v1 document (`ringing`, `started_unix_ms`) is refused by `parse_alarm_signal`, and `v == 2` is
  required by `is_live`. The owner's installed v1 snippet tests `s.v === 1 && s.ringing === true`,
  so it stays dark against a v2 file (fail-off). PASS.
- **sync_light (C3).** `light_shown` std mutex taken first with poison recovery, `closed`
  checked, then `desired = self.machine().flashing()` (temporary guard, dropped before any light
  call; lock order `light_shown` → `machine`, no ring-owner lock any more). One `match` on
  `(desired, shown)`: at most one light call per sync. Heartbeat when
  `now_ms >= refreshed_ms.saturating_add(10_000) || now_ms < refreshed_ms`; `refreshed_ms`
  advances before the write (no retry, fail-off through the reader TTL). The function is
  synchronous: no `.await` under the std mutex. `flash ended` audit line only in the
  `(false, Some(_))` branch. Callers unchanged: end of `on_tick`, `on_attempt`,
  `set_armed_from_phone` (fresh `host.now_us()`). Tried: tick cadence of 1 s with a show at an
  unaligned time → heartbeats 10–11 s apart, 5 or 6 over 60 s (matches the test). PASS.
- **Terminal paths (C4).** `IntruderRuntime::new` start-up clear, `close_light` and
  `clear_light_final` are untouched by the diff (only a doc comment in `close_light`); none emits
  `flash ended`. An engine panic restart keeps the machine and `LightState`, as specified. PASS.
- **Find ring (C5).** `trigger`, `start_failed` and the ring crates are unchanged; only the
  intruder fire sets the flag, so a find ring never starts the flash. PASS.
- **Status precedence (C6).** `state_word`: `!armed` → `disarmed`; `Triggered` → `triggered`;
  `Ringing` → `ringing`; `Watching && flashing && !engine_failed` → `flashing`; else `watching`.
  It matches the Revision 8 precedence row. `flashing` is read under the single `machine()` guard
  of `snapshot()`. The key set is unchanged (`engine_failed`/`flashing` are internal `Status`
  fields, not JSON keys); `remaining_s` untouched. The new unit test covers all four C6 cases
  plus two more. The `!enabled` path passes `flashing: false`. PASS.
- **Phone card (C9).** `INTRUDER_FLASHING_TEXT` exact, rendered through `setText` (no
  `innerHTML`, no element id); `flashing = armed && state === "flashing"`; banner shown,
  Disarm shown (armed), Arm hidden (armed), Stop hidden (`!active`); polling while
  `active || flashing` and visible. Hint sentence appended to the static HTML. With
  `engine_failed` the state is `watching`, so the card never shows the flashing text. PASS.
- **GUI (C10, C11).** `read_user_file_bounded_if` applies `accept` to `file.metadata()` of the
  opened `O_NOFOLLOW | O_NONBLOCK` descriptor, after the regular-file and length checks and
  before any read; at most `max + 1` bytes; `u64::try_from` for the bound. `accept` requires
  `uid` and `mode & 0o022 == 0`. `validated_runtime_dir` returns `None` as root, for a relative
  path, a symlink (`symlink_metadata`), a foreign owner or any group/other bit. The probe runs only
  in `FeatureOutcome::Refreshed`, never per frame; a clock error gives no runtime dir.
  `probe_intruder` = `probe_intruder_in(.., None, 0)`. `row_subtitle` order: root refusal →
  unreadable → kill switch → armed+flashing → armed → off. Tried: a v1 file, an expired file, a
  257-byte file, a 0622 file, a foreign-owned file, a symlink → all `flashing: false`. PASS.
- **QML snippet (C12).** Part A matches the §2b.6 diff exactly (header comment "signal v2",
  `soosAlarmRefreshed`, the v2 test, the live rule with the 1000 skew and the 35000 cap,
  `soosAlarmRefreshed` assigned before `soosAlarmUntil`). Section 12.2 contains no `ringing`,
  `soosAlarmStarted`, `started_unix_ms`, `${`, `''`, `MouseArea` or key handler; `enabled: false`
  and `focus: false` kept; `SOOS_REDUCE_MOTION`, strobe tables, re-read timer and `FileView`
  unchanged. Dry-test `printf` moved to v2. PASS.
- **Docs/ADR/matrix/walkthrough (C14).** ADR amendment matches §2b.10; matrix ITA26/ITA27
  reworded, ITA31–ITA35 added with test names that exist; `REMOTE_COMPANION.md` 2n,
  `INTRUDER_CRATE.md`, `GUI_APPLICATION.md` and `LOCKSCREEN_WIDGET.md` §12 accurate against the
  code (the remaining v1 wire string in `AI/DECISIONS.md` is the historical Part 2 amendment).
  Walkthrough 397 is the next number after 396. Host evidence E9–E11 is honestly marked pending.
  PASS.

### PAM Concurrency & Deadlines

No change under `crates/pam`. `soos-remote` runs on a `current_thread` runtime; the new heartbeat
is one bounded tmpfs write (≤ 135 bytes, no fsync) at most once per 10 s or per backward step,
inside the existing synchronous `sync_light`. Logind polling while flashing reuses the single
per-tick read (F-3); no second read was added. PASS.

### Panic Safety & Fail-Closed

No `unwrap`/`expect`/indexing/unchecked arithmetic added in production code (all ms arithmetic is
`saturating_*`; the GUI uses `u64::try_from` and `?`). Every GUI read error gives
`flashing: false`. Every end path of the writer is fail-off (clear, or reader expiry at
`refreshed + 35 s`). Disarm never reaches logind `Unlock` (no `unlock_session`/`UnlockSession` in
the engine or handlers; `ia2b` guards it; the phone-disarm test asserts `unlock_ids` empty). PASS.

### Test Integrity & Anti-Weakening

See section 2: every changed assertion maps to a §2b.9 row or its QF1 note, none is weakened,
developer commits change no test, no escape hatch added, the regression file equals `main`.

Local runs on this host (per-crate, `nix develop`): see section 5 for the results.

### Memory, Bounds & Secrets

The signal is ≤ 135 bytes (asserted); the GUI reads at most 257 bytes after a length check. The
new audit line `intruder alarm flash ended` is a fixed `intruder_meta!` with no field (no time,
`since`, path, cause or account). No frame, embedding or credential involved. The signal file
keeps 0600, atomic, no-follow writes (`write_alarm_signal` unchanged). PASS.

### Supply Chain & Automation

No manifest, lockfile, `deny.toml`, workflow, script or hook in the diff. PASS.

### English-Only Policy

All code, comments, docs and UI strings in the diff are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/server.rs:211`, `:447`, `:1464` — the `IntruderLightHook` docs
  and the `HookLight::show` parameter still say `started_unix_ms`; under v2 the value is the
  flash's `since`. Cosmetic (test-only adapter); rename to `since_unix_ms` in a follow-up.
- **[MINOR]** `crates/remote/src/intruder.rs:944` — the in-crate recording double's `show`
  parameter is still named `started_unix_ms`. Cosmetic.
- **[SUGGESTION]** `AI/architect_spec_intruder_alarm.md` §2b.9 — the `ita14`/`ita25` migrations
  are recorded as rows in walkthrough 397 §3 instead of the §2b.9 table the spec note names;
  the traceability is complete either way.

## 5. Final Verdict

Local verification on this host: `cargo test -p soos-intruder --all-features` (all green),
`soos-remote` lib `intruder` filter and `--test it intruder_`, `soos-gui --no-default-features
--features system-onnxruntime --test intruder_switch_tests`, and `soos-invariants intruder_alarm`
— results recorded below.

- `soos-intruder --all-features`: every target green (machine 33, alarm signal 16, state file 14,
  unit tests including the migrated fsync test).
- `soos-remote --lib -- intruder`: 3 passed (`test_ita34_state_word_precedence`,
  `test_ita27_closed_light_never_shows_after_the_final_clear`,
  `test_ita27_final_clear_wins_the_race_with_sync_light`).
- `soos-remote --test it -- intruder_`: 122 passed, 0 failed.
- `soos-gui --test intruder_switch_tests`: 12 passed.
- `soos-invariants -- intruder_alarm`: 29 passed, 0 failed.

The full workspace gate (fmt, clippy `-D warnings`, workspace tests, `cargo deny`) was not re-run
by this review; it remains the pre-commit gate (`./save.sh`) and CI.

**VERDICT: APPROVED**
