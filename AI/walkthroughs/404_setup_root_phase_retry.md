# Walkthrough 404 — Setup root phases retried alone, then the rest of setup (#707.8, second PR)

- **Date**: 2026-12-12
- **Issue**: GitHub #707 item #707.8 (per-step execution of the `setup.sh` phases) — **Branch**:
  `feat/setup-root-phase-retry`
- **Decisions**: owner decisions of 2026-12-12 on #707: (1) the root phases access, presence and lock widget are
  retried alone, each with its own rollback journal, and after a successful retry the wizard runs the rest of the
  setup with no second confirmation; (2) the companion retry never escalates. ADR 2026-12-12 "Setup Root Flag
  Phases Retried Alone With a Phase-Scoped Journal", which extends ADR "Setup Phase Model: Explicit Phase Inputs and
  an Enumerated `--only-phase` Allow-List" and supersedes its item 5 for these three phases
- **Spec**: `AI/architect_spec_setup_root_phase_retry.md` (allow-list, preconditions R1–R4, phase-scoped journal,
  wizard continuation, auditor constraints C1–C5)
- **Matrix criteria**: SET47 (updated), SET48–SET52, STW23–STW25

## 1. Context

The first PR (#807, walkthrough 401) let the enrollment, the phone companion and the lock-screen step run alone. The
root flag phases stayed refused, because one root journal spans them in a full run: a failure undoes the earlier
phases of the run, and the later phases never run, so a retry of one of them alone cannot finish the setup. The
owner decided to retry them alone anyway, each with its own journal, and to let the wizard run the rest of the
setup afterwards without asking again.

## 2. Decisions taken

- **Allow-list.** Still one `case` label, now `enrollment|companion|lockscreen|access|presence|lock-widget`.
  `lock-widget` is spelled like its option. Packages, toolchain, build, system, verify, state, push sender and
  camera view stay refused.
- **One phase, its own journal.** The root half empties `JOURNAL`, arms the rollback and calls the phase function
  unchanged. A failure or a signal undoes only that phase's changes of this run (for example the flag and the
  `/etc/soos` directory it created). What earlier runs did is never journaled here, so it is never undone. On
  success the state file is written as by a full run.
- **Installed and verified.** The user half checks, read-only, and the root half checks again as root: the three
  installed binaries, the `soos` group, the models (`download_models.sh --check-only`) and the enabled unit. These
  are the checks of `system_up_to_date` that need no build. The build comparison stays with the system phase, which
  never runs alone, so no artifact path is persisted or trusted again.
- **The wizard continues with the full run.** The root flag phases are not tails: the push sender, camera view,
  daemon check, enrollment, lock screen and companion come after them. The wizard runs the full command the user
  confirmed right after a successful retry. That is safer than chaining phase-only runs: the push sender and camera
  view cannot run alone, the system phase keeps its same-run build check, and every finished phase reports
  `already done`. The caps are unchanged.
- **Companion (owner decision 2).** It never escalates. A missing root output now names the whole setup as the
  retry.
- **Review findings of the first PR.**
  - An unreadable `daemon.toml` gets its own message. It sends the user to the whole setup, whose system phase reads
    the file as root. The old advice looped, because a full run does not change the file's mode.
  - New tests for "no cargo" and "unreadable `daemon.toml`" (SET52).
  - The first ADR now says exactly how the lock-screen step reads the lock-widget flag when `<sysconfdir>/soos` is
    not searchable: the flag reads as absent, which is also what the GNOME extension sees.

## 3. Changes

- `scripts/setup.sh`:
  - the allow-list, its message and the help text;
  - `phase_root_flag` and `phase_root_only`, `phase_escalates` extended, the `--system-phase` check for a phase
    run alone (no `--artifact-dir`);
  - per-phase option refusals (`--presence` and `--lock-widget` only with their own phase);
  - `root_phase_missing` and its user-half preflight call;
  - `run_root_phase_only` and its call in `run_system_phase`;
  - one more `fail_and_rollback` line, printed only with `--only-phase`;
  - the plan lines of access, presence and lock widget moved into `plan_access`, `plan_presence` and
    `plan_lock_widget` (identical output), and the root-phase plan;
  - the enrollment escalation block generalised to the root phases, passing `--presence` or `--lock-widget`;
  - the companion refusal text and the unreadable `daemon.toml` message.
- `crates/setup-tui/src/command.rs`: `RootPhase` and `root_phase_retry_args`.
- `crates/setup-tui/src/wizard.rs`: `RetryScope::RootPhase`, the run's first failed marker, the scope of the
  running command, and `take_continuation`.
- `crates/setup-tui/src/terminal.rs`: runs the queued full command right after the successful retry.
- `crates/setup-tui/src/ui.rs`: the three retry labels.
- Docs: `Docs/PACKAGING_AND_PROVISIONING.md` §3.0, `Docs/SETUP_TUI_CRATE.md` sections 2.2, 4, 5 and 6, the ADR, the
  matrix and the backlog note of #707.8.

## 4. Tests

- `tests/invariants/src/setup_contract.rs`:
  - SET48: access alone after a failed full run, idempotent, a root start, the full run afterwards.
  - SET49: presence alone after a failed full run, idempotent, the full run afterwards, and the per-phase rollback.
    A `chmod` wrapper fails after the flag is created; the flag and `/etc/soos` are removed, the group of the
    earlier run is kept, and the whole tree equals the one before the run.
  - SET50: the same for the lock widget, keeping an earlier presence flag.
  - SET51: refused combinations, each precondition in the user half, the root-half re-check (exit 4),
    `--artifact-dir` refused with a phase, nothing installed, and the full-run order.
  - SET47 updated (assertion changes listed below).
- `tests/invariants/src/setup_user_phase_contract.rs` SET52: no cargo; camera view with an unreadable `daemon.toml`.
- `crates/setup-tui/tests/it/phase_retry_tests.rs` STW23–STW25: the arguments, the scope, the continuation (taken
  once, no confirmation), new attempts, refusals, caps and labels.
- Red first: with the `setup.sh` of `main`, SET47–SET52 fail (6 tests).
- Assertions changed, both required by the owner decision:
  - SET47: the allow-list label `enrollment|companion|lockscreen` → `enrollment|companion|lockscreen|access|presence|lock-widget`;
    the refusal message "--only-phase takes enrollment, companion or lockscreen" → "--only-phase takes enrollment,
    companion, lockscreen, access, presence or lock-widget"; `access`, `presence` and `lock-widget` leave the refused
    list, and `camera-view`, `lockwidget` and `Access` join it; `--help` must document the three new phases.
  - STW15 (`wizard_tests.rs`): the retry after exit 1 with Presence failed runs
    `--yes --only-phase presence` instead of `--yes`.

## 5. What only CI or hardware can verify

- A real `soos-admin add-user` and a real `/etc/soos` flag on a host, with the daemon and GNOME extension reading
  them.
- The chained full run in a real terminal after a successful retry (the binary path is not under test; the state
  machine is).
