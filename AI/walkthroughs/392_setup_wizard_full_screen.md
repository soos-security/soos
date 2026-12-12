# Walkthrough 392 — Setup wizard full-screen front end (second slice of #707)

- **Date**: 2026-12-12
- **Issue**: GitHub #707 (one interactive setup wizard, epic) — **Branch**: `feat/setup-tui-screen`
- **Decisions**: no owner-decision section for #707; decided under the owner's delegation of 2026-12-10 (the
  issue's recommendation, otherwise the safest option); ADR 2026-12-12 "Setup Wizard Full-Screen Front End With
  ratatui", which extends the first-slice ADR
- **Spec**: `AI/architect_spec_setup_tui_screen.md` (auditor constraints A1–A6)
- **Matrix criteria**: STW13–STW17 (STW12 updated)

## 1. Context

The first slice (walkthrough 361, PR #771) built the wizard engine and the non-interactive mode. #707 asks for a
full-screen terminal UI that shows the step list, a progress indicator and the current step with its
explanation, asks the decisions with a recommended default, and stops on a failed step with a retry/skip/abort
choice. This slice adds that front end on top of the engine. `scripts/setup.sh` still runs every phase in one
run, and it is not changed.

## 2. Decisions taken

- **ratatui with crossterm, no default features**, and `signal-hook` (the version crossterm uses; both crossterm and signal-hook are new to `Cargo.lock`). `cargo deny` stays
  green. The front end is split into a pure state machine (`wizard`), pure drawing (`ui`) and a stream-based
  progress reader (`progress`); only the binary module `terminal.rs` touches the terminal.
- **Progress from the existing markers.** The step list is filled from the `[DONE]`/`[FAIL]`/`[SKIP] <phase>` lines
  setup already prints. Only the label is read; the rest of the line (paths, the passkey code) is never kept.
- **The full screen is left while setup runs**, so `sudo`, the enrollment guidance and prompts work as today. The
  wizard waits for Enter before it comes back, so the output stays readable.
- **Signals become flags**: a Ctrl-C reaches setup, which rolls back, while the wizard keeps reading its output to
  the end. The pseudo-terminal check below confirms the whole rollback output reaches the terminal and the wizard
  shows exit 130.
- **"Keep the current setting" is the default** of every yes/no question, so pressing Enter through the wizard
  never turns a feature back on.
- **Skip turns the step off for the next run** (`--skip-packages`, `--no-enroll`, `--no-remote`, or the
  presence/lock-widget answer dropped). It ends without a run when nothing is left to run or the command cannot
  change. The summary then lists the steps that did not run, and the exit code stays setup's last one.

## 3. Change

- `crates/setup-tui/src/progress.rs` (new): `parse_marker`, `RunReport`, `LineSplitter` (4096-byte lines),
  `relay`, `failure_step`.
- `crates/setup-tui/src/wizard.rs` (new): `Wizard`, `Key`, `Action`, `Screen`, `applies`; it drives `flow::Flow`.
- `crates/setup-tui/src/ui.rs` (new): `render`, `step_mark`.
- `crates/setup-tui/src/command.rs`: `run_args` (adds `--skip-packages`, an option `setup.sh` parses; the STW12
  drift guard covers it).
- `crates/setup-tui/src/terminal.rs` (new, binary module) and `src/main.rs`: interactive mode without `--answers`
  (it needs a terminal, `--print-command` needs `--answers`), the full screen, the restore guard, the signal flags and
  one run of the script with its stdout relayed.
- `Cargo.toml` / `Cargo.lock`: workspace dependencies `ratatui` and `signal-hook`.
- Docs: `Docs/SETUP_TUI_CRATE.md` (section 2.1), `Docs/README.md`, project facts, ADR, matrix STW13–STW17, backlog
  #707.2 checked.

## 4. Tests

- `crates/setup-tui/tests/it/progress_tests.rs` (STW13), `wizard_tests.rs` (STW14–STW15), `ui_tests.rs` (STW16,
  ratatui `TestBackend`) and `cli_tests.rs::test_stw17_interactive_mode_needs_a_terminal` (STW17). No test opens a
  real terminal or runs the real `setup.sh`.
- Changed assertions (required by the issue, since the interactive mode now exists):
  - STW11 `test_stw11_host_refusal_or_usage`: `"interactive wizard is not available yet"` →
    `"interactive wizard needs a terminal"` (exit code 2 unchanged).
  - STW12 `test_stw12_light_dependencies_no_shell_no_privilege`: dependencies `["serde", "toml", "thiserror"]` →
    `["serde", "toml", "thiserror", "ratatui", "signal-hook"]` (the banned-string list is unchanged).
- Manual pseudo-terminal check (stub script, not committed): with a script that fails the build, the wizard shows
  the result screen, an abort exits 40, and a prompt without a newline is relayed. With a script that traps
  SIGINT, a Ctrl-C during the run relays the whole rollback output, and the wizard shows exit 130 and aborts.

## 4.1 Review follow-ups

The candid review approved with findings, fixed in a second commit:
- **M1**: `Flow` bounds the attempts of one step only, so two steps failing in turn could be retried forever. The
  wizard now stops starting runs after `MAX_FAILED_RUNS` = 6 failed runs in all (no retry, and a skip that would need a
  run ends the wizard): `test_stw15_total_failed_runs_are_bounded`.
- **M2**: a SIGTERM, SIGHUP or SIGINT flag already set when a run is about to start means the script is not started.
- **M3**: a `--setup-script` value without a `/` becomes `./<value>` in both modes, so the checked file is the file
  run: `test_stw11_bare_script_name_runs_the_checked_file`.
- **M4**: the records now say crossterm and signal-hook are new to `Cargo.lock`.
- **S1**: a panic hook restores the terminal before the message is printed.

## 5. Remaining on #707

Per-phase execution with enrollment retried inside its step; PAM service selection with rollback; the companion
passkey wait, the Funnel version gate and `tailscale funnel status`; the final live verification and the "how to
turn it off" summary; the NixOS user-level steps; packaging of `soos-setup`, the one-line README install, and making
`scripts/setup.sh` or the README start the wizard.
