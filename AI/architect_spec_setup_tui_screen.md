# Architect Spec — Setup Wizard Full-Screen Front End (GitHub #707, Second Slice)

Branch `feat/setup-tui-screen`, walkthrough 392, matrix STW13–STW17, ADR 2026-12-12 "Setup
Wizard Full-Screen Front End With ratatui". Builds on the first slice
(`AI/architect_spec_setup_wizard.md`, PR #771).

## 1. Scope

`soos-setup` without `--answers` opens a full-screen terminal wizard on top of the existing
engine. It asks the decisions of the chosen mode (Normal or Advanced), shows the exact
`scripts/setup.sh` command, runs it, shows the step list with each step's result and a progress
gauge, and on a failure stops on the failed step with the retry/skip/abort choice of `Flow`.

Unchanged: the non-interactive mode (`--answers`), the root and NixOS refusals, the migration plan
(the wizard drives `scripts/setup.sh`; one run executes every phase), `scripts/setup.sh` itself.

Not in this slice (later slices of #707): per-phase execution, PAM service selection with a
rollback, the passkey wait and Funnel checks, the final live verification, the NixOS user-level
steps, packaging and the one-line README install.

## 2. Dependencies

| Crate | Why | Rule |
|---|---|---|
| `ratatui` 0.30 | full-screen UI and `TestBackend` for tests (named by the issue and the first ADR) | `default-features = false`, feature `crossterm_0_29` only; crossterm through `ratatui::crossterm` |
| `signal-hook` 0.3 | SIGINT/SIGQUIT/SIGTERM/SIGHUP become flags | the version crossterm's event feature uses (both new to `Cargo.lock` with this branch); no `unsafe` in this crate |

Both are new to `Cargo.lock`, with crossterm and their dependencies. `cargo deny --locked check` stays green (no duplicate version, licences MIT / Apache-2.0).

## 3. Types

### 3.1 `progress` (pure)

- `Verdict { Done, Failed, Skipped }`, `StepStatus { Pending, Done, Skipped, Failed }`.
- `parse_marker(&str) -> Option<(Step, Verdict)>`: a line `[DONE] <label>`, `[FAIL] <label>` or
  `[SKIP] <label>`, the label being the text before the first `:` (trimmed). Known labels only:
  `packages`, `toolchain`, `build`, `system`, `access`, `presence`, `lock widget`,
  `lock screen (GNOME)` → `LockScreen`, `verify` → `DaemonCheck`, `enrollment`, `companion`,
  `companion config`, `companion units`, `push sender`, `camera view (daemon)` → `Companion`.
  Anything else (`state`, `preflight`, info lines) is `None`. The text after the label is never
  kept (it may hold a path or a code).
- `RunReport`: one `StepStatus` per step; `record(Step, Verdict)` keeps the strongest
  (`Failed` > `Done` > `Skipped` > `Pending`) and returns whether it changed; `merge` (a reported
  status of a newer run replaces the older one); `first_failed`; `completed`.
- `LineSplitter`: bytes in, complete lines out, at most `MAX_LINE_BYTES` (4096) per line; a longer
  line is dropped up to its newline (bounded memory).
- `relay(reader, writer, report, on_change)`: copies every byte to `writer` at once (prompts
  without a newline stay visible), records the markers; a write error stops the copy but never the
  reading, so the script never meets a closed pipe while the wizard is alive.
- `failure_step(SetupOutcome, &RunReport) -> Option<Step>`: 3 → `Enrollment`, 5 → `Companion`,
  40 → `Build`, 4 → `System`, otherwise the first failed step of the report (70 without one →
  `DaemonCheck`).

### 3.2 `command`

`run_args(&Answers, skip_packages) -> Result<Vec<String>, WizardError>`: `setup_args` plus
`--skip-packages` when the packages step was skipped (an option `setup.sh` parses; STW12 drift
guard).

### 3.3 `wizard` (pure state machine)

- `Key { Up, Down, Enter, Back, Backspace, Char(char), Quit }`, `Action { None, Run(Vec<String>),
  Quit(u8) }`, `Screen { Welcome, Question(Decision), Review, Running, Result, Done }`.
- Welcome: Normal (default) or Advanced. Questions: `questions(mode)` filtered by `applies`
  (companion options only when the companion is not turned off; push only when password alerts
  are not off; offline alerts only when push is not off; camera view over Funnel only when the
  camera view and Funnel are not off). Yes/no questions offer **Keep the current setting**
  (default, emits no option, so a re-run never turns a feature back on), On, Off; the
  recommended value is marked. Text questions (`tailscale_login`, `rp_id`): printable ASCII up
  to the `setup.sh` bound, empty keeps the current value, an invalid value shows the fixed
  `WizardError` text and stays. Answers of questions that no longer apply are cleared.
- Review shows the exact command; Enter returns `Action::Run(args)`.
- `run_finished(code, &RunReport)`: merges the report; exit 0 finishes the `Flow`; otherwise the
  flow advances to `failure_step` (or the first step not done) and `step_failed`; a failure on a
  step the flow already passed restarts the flow at that step. Result screen: the choices of
  `Flow::choices` (bounded retry, skip for optional steps only, abort).
- Retry re-runs the same command (setup is idempotent). Skip records the step and turns it off
  for the next run: packages → `--skip-packages`, presence / lock screen → the answer is dropped
  (current state kept), enrollment → `enroll = false`, companion → `companion = false` (its
  answers cleared), PAM status → nothing. After exit 3 or 5 (the other steps finished) or when
  the command does not change, a skip finishes without a new run; the step list keeps showing
  every step that did not run. Abort is final.
- Quit (Ctrl-C, `q`, Esc on the welcome screen) before any run: exit 1, nothing changed. After
  the end: exit 0 when finished, else the last `setup.sh` exit code (1 when it was 0 or none).

### 3.4 `ui` (pure rendering)

`render(&mut Frame, &Wizard)`: step list with a status mark per step (`[ ]`, `[x]`, `[-]`, `[!]`,
`[s]` skipped by the user), the current screen (question, explanation, options or input,
command, outcome summary and choices), a progress gauge (`completed of 11 steps`) and the key
hints. ASCII only. Tested with `ratatui::backend::TestBackend`.

### 3.5 Binary

No `--answers`: `--print-command` is refused (exit 2); stdin and stdout must be terminals,
otherwise exit 2 "the interactive wizard needs a terminal"; the setup script must be a regular
file. Signal flags are registered before the alternate screen. A guard restores the terminal
(raw mode off, main screen, cursor) on every exit path. To run setup the wizard leaves the full
screen, spawns the script directly (no shell; stdin and stderr inherited, stdout piped through
`relay`), prints one progress line per reported step, waits for the child, then waits for Enter
so the output (the passkey enrollment code included) can be read, and returns to the full
screen. A SIGINT or SIGQUIT during the run reaches setup (same process group) and its rollback
runs; the wizard keeps reading. SIGTERM or SIGHUP leave the wizard after the run, or at once when
nothing runs.

## 4. Auditor constraints

- A1 No `unwrap`/`expect`/`panic!`/indexing panics in `src/` (saturating arithmetic, `get`).
- A2 Bounded memory: `MAX_LINE_BYTES`, input bounded by `MAX_LOGIN_LEN` / `MAX_HOST_LEN`, the
  Enter wait reads at most 1024 bytes.
- A3 The wizard stores no script output: only `(Step, Verdict)` pairs; the passkey code passes
  through to the terminal and is never kept or logged.
- A4 No privileged command: the only process the wizard starts is the setup script, exactly as in
  the non-interactive mode (STW12 banned strings unchanged).
- A5 The parent never closes the script's stdout pipe before the script exits (rollback safety).
- A6 The terminal is restored on every path (guard, and a panic hook before the message), and the
  wizard never runs as root.
- A7 (review) Runs are bounded for the whole session (`MAX_FAILED_RUNS` = 6 failed runs), a signal
  flag set before a run means no run, and a bare `--setup-script` name becomes `./<name>`.
