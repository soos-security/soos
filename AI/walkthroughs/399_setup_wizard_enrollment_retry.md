# Walkthrough 399 — Setup wizard retries a failed enrollment alone (third slice of #707)

- **Date**: 2026-12-12
- **Issue**: GitHub #707 (one interactive setup wizard, epic) — **Branch**: `feat/setup-wizard-phases`
- **Decisions**: no owner-decision section for #707; decided under the owner's delegation of 2026-12-10 (the
  issue's recommendation, otherwise the safest option); ADR 2026-12-12 "Setup Wizard Retries Face Enrollment Alone
  (`setup.sh --only-phase enrollment`)", which extends the second-slice ADR
- **Spec**: `AI/architect_spec_setup_phase_retry.md` (auditor constraints B1–B4)
- **Matrix criteria**: SET44, STW18–STW20

## 1. Context

After the second slice (walkthrough 392, PR #797) the wizard ran `scripts/setup.sh` once with every option, and a
retry ran the whole command again. #707 asks for a failed capture to be retried inside the enrollment step. The
backlog item #707.3 asked for per-step execution of the phases.

## 2. Decisions taken

- **Only the enrollment runs alone.** The phases of `setup.sh` share state that one run computes (the companion plan
  decides the push sender socket the root half enables, the lock-screen step reads the lock-widget decision, the
  system phase compares the installed files with the build of the same run). Running any phase alone would rework
  that model, which needs the owner. The enrollment depends only on an installed, healthy daemon, so it is the one
  phase made runnable alone. Every other failed step keeps the full re-run, which `setup.sh` makes idempotent.
- **`--only-phase <PHASE>`, allow-list `enrollment`.** Any other value, a missing value or an option of another phase
  exits 2 before anything runs. It needs an installed `soos-enroll`.
- **The root half runs the daemon check and the enrollment only**, with the existing functions, then writes the state
  file as a full run does: the sticky `*_by_setup` keys are kept, `enrolled` follows the template, and `presence`,
  `lock_widget` and `pam_stack` are recomputed from the live system (this run changes none of them itself). Nothing
  else runs, so nothing needs a rollback, and a second run is `already done`.
- **No build-side work.** The user half resolves no build user, cargo target directory or package group, and the
  root half neither requires nor receives `--artifact-dir`, so a `CARGO_TARGET_DIR` with a `..` component cannot
  break the retry (candid review finding, fixed in a second commit).
- **Wizard**: after exit 3 the retry runs `--yes --only-phase enrollment`; the full command stays the base of later
  retries and skips. The result screen shows fixed camera tips. Caps, signals, privileges and terminal restore are
  unchanged.

## 3. Changes

- `scripts/setup.sh`: `ONLY_PHASE`, the `--only-phase)` case with its allow-list, the refusal of other-phase options,
  the help text, the installed check in the preflight, no companion resolution, the plan line
  `other phases: not run (--only-phase enrollment)` (the full plan block is now inside an `if`), the one escalation
  before the package step, and `run_enrollment_only` in the root half (`phase_verify`, `phase_enrollment`,
  `finish_with_state`).
- `crates/setup-tui/src/command.rs`: `ONLY_PHASE_ENROLLMENT`, `enrollment_retry_args`.
- `crates/setup-tui/src/wizard.rs`: `RetryScope`, `Wizard::retry_scope`, the retry action of the `Enrollment` scope.
- `crates/setup-tui/src/ui.rs`: `CAMERA_TIPS` and the enrollment retry label.
- Docs: `Docs/SETUP_TUI_CRATE.md` (section 2.2, API, tests, not in this slice), `Docs/PACKAGING_AND_PROVISIONING.md`
  §3.0, ADR, matrix SET44 and STW18–STW19, backlog #707.3 checked and #707.8 added.

## 4. Tests

- `tests/invariants/src/setup_contract.rs::test_set44_only_phase_enrollment_retries_enrollment_alone` (SET44) runs
  the real `setup.sh` in the stub harness: an enrollment that failed (exit 3) is retried alone (one escalation, only
  readiness, daemon stop, `soos-enroll`, daemon start; no package, cargo, `install.sh`, `add-user`, lock-screen or
  companion call; the whole state file equals the earlier one except `enrolled`), a cargo target directory with a
  `..` component does not break it, a second run is `already done` and changes nothing,
  twelve refused argument sets exit 2 with read-only calls only, an install without `soos-enroll` is refused, and a
  daemon that is not ready exits 70 without enrolling.
- `crates/setup-tui/tests/it/phase_retry_tests.rs` (STW18–STW19): the retry arguments, the enrollment-only retry and
  its attempts, the caps, the full retry of every other failure, and the result screen on ratatui's `TestBackend`.
- No existing assertion was changed. The existing contracts (SET5 help, SET6 invalid arguments, SET11 idempotence,
  STW12 drift guard, which now also covers `--only-phase`) stay green.

## 4.1 Hang-up regression (third commit)

A `soos-setup` from the slice-2 pseudo-terminal check ran for about three hours at 99.5 % CPU after its terminal
went away (parent `systemd --user`, its pts deleted). Cause: crossterm 0.29's Unix event source
(`event/source/unix/mio.rs`) loops on `read` of the terminal and only leaves on "would block"; end of file (0 bytes)
or EIO from a hung-up terminal loops forever inside `event::poll`, so the wizard's signal checks never run again.

Fix: `crates/setup-tui/src/input.rs` (`KeyReader`, `parse_keys`, `EXIT_HANGUP` = 129) replaces crossterm's event
reader in `terminal.rs`. One read per request on a helper thread; a closed or failing input is reported once and the
wizard leaves with 129; a failed draw and end of file while waiting for Enter after a run do the same; SIGHUP gets its
own flag so it also leaves with 129. On these paths the ratatui terminal is leaked instead of dropped, because its
`Drop` writes "Failed to show the cursor" with `eprintln!` to the dead standard error, which panicked (exit 101) in
the first manual check.

Tests: `crates/setup-tui/tests/it/input_tests.rs` (STW20) with scripted readers: end of file and EIO close after
exactly one read, interrupted reads are bounded, only one read is ever pending and none is made ahead. Manual
pseudo-terminal check (Python `pty`, stub script, not committed): master closed while idle → exit 129 in about 50 ms;
SIGHUP on the welcome screen and on a question → 129; `q` → 1; a full successful run through the keys (Enter on
the review screen, the script runs, Enter after it, Enter on the summary) → 0.

## 5. Remaining on #707

Running the other phases alone (#707.8, owner decision on the phase model); the camera preview inside the full
screen; PAM service selection with rollback; the companion passkey wait, the Funnel version gate and
`tailscale funnel status`; the final live verification and the "how to turn it off" summary; the NixOS user-level
steps; packaging of `soos-setup`, the one-line README install, and making `scripts/setup.sh` or the README start the
wizard. A real capture retried from the wizard on the owner's hardware is not covered by the tests.
