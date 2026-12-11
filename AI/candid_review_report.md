# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/intruder-vignette`
- **Base (merge-base)**: `origin/main` merge-base of `feat/intruder-vignette` (commits `987b1cc`..`4d7fe21`)
- **Reviewed-Diff-Fingerprint**: `97dbd6e8cd4080e4a7e13fa081ec4f04a1a08ead20149c09f5411a102ce7ab5c`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_intruder_alarm.md`,
  `AI/auditor_constraints_intruder_alarm_2.md`, `AI/walkthroughs/320_intruder_alarm_vignette.md`,
  `Docs/INTRUDER_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/intruder/src/alarm_signal.rs`, `crates/intruder/src/lib.rs`, `crates/intruder/src/state_file.rs`,
  `crates/intruder/tests/alarm_signal_tests.rs`, `crates/remote/src/audit.rs`, `crates/remote/src/intruder.rs`,
  `crates/remote/src/main.rs`, `crates/remote/src/server.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/intruder_light_tests.rs`, `tests/invariants/src/intruder_alarm_contract.rs`

## 1. Executive Summary

GitHub #743 part 2 (lock-screen vignette). `soos-remote` writes `$XDG_RUNTIME_DIR/soos-intruder-alarm.json`
while the intruder alarm rings, through a single sync point (`sync_light`) and a closed flag, and a
documented quickshell snippet (`Docs/LOCKSCREEN_WIDGET.md` §12) draws a red edge vignette from it. The
diff matches spec Part 2 (Revisions 5 to 7b) and auditor constraints C1 to C18, with C17 option (a)
(both readers cap liveness at `started + 35 s`). No CRITICAL or MAJOR finding. Two MINOR and one
SUGGESTION item, none blocking.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Test files touched: `crates/intruder/tests/alarm_signal_tests.rs` (new), `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/intruder_light_tests.rs` (new), `tests/invariants/src/intruder_alarm_contract.rs`, plus the
  inline `#[cfg(test)]` modules `state_file.rs` (5b) and `intruder.rs::light_tests` (8(h''), 8(h''')).
- Removed or changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): none in code (the only
  hits are prose in the auditor file).
- Ownership check: `git diff --stat 5718c85..HEAD` on test paths is empty, and the developer commits
  `405a0b8`, `fd35cde`, `cbcf922`, `4d7fe21` touch only `crates/*/src` production code (the one `#[cfg(test)]`
  line added is the `count_fsync` helper next to the real `sync_all`, C4), docs and AI files. All tests come
  from the tester commits `12c2362` and `5718c85`. No test weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Signal write (`write_atomic_owned`, `Durability::Volatile`): directory re-checked each write (uid, `0o022`),
  temp `.{name}.{pid}.{nanos}.{attempt}.tmp` `create_new` + 0600 + `O_NOFOLLOW`, uid/mode re-checked on the
  fd, rename over the path (a planted symlink is replaced, never followed), temp removed on any error, no
  fsync of file or directory for Volatile. PASS.
- `write_state` (C1): same checks, still `Synced` (file fsync, rename, directory fsync, `Io` on directory
  fsync failure with the complete file in place). Behaviour deltas: a non-UTF-8 or missing file name now
  maps to `Io` and is checked before the directory check, and the temp name now derives from the real file
  name. Every production path is `STATE_FILE_NAME`, so no practical change (noted in walkthrough 320 §3). PASS.
- Find-my-PC ring: `desired = machine Ringing && ring.owner() == Some(Intruder)`; a find ring (owner
  `FindMyPc`) or a failed start never shows; a pre-emption clears on the next sync. PASS.
- End paths: `on_tick` ends with `sync_light` after `detect_ring_end` (timeout, `/api/ring/stop`, unlock,
  kill switch, session gone); `on_attempt` and `set_armed_from_phone` sync on every return after the
  transition lock via `attempt_locked` / `set_armed_locked` (C8; the two `Unavailable` returns skip it as
  allowed); `close_light` after `stop_owned(Shutdown)` in `run_engine` and on `engine_failed` (C9);
  `clear_light_final` in `serve` after `finish_ring`, reached on both `Ok` and `Err` (C10); unconditional
  `clear()` in `IntruderRuntime::new` (start-up recovery). Scenario tried: engine aborted by the
  `RING_RESTORE_DEADLINE_MS` timeout before `close_light` → `clear_light_final` still clears. Scenario: a
  phone request arriving after server exit → `closed` returns early. PASS.
