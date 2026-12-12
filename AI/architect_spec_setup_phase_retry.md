# Architect Spec — Setup Wizard: Retry Face Enrollment Only (GitHub #707, Third Slice)

Branch `feat/setup-wizard-phases`, walkthrough 399, matrix SET44 and STW18–STW19, ADR 2026-12-12
"Setup Wizard Retries Face Enrollment Alone (`setup.sh --only-phase enrollment`)". Builds on the
second slice (`AI/architect_spec_setup_tui_screen.md`, PR #797).

## 1. Scope and the decision behind it

Goal of the issue's "later slice": a failed phase is retried without re-running every earlier
phase. `scripts/setup.sh` has no per-phase entry point. Its phases share state that one linear run
computes (the companion plan decides the push sender socket that the root half enables; the lock
screen step reads the lock-widget decision; the build produces the artifacts that the system phase
compares). Running an arbitrary phase alone would mean reworking the script's phase model, which
needs owner decisions. So this slice does the smallest safe piece:

- **Face enrollment alone.** It is the phase the issue names ("a failed capture is retried inside
  the step"), it is the last phase of the root half, and it depends only on an installed, healthy
  daemon. `setup.sh` gets `--only-phase enrollment`.
- **Every other failed step** keeps the retry of the second slice: the same full command runs again.
  `setup.sh` is idempotent: finished phases report "already done" (contract SET11), so they are
  checked, not redone.

## 2. `scripts/setup.sh --only-phase <PHASE>`

- Parsing: a `case` label `--only-phase)`; the value is checked against an enumerated allow-list,
  today `enrollment` only; anything else exits 2 ("--only-phase takes enrollment").
- Allowed with it: `--yes`, `--dry-run`, `--user`, `--enroll-other-user`, `--distro` and the
  directory options. Refused (exit 2, nothing run): `--no-enroll`, `--reinstall`,
  `--skip-packages`, `--presence`, `--lock-widget`, `--no-remote` and every companion option.
- User half: detection and preflight as today (read-only). The companion is not resolved (no
  question asked). Preflight also needs `<prefix>/bin/soos-enroll`: without it exit 2 "soos is
  not installed yet: run setup without --only-phase first". The plan prints `verify`,
  `enrollment` and `state`, plus one line `other phases: not run (--only-phase enrollment)`. No
  package step, no toolchain, no build, no lock-screen step, no companion. One escalation:
  `--system-phase ... --only-phase enrollment` (the internal arguments of today without
  `--artifact-dir`, which the root half neither requires nor accepts in this mode). No build user,
  cargo target directory or package group is resolved or checked.
- Root half: `root_preflight` (state file read, link checks), then **only** `phase_verify` (exit
  70 when the daemon is not ready, enrollment not attempted) and `phase_enrollment` (unchanged:
  `already done` when a template exists, the same seat, other-user and camera rules, the daemon
  stopped and started again on every path), then `finish_with_state` (the state file keeps every
  sticky `*_by_setup` value; `enrolled` follows the template; `presence`, `lock_widget` and `pam_stack` are recomputed from the live system as in a full run, and this run changes none of them). Install, access, presence, lock widget, push sender
  and camera view phases do not run, so nothing is rolled back and nothing else changes.
- Exit codes: those of the full run (0, 2, 3, 70, 129–143).

## 3. Wizard (`soos-setup-tui`)

- `command::enrollment_retry_args(&Answers) -> Result<Vec<String>, WizardError>`:
  `--yes --only-phase enrollment`, plus `--user <NAME>` when answered (validated as in
  `setup_args`). Never any other option.
- `Wizard::retry_scope() -> Option<RetryScope>` with `RetryScope { Enrollment, FullRun }`:
  `Enrollment` when the flow waits on `Step::Enrollment` and the last outcome is
  `SetupOutcome::EnrollmentFailed` (exit 3: every other phase finished), otherwise `FullRun`
  (`None` outside the result screen).
- Retry in the `Enrollment` scope returns `Action::Run(enrollment_retry_args)`; the full command
  (`last_args`) is kept for any later full retry or skip. The caps are unchanged: `Flow`'s 3
  attempts per step and `MAX_FAILED_RUNS` (6) failed runs in the session; the signal checks
  before each spawn, the no-shell spawn, the never-root rule and the terminal guard are the
  binary's, unchanged.
- Result of a retry run: exit 0 finishes the flow; exit 3 counts a new attempt of the same step;
  any other failure goes back to the second slice's rule (its step, full-run retry).
- UI: in the `Enrollment` scope the result screen shows fixed camera tips (face the camera at
  arm's length, light in front of you, nothing covering the face, glasses on as usual, no one else
  in view) and the choice reads "Retry enrollment only (the other steps are kept)".

## 4. Auditor constraints

- B1 `--only-phase` is an allow-list (`case` on the exact value); an unknown value or a
  combination with an option that would change another phase exits 2 before anything runs.
- B2 The enrollment-only run changes nothing but the template, the daemon stop/start around it
  and the state file (rewritten as by a full run: `enrolled` from the template, `presence`,
  `lock_widget` and `pam_stack` recomputed from the live system, sticky keys kept); it never runs install.sh, add-user, the package manager,
  cargo, the lock-screen step or the companion.
- B3 No new privilege path: the user half escalates once, through the existing `as_root` and
  `--system-phase`; the wizard still starts only the setup script, never `sudo` or `systemctl`.
- B4 No `unwrap`/`expect`/`panic!` in `src/`; the camera tips are fixed strings, nothing from the
  script output is kept.
