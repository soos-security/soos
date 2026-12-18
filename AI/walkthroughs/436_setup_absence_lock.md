# Walkthrough 436 — The Presence Absence Lock in the Setup Advanced Mode

- **Date**: 2026-12-18
- **Issue**: GitHub #811, the remaining part: "Offered only in the setup Advanced mode" — **Branch**:
  `feat/setup-absence-lock`
- **ADR**: 2026-12-12 "Presence Absence Lock (Maximum Security Mode)", amendment of 2026-12-18 (setup Advanced
  mode); the mode itself is walkthrough 408
- **Matrix criteria**: ABL10–ABL13 (ABL9, the hardware measurement, stays pending)

## 1. Context

PR #820 shipped the absence lock in soos-daemon (`[presence] absence_lock` and `absence_lock_delay_s`) and the
`Absence Lock:` line of `soos-admin status`, but the keys had to be written into `daemon.toml` by hand: the
setup wizard did not offer the mode. The issue asks for it in the setup Advanced mode only, off by default.

Setup had never edited an existing `daemon.toml` (the camera view only creates one when it is absent), and no
tool wrote the absence lock keys. Writing TOML from bash is fragile, so the writer is a Rust command and setup
only calls it.

## 2. What changed

- **`soos-admin absence-lock on [--delay-s N] | off [--config PATH]`** (`crates/admin-cli/src/
  absence_lock_config.rs`, `args.rs`, `main.rs`, `error.rs` `AbsenceLock`). It edits a managed block,
  `# BEGIN soos-admin presence.absence_lock` ... `# END soos-admin presence.absence_lock`, placed right after a
  plain `[presence]` header (keys only) or appended with its own `[presence]` header. `on` without a delay
  writes only `absence_lock = "on"`, so the daemon default delay applies and is never copied; a delay is
  checked against the bounds `presence_mode.rs` already mirrors from soos-daemon (now `pub(crate)`). `off`
  removes the block. Refusals write nothing: broken markers, non-TOML text, hand-written keys with other values
  (the same values are `unchanged`), `[presence]` as an inline table or dotted keys, `on` with
  `[presence] enabled = false`, and any result whose re-read differs from the request or changes another key.
- **Shared atomic write** (`crates/admin-cli/src/config_write.rs`): the bounded no-follow read, the temporary
  sibling, the identity re-check and the rename of `camera ir-emitter configure` moved out of `ir_emitter.rs`
  unchanged, taking the caller's error constructor; the marker stripping moved with them. `ir_emitter.rs`
  keeps its messages.
- **`scripts/setup.sh`**: `--absence-lock on|off` and `--absence-lock-delay <s>` (1 to 3 digits, only with
  `on`), the help text with the costs, the plan line, the internal arguments of the root half, and
  `--only-phase presence` accepting both. The new `phase_absence_lock` runs after the camera view (daemon) of a
  full run and after the presence step of `--only-phase presence`: `soos-admin absence-lock`, then
  `soos-daemon --check-config`, then a daemon restart and readiness wait. A backup copy with the file's own mode and owner restores the file atomically
  (a fresh copy renamed over it, never through a link) on any failure, and from the journal entry
  `absence_lock_written`, recorded before `soos-admin` runs, on a later failure or a signal; the EXIT trap
  removes it. Unchanged files are `already done` with no restart. A non-`/etc` `--sysconfdir` or a symbolic
  link prints the exact command and changes nothing. With `on` setup prints the costs and the
  `soos-enroll presence on --username <user>` command, because the mode watches only accounts that opted in.
- **`soos-setup-tui`**: `Decision::AbsenceLock` (key `absence_lock`, recommended off, Advanced only, right after
  Presence, asked only when presence is not off; the question names the LED, CPU, battery and poor-light
  costs); answers keys `absence_lock` and `absence_lock_delay_s`; `--absence-lock`/`--absence-lock-delay`
  emitted after `--presence` and in the presence retry; the `absence lock` marker counts for the Presence step;
  skipping Presence drops both answers.
- **Not changed**: soos-daemon, the watch and `soos-admin status`, which already prints the mode (the issue's
  visibility bullet).

## 3. Decisions (safest option, recorded in the ADR amendment)

- Setup edits an existing `daemon.toml` only through the managed block of `soos-admin`, with a backup and a
  `--check-config` before the restart; everything else in the file is checked unchanged.
- No default delay is written; the daemon's default applies, so no copy of it exists outside the daemon and
  its pinned mirror.
- The interactive wizard never asks for the delay; only an answers file or the command line sets it.
- Known limit: a `daemon.toml` created only by this step is an existing file for a later camera view run, which
  then prints the administrator lines instead of creating the file.

## 4. Tests

| Criterion | Test |
|---|---|
| ABL10 | `crates/admin-cli/tests/it/absence_lock_config_tests.rs` (`test_abl10_*`) |
| ABL11 | `crates/setup-tui/tests/it/absence_lock_tests.rs` (`test_stw26_*`) |
| ABL12 | `tests/invariants/src/setup_contract.rs` (`test_abl12_*`; the harness gains a fake `soos-daemon` that answers `--check-config` and an `absence-lock` case in the fake `soos-admin`) |
| ABL13 | `tests/invariants/src/absence_lock_contract.rs` (`test_abl13_*`) |

Assertions migrated because the issue adds a question (each old → new):

- `decisions_tests::test_stw3_recommended_defaults_follow_setup_sh`: the catalogue gains
  `(AbsenceLock, Recommended::Off)` after `Presence`, and the key list gains `"absence_lock"` after `"presence"`.
- `wizard_tests::keep_all`: `asked <= 14` → `asked <= 15`.
- `wizard_tests::test_stw14_normal_mode_questions_and_command`: `question_position() == Some((1, 14))` →
  `Some((1, 15))`, `keep_all(..) == 14` → `15`, and the Advanced run with password alerts and the camera view off
  asks `11` → `12` questions.
- `daemon_check_config_contract::test_dcc9_static_rules_and_traceability`: `calls(&script) == 1` ("the check
  runs only in phase_preview") → `calls(&script) == 2` plus exactly one call inside `phase_absence_lock`; the
  `phase_preview` assertions are unchanged.
- Test harness only (no assertion): the `setup_contract` stub build now installs a fake `soos-daemon` that answers
  `--check-config` instead of a `daemon\n` text file, and the fake `soos-admin` gains an `absence-lock` case.

## 5. Candid review fixes

- `run_absence_lock` has its own doc comment; `run_feature_switch` keeps its #758 doc.
- The restore is atomic and never follows a link (a copy of the backup in the same directory, mode and owner
  kept, renamed over the file), instead of `cat` into the file.
- The journal entry is recorded before `soos-admin` runs, so a signal in that window restores too; it is dropped
  again when the file turned out unchanged (no restore, no restart on a later rollback).
- `off` after `on` on a file without a final newline keeps the newline `on` added: documented in the module and
  the ADR (setup's own failure path restores the backup byte for byte).
- `test_abl12_setup_failures_restore_daemon_toml` also covers a daemon that does not become ready after a
  passing `--check-config`.

## 6. Not done

- The false-lock rate and the power cost on a real laptop (ABL9, the issue's hardware check).