- `main.rs` wires only `with_intruder_light_dir(ring_runtime_dir(uid))` (absolute, owned, `0o077 == 0`);
  never the light hook or the probe; `file_owner_uid` is `getuid()`. PASS.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. In `soos-remote`: `sync_light`, `close_light`, `clear_light_final` are
  synchronous with no `.await` under the `light_shown` std mutex; lock order light → machine (temporary guard
  in the `desired` expression) → ring owner; no caller holds a machine guard when calling them; no transition
  lock in `clear_light_final`. The only blocking work on the current-thread runtime is one < 128-byte tmpfs
  write + rename without fsync (C11). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in production; poisoned mutexes recovered with `into_inner`; serialization
  and write errors map to `StateFileError`; a light failure never changes the machine, ring, push or status
  (ITA28). Nothing here touches authentication results. PASS.

### Test Integrity & Anti-Weakening
- See §2. Contract tests can fail against plausible wrong implementations (forged-expiry cap, closed-flag
  race barrier, fsync counter next to real `sync_all`, symlink target unchanged). Reviewer re-run:
  `cargo test -p soos-intruder`, `-p soos-remote --test intruder_light_tests`, `--lib light_tests`,
  `soos-invariants ia2`: all green (alarm_signal 14/14, intruder_light_tests 19/19 in 16.5 s, light unit
  tests 2/2, ia2 contracts 6/6). The one `ia2`-filter failure,
  `setup_deps_contract::test_srd_ia2_ia3_alarm_turned_off_without_its_prerequisites`, panics in
  `bash_path()` ("bash available"): this NixOS host has no `/bin/bash` or `/usr/bin/bash`; the file is
  untouched by this diff (pre-existing host limitation, passes on CI). PASS.

### Memory, Bounds & Secrets
- Parse bounded to 256 bytes before `serde_json`, `deny_unknown_fields`; `is_live` all saturating. Audit
  line `intruder alarm light failed` is field-less (no path, errno, time). File 0600, atomic, symlink-safe.
  QML `FileView` stays asynchronous (no `blockLoading`/`blockAllReads`). PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change; no new dependency. PASS.

### English-Only Policy
- All code, comments, docs, ADR, matrix and walkthrough text are English. PASS.

### QML snippet (C15, C16, C17)
- Section 12 opens with the photosensitivity warning (8.3 Hz in a burst, WCAG 2.3.1, red-flash rule,
  `SOOS_REDUCE_MOTION=1` → `[500, 500]` 1 Hz, `--reduce-motion` not applicable). Vignette item has
  `enabled: false`, `focus: false`, `activeFocusOnTab: false`, no handlers; no `${`, no `''`; reader rule
  includes `now < soosAlarmStarted + 35000`. Expiry: `onTriggered` zeroes `soosAlarmUntil` → `running`
  false → `onRunningChanged` drops the flash; a 1 s reload restoring `until` re-evaluates to not-live under
  the cap. Inline-component `root.` access matches the owner's working `Face` component. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/intruder/src/state_file.rs` (`write_state`) — the file-name extraction now runs before
  the directory check, so an unsafe directory combined with a non-UTF-8 / missing file name reports `Io`
  instead of `UnsafeDir`, and a non-UTF-8 name that used to succeed now fails. Unreachable in production
  (`STATE_FILE_NAME` only) and documented in walkthrough 320 §3; acceptable, optionally move the name
  extraction after the directory check in a follow-up to keep C1's "exact behaviour" literally.
- **[MINOR]** `Docs/LOCKSCREEN_WIDGET.md` §12.2 part A — `text.length <= 256` counts UTF-16 code units, not
  bytes, so the QML bound is looser than the Rust 256-byte bound for multi-byte content; and `FileView`
  loads the whole file before that check. Same-uid nuisance only (the runtime directory is 0700); the
  documented reader rule says "at most 256 bytes". No action required for this PR.
- **[SUGGESTION]** `Docs/LOCKSCREEN_WIDGET.md` §12.2 — the strobe `running` binding is re-evaluated only on
  property changes, so a signal read while `now < started − 1 s` (a forward-skewed writer clock) is not
  picked up until the file changes. Not reachable with a same-host writer; mention-only.

## 5. Final Verdict

No CRITICAL or MAJOR finding; the developer commits change no test; every C1 to C18 item verified in the diff.

**VERDICT: APPROVED**
