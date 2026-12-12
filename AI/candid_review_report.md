# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/setup-tui-screen`
- **Base (merge-base)**: `dea92346` (origin/main after #796)
- **Reviewed-Diff-Fingerprint**: `4cb958c52f9907dc0f53f8359d415ba6ff0974582d0a6a18e718e10c0cf53daf`
- **Reviewed Commits**: `de4dc7dc` (feature), `a7302f94` (review follow-ups); rebased onto #796, `git range-diff` shows both patches identical to `67c9014c` / `7e427b98`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/BACKLOG.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_tui_screen.md`,
  `AI/walkthroughs/392_setup_wizard_full_screen.md`, `Cargo.lock`, `Cargo.toml`, `Docs/README.md`,
  `Docs/SETUP_TUI_CRATE.md`, `crates/setup-tui/Cargo.toml`, `crates/setup-tui/src/command.rs`,
  `crates/setup-tui/src/lib.rs`, `crates/setup-tui/src/main.rs`, `crates/setup-tui/src/progress.rs`,
  `crates/setup-tui/src/terminal.rs`, `crates/setup-tui/src/ui.rs`, `crates/setup-tui/src/wizard.rs`,
  `crates/setup-tui/tests/it/cli_tests.rs`, `crates/setup-tui/tests/it/main.rs`,
  `crates/setup-tui/tests/it/progress_tests.rs`, `crates/setup-tui/tests/it/ui_tests.rs`,
  `crates/setup-tui/tests/it/wizard_tests.rs`, `tests/invariants/src/setup_tui_crate_contract.rs`

## 1. Executive Summary

This review covers the second slice of GitHub #707 after the review follow-up commit and a
rebase onto origin/main. Without `--answers`, `soos-setup` opens a ratatui full-screen wizard. It
has a pure `wizard` state machine, a pure `ui` renderer and a pure `progress` marker reader; the
`terminal` module lives in the binary only. The wizard runs only the setup script, as an argument
vector with no shell, and refuses root before it parses any argument. It relays the script's
stdout byte by byte and keeps only `(Step, Verdict)` pairs. It restores the terminal through a
drop guard and a panic hook, and it turns SIGINT, SIGQUIT, SIGTERM and SIGHUP into flags.

The previous review of this branch, at fingerprint `f11524a5…`, raised four MINOR findings and
one SUGGESTION. Commit `a7302f94` (formerly `7e427b98`) addresses all five (section 4). No CRITICAL, MAJOR or MINOR
finding remains.

Previous evidence, on the same production code before the follow-up:

- `cargo test --locked -p soos-setup-tui --all-features`: 41 passed;
- `cargo test --locked -p soos-invariants --all-features stw`: 5 passed;
- `cargo deny --locked check`: ok.

The coordinator is running the tests of this revision. This review did not re-run any build.

## 2. Test Changes

Mechanical listing from the frozen patch:

- **Test files touched:**
  - `crates/setup-tui/tests/it/{cli_tests,main,progress_tests,ui_tests,wizard_tests}.rs`;
  - `tests/invariants/src/setup_tui_crate_contract.rs`.
- **Removed or changed assertion lines (`^-.*assert`):** one, the STW12 dependency list
  `["serde", "toml", "thiserror"]`. The needle change in STW11 is in an `assert!` argument on a
  separate line.
- **New escape hatches** (`#[ignore]`, `should_panic`, tolerance): none.
- **Inline test modules:** none.
- **Follow-up commit:** it only adds tests. It adds `test_stw15_total_failed_runs_are_bounded`
  and `test_stw11_bare_script_name_runs_the_checked_file`, and changes no existing assertion.

Justification of the two changed assertions:

- **STW11** (`test_stw11_host_refusal_or_usage`)
  - The needle changes from "interactive wizard is not available yet" to "interactive wizard
    needs a terminal".
  - The old text was the placeholder for the missing interactive mode. Issue #707 requires that
    mode, so the placeholder has to go.
  - The test still asserts a refusal, and the exit-code check is kept. The new STW17 also
    asserts that the placeholder text is gone and that the script never ran.
  - Required and minimal.
- **STW12** (`test_stw12_light_dependencies_no_shell_no_privilege`)
  - The exact-equality allow-list gains `ratatui` and `signal-hook`.
  - The issue names ratatui, the first-slice ADR deferred the ratatui front end, and the new ADR
    records both crates.
  - The check stays an exact equality. The banned-string checks and the `[target.` check are
    unchanged.
  - Required and minimal.

## 3. Deep Reasoning Audit

### 3.1 Logic & Architecture

- **Defaults.** Every yes/no question defaults to "keep the current setting", which emits no
  option. `setup.sh` treats a missing option as "keep the current flag state" (see
  `presence_requested` and `lock_widget_will_be_off`). A skip either drops the answer or emits
  `--no-enroll`, `--no-remote` or `--skip-packages`. No path re-enables a feature. PASS.
- **Marker labels.** Checked against every `printf '[DONE|FAIL|SKIP] …'` in `setup.sh`: every
  phase label maps to a step. `state` and `preflight` are ignored on purpose. PASS.
- **`--skip-packages`.** `run_args` inserts it right after `--yes`. The STW12 drift guard checks
  that `setup.sh` parses it. PASS.
- **Total retry cap (follow-up).** `MAX_FAILED_RUNS = 6` bounds runs that fail across steps,
  where `Flow`'s `MAX_ATTEMPTS = 3` bounds a single step.
  - `failed_runs` grows on every run that does not end in Done.
  - `choices()` removes Retry once the cap is reached.
  - `apply_choice` now checks the wizard's own list, so `r` cannot get round the filter.
  - A skip that would need a new run ends the wizard instead.
  - The new test alternates Build and System failures until the cap is reached, and it also
    covers a skip after the cap. PASS.
- **Non-interactive mode.** It is unchanged, apart from the `./` prefix for a bare
  `--setup-script` value (section 3.6). PASS.

### 3.2 PAM Concurrency & Deadlines

- No PAM code changes, and the PAM stack is untouched. PASS.

### 3.3 Panic Safety & Fail-Closed

- No `unwrap`, `expect` or `panic!` in `src/`. Indexing uses `get`, and arithmetic saturates.
  PASS.
- **Drop guard.** It is created right after raw mode is turned on and runs on every path: an
  `?` error, a `return`, before each script run, and on unwind (`panic = "unwind"`).
- **Panic hook (follow-up).** It restores the terminal and then chains to the previous hook.
  The restore is harmless when the terminal is already restored. PASS.
- **Root.** `main` refuses uid 0, or an unreadable uid, before it parses arguments. PASS.

### 3.4 Signal Handling

- The flags use signal-hook's safe API, and the crate keeps `#![forbid(unsafe_code)]`. The
  handlers are reset on `exec`, so the child starts with default signal dispositions.
- **During a run.** The wizard keeps draining the script's output. A Ctrl-C reaches setup in the
  same process group, and its rollback never hits a closed pipe.
- **Follow-up.** The flags are checked again after leaving the full screen and before the spawn,
  which closes the SIGTERM-before-spawn window. When the wizard returns early, it prints the
  summary of the last state and starts no process. PASS.
- **SIGHUP during a run.** Writes to the terminal fail, reading continues, and the Enter wait is
  skipped. PASS.

### 3.5 Test Integrity & Anti-Weakening

- See section 2.
- The new tests can fail against a plausible wrong implementation:
  - the cap test fails if the counter resets per step, or if the `r` key is not filtered;
  - the bare-name test sets `PATH=/nonexistent`, so it fails unless `./name` is executed;
  - the earlier tests assert the exact argument vectors, choice lists and exit codes.
- PASS.

### 3.6 Memory, Bounds & Secrets

- **Bounds.** Lines are capped at 4096 bytes and the input fields have their own limits. The
  Enter wait reads at most 1024 bytes. PASS.
- **Stored data.** Only `(Step, Verdict)` is kept. The rest of each line never leaves the
  transient splitter buffer. PASS.
- **Script path (follow-up).** `script_path` turns a bare `--setup-script` value into
  `./<value>`, so the file checked as a regular file is the file that runs. An absolute value, a
  value that contains `/`, and the default `scripts/setup.sh` are unchanged. An empty value
  becomes `./`, a directory, which the regular-file check refuses. PASS.

### 3.7 Supply Chain & Automation

- The new dependencies are `ratatui 0.30.2` (no default features, `crossterm_0_29`) and
  `signal-hook 0.3.18`, under MIT or Apache-2.0.
- `time` and `palette` are locked as optional dependencies but are never compiled.
- `cargo deny` was green on the same lock file. The rebase did not touch `Cargo.lock` beyond this
  branch's additions.
- The Cargo.toml comment is reworded: crossterm and signal-hook are both new to `Cargo.lock`. PASS.

### 3.8 Rebase Integrity

- **Rebase onto #796.** `git range-diff` reports both commits as identical (`=`). The patch has
  the same 24 files, and #796 touched no `Cargo.*` file, so the lock file and the dependency
  review are unchanged.

- **ADR.** `AI/DECISIONS.md` has exactly one ADR "Setup Wizard Full-Screen Front End With
  ratatui".
- **Matrix IDs.** STW1 to STW17 each appear once. The one duplicate row ID the scan finds,
  DPRS02, comes from origin/main and is outside this diff.
- **Walkthrough.** 392 is unique and follows 391 (#794).
- **Records.** The `setup-tui` matrix header was edited in place, not duplicated. No conflict
  markers remain.
- PASS.

### 3.9 English-Only Policy

- All code, docs and UI strings are in English, and the UI is ASCII. PASS.

## 4. Detailed Findings & Action Items

The five items of the previous review are resolved by `a7302f94`:

- **M1** (per-step retry cap only): resolved by `MAX_FAILED_RUNS`, with a test.
- **M2** (SIGTERM between the key press and the spawn): resolved by a flag check before the spawn.
- **M3** (`PATH` lookup for a bare `--setup-script` value): resolved by the `./` prefix, with a
  test.
- **M4** (Cargo.toml and ADR wording): resolved.
- **S1** (panic message lost in the alternate screen): resolved by the panic hook.

Remaining:

- **[SUGGESTION]** `crates/setup-tui/src/wizard.rs` (`skip`): after the total cap, a skip that
  would need a run ends the wizard. The skipped step is still listed under "Skipped" (and
  `skip_packages` is set), although no run took place. The summary is slightly optimistic but
  harmless, because nothing ran.

## 5. Final Verdict

**VERDICT: APPROVED**
