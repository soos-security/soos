# Walkthrough 401 — Setup phase model: the companion and the lock screen run alone (#707.8, first PR)

- **Date**: 2026-12-12
- **Issue**: GitHub #707 item #707.8 (per-step execution of the `setup.sh` phases) — **Branch**: `feat/setup-phase-model`
- **Decisions**: owner decision of 2026-12-12 on #707 ("any phase can be retried on its own from the wizard"); this
  first PR covers the phases with the fewest dependencies, and the plan for the rest is written down; ADR 2026-12-12
  "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase` Allow-List", which extends ADR
  "Setup Wizard Retries Face Enrollment Alone"
- **Spec**: `AI/architect_spec_setup_phase_model.md` (phase inventory, preconditions P1–P7, auditor constraints C1–C6,
  plan for the rest)
- **Matrix criteria**: SET45–SET47, STW21–STW22

## 1. Context

PR #806 (walkthrough 399) made the face enrollment runnable alone (`setup.sh --only-phase enrollment`). Its ADR
named three reasons why the other phases were coupled: the companion plan decides whether the root half enables the
push sender, the lock-screen step reads the lock-widget answer, and the system phase compares what is installed with
the build of the same run. The owner then asked for any phase to be retried on its own from the wizard.

## 2. Decisions taken

- **A phase inventory first.** Each phase is listed with its inputs, its outputs for later phases, and whether it can
  run alone (spec section 1). Two phases are tails: when they fail, every other phase of the run has already
  finished. These are the enrollment (exit 3) and the phone companion (exit 5). The lock-screen step has the fewest
  inputs and never fails a run.
- **First PR: `companion` and `lockscreen` join the allow-list.** The allow-list is still one `case` label,
  `enrollment|companion|lockscreen`.
- **No new persisted state.**
  - The companion run computes its plan again from its options and `remote.toml`. `remote.toml` is user-owned and is
    validated again on every read by the existing parsers.
  - The lock-screen run reads the lock-widget answer from the root-owned flag the system phase wrote. Any doubt
    (the file exists, or is a link) means off: nothing is enabled.
- **Preconditions instead of hidden root work.** The user phases never escalate. Before any change, the companion
  run refuses with exit 2 and the hint "run setup without --only-phase first" when:
  - soos is not installed;
  - the companion would be skipped, so there is nothing to retry;
  - the access phase has not run;
  - there is no cargo;
  - push is on and the push sender socket is not listening;
  - the camera view is on and the daemon `[preview]` side is missing.
- **No relaxed check.** The companion keeps the build-side preflight, because `install_remote.sh` builds
  `soos-remote` with cargo. The system phase is never run alone.
- **Still refused:** packages, toolchain, build, system, access, presence, lock widget, push sender and the camera
  view daemon side. The reasons are in the ADR, item 5. The plan, with the two owner decisions it needs, is in spec
  section 5.
- **Wizard:** after exit 5 the retry runs `--yes --only-phase companion`, a validated `--user` and the companion
  options of the full command. The choice is labelled "Retry the phone companion only". The lock-screen step is never
  offered alone, because it never fails a run.

## 3. Changes

- `scripts/setup.sh`:
  - the allow-list and its help text;
  - the per-phase refusal of other options, and the refusal of a root start for the user phases;
  - `phase_builds` and `phase_escalates`, which are equivalent to "no `--only-phase`" in a full run;
  - `companion_only_preconditions`;
  - the per-phase "other phases" plan line, with the full plan block re-indented inside an `if`;
  - the user-phase execution block, placed before the enrollment-only escalation.
- `crates/setup-tui/src/command.rs`: `ONLY_PHASE_COMPANION`, `companion_retry_args`, and `push_companion_options`,
  which is shared with `setup_args` (its output is unchanged).
- `crates/setup-tui/src/wizard.rs`: `RetryScope::Companion` and its retry action.
- `crates/setup-tui/src/ui.rs`: the companion retry label.
- Docs:
  - `Docs/PACKAGING_AND_PROVISIONING.md` §3.0;
  - `Docs/SETUP_TUI_CRATE.md` sections 2.2, 4, 5 and 6;
  - the ADR, matrix SET45–SET47 and STW21–STW22;
  - backlog #707.8 (left open, with its progress note).

## 4. Tests

- `tests/invariants/src/setup_user_phase_contract.rs` (SET45). The companion run alone:
  - after exit 5, with no root call and the fake root untouched;
  - in a dry run;
  - idempotent;
  - after a new failure, which is rolled back;
  - refused for seven options of another phase and for preconditions P1–P4 and P6;
  - refused for P7, with the daemon read path pointed at the fake root.
- `tests/invariants/src/lockscreen_installer_contract.rs` (SET46). The lock-screen step alone:
  - enabling the GNOME extension after a refused enable;
  - idempotent;
  - reading the lock-widget flag;
  - refused for nine option sets, a root start and a missing install.
- `tests/invariants/src/setup_contract.rs` (SET47): the allow-list, `--help`, ten refused phase names, and
  `--system-phase` with a user phase.
- `crates/setup-tui/tests/it/phase_retry_tests.rs` (STW21–STW22): the arguments, the scope, attempts, caps, the
  fallback to the full retry, and the result screen.
- Red first: with the `setup.sh` of `main`, the six new SET tests fail; STW21 does not compile without
  `companion_retry_args`.
- No existing assertion was changed. Every existing setup contract stays green, SET44 included (`--only-phase build`
  is still refused). `git diff -w scripts/setup.sh` shows only the guards, the new functions and the new blocks;
  the full-run plan block is a pure re-indentation.

## 5. What only CI or hardware can verify

- A real `gnome-extensions enable` after logging out and back in.
- A real `install_remote.sh` build and the `soos-remote` user unit on a host with Tailscale.
- The P6 and P7 refusals against a real systemd and `/etc/soos/daemon.toml`. The harness covers them with stubs and
  a redirected read path.
