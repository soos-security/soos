# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/setup-root-phase-retry`
- **Base (merge-base)**: `e1e28447`
- **Reviewed-Diff-Fingerprint**: `e056d3b45dad805b880480016b6fcf1c1f0c842c78be2d8c2d716192fe04e286`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_setup_root_phase_retry.md`, `AI/walkthroughs/404_setup_root_phase_retry.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`,
  `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/terminal.rs`,
  `crates/setup-tui/src/ui.rs`, `crates/setup-tui/src/wizard.rs`,
  `crates/setup-tui/tests/it/main.rs`, `crates/setup-tui/tests/it/phase_retry_tests.rs`,
  `crates/setup-tui/tests/it/wizard_tests.rs`, `scripts/setup.sh`,
  `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

GitHub #707.8 part 2. `scripts/setup.sh --only-phase` now also accepts `access`, `presence` and
`lock-widget`. Each runs the unchanged phase function in the root half, behind exactly one
escalation, with its own rollback journal. Before it runs, a read-only precondition checks that
the system is installed and verified: in the user half (exit 2) and again as root (exit 4). The
wizard retries one of these phases alone after an exit 1 whose own `[FAIL]` marker names that
phase. On exit 0 it queues the full command once, and the terminal driver runs it at once. This
follows the owner decision of 2026-12-12. The companion retry still never escalates, and its
refusal messages now point to the whole setup.

No CRITICAL or MAJOR defect was found. Two MINOR and one SUGGESTION items are listed below.

Tests run (through the build lock, shared target, after touching the sources):
- `bash -n scripts/setup.sh`: OK.
- `soos-invariants set4` (9 passed) and `set5` (3 passed).
- `soos-setup-tui`: all 59 tests in `tests/it` passed.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`.

**Removed or changed lines in test files:**
- `crates/setup-tui/tests/it/main.rs`: a module doc line was reworded and one `use` line was
  widened (it now also imports the new items). No assertion is involved.
- **STW15** (`wizard_tests.rs`): the expected retry after an exit 1 with a Presence `[FAIL]`
  changed from `--yes` to `--yes --only-phase presence`. The owner decision requires it: a
  root flag phase that failed is retried alone. The test still checks the action exactly and
  keeps the rest of its regression sequence (the exit 40 that follows and the flow state). This
  is the minimal change. Not a weakening.
- **SET47** (`setup_contract.rs`):
  - The allow-list label is now `enrollment|companion|lockscreen|access|presence|lock-widget`.
  - `--help` must document the three new phases.
  - `access`, `presence` and `lock-widget` left the refused list.
  - The refusal message text was updated.

  The owner decision requires all four changes. The refused list also gained `camera-view`,
  `lockwidget` and `Access`, so case sensitivity and near-miss names are now pinned. The
  refused list is therefore stricter. Not a weakening.

**New escape hatches:** none (no `#[ignore]`, no `should_panic`, no tolerance).

**New tests:**
- SET48–SET52 drive the real `scripts/setup.sh` in the stub harness:
  - exactly one escalation, and no install, cargo, enrollment or systemctl mutation;
  - per-phase rollback, with the snapshot of the whole tree equal before and after;
  - the group from an earlier run kept;
  - an idempotent second run;
  - the preconditions in both halves, and `--artifact-dir` refused in the root half;
  - the full-run order kept.
- STW23–STW25 cover:
  - the retry arguments;
  - scope selection;
  - a continuation taken exactly once;
  - exits 2 and 4 falling back to a full retry;
  - an exit 1 without the phase's marker.

A plausible wrong implementation (a shared journal, a second escalation, a missing
precondition, or a continuation after a failure) fails at least one of these tests.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Allow-list.** I tried `--only-phase Access`, `lockwidget` and `camera-view`: each exits 2.
For the option allow-list:
- `presence` refuses `--lock-widget`, and `lock-widget` refuses `--presence`;
- both refuse `--enroll-other-user`, `--no-enroll`, `--reinstall`, `--skip-packages`,
  `--no-remote` and the companion options;
- `--artifact-dir` and `--push-sender` stay refused.

PASS.

**Root half.** `--system-phase` with `--only-phase` and an `--artifact-dir` is refused. Without
`--only-phase`, it still requires `--artifact-dir`. The user phases with `--system-phase` are
still refused by the "never as root" rule. PASS.

**Precondition.** Every check in `root_phase_missing` is read-only:
- the binaries are executable;
- `getent group soos` succeeds;
- `download_models.sh --check-only` passes;
- `is-enabled` passes.

As root, it runs before the journal is armed and before any mutation. The models directory has
mode 0755, so the user-half check can read it. Checks a full run performs that this one skips:
- build equality, which is by design (the system phase never runs alone);
- `is-active`, the master key and the PAM template, none of which the flag phases need.

See MINOR 2.

**Symlinks and TOCTOU.** `root_preflight` still runs and refuses symlinks at `/etc/soos` and at
both flags. Both phase functions check the symlink again just before they write, and use
`set -C`. There is no new path. PASS.

**`--user`.**
- A non-root `--user other` escalates through the caller's own sudo, as a full run already
  does.
- Root without `--user` falls back to the invoking user.
- uid 0 is refused.
- `read_state` refuses a state file that records another user.

No new escalation path. PASS.

**Full run.** The plan lines moved into `plan_access`, `plan_presence` and `plan_lock_widget`.
Their bodies are unchanged, and they are called in the same order after the system plan. The
only behaviour change in `fail_and_rollback` is a line guarded by `-n ONLY_PHASE`.
`run_system_phase` keeps one journal over access, presence, lock widget and push sender, which
SET51 pins. PASS.

**Wizard markers.** `last_failed_marker` is read from the report of this run only, before the
merge. Scope selection needs both `outcome == Failed` (exit 1) and the awaiting step equal to
that marker.

Spoofing: a child line that prints `[FAIL] presence` can at most select a phase-only retry. That
retry is idempotent, and its success runs the full command the user already confirmed. It cannot
skip a check or gain privilege.

`lock screen (GNOME)` also maps to `Step::LockScreen`, but the user-side lock-screen step never
prints `[FAIL]`, so it cannot be mistaken for a lock widget failure. PASS.

**Continuation.** The continuation is queued only when all of these hold:
- `outcome == Done`;
- the scope is a root phase;
- `may_run()` is true;
- the last arguments are not empty;
- the flow is `Running`.

The new `running_scope` is `FullRun`, so a continuation can never chain into another one. A
failed continuation increments `failed_runs` and goes through the usual scopes. PASS.

### PAM Concurrency & Deadlines

Not touched (no `crates/pam` change). PASS.

### Panic Safety & Fail-Closed

The new Rust code has no `unwrap`, `expect` or indexing. `let _ = self.flow.step_succeeded()`
ignores a state error, but it is guarded by `matches!(..., Running(_))`. Every failure in the
script exits non-zero, and no error path reaches success. PASS.

### Test Integrity & Anti-Weakening

See section 2. Both changed assertions are required by the owner decision and are minimal. PASS.

### Memory, Bounds & Secrets

Every new subprocess is bounded (`run_bounded`). `download_models.sh --check-only` is the same
call `system_up_to_date` already makes. No secret is logged. The state file is written through
the existing atomic 0600 path. PASS.

### Supply Chain & Automation

No change to `Cargo.*`, `.github/` or `deny.toml`. The script changes are reviewed above. PASS.

### English-Only Policy

No non-English text was found in the added lines. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/setup-tui/src/terminal.rs` (`drive`, continuation block): the binary-side
  loop that runs `take_continuation()` is not exercised by any test. Only the `Wizard` state
  machine is (STW24). Add a driver-level test with a stub script later. This blocks nothing:
  the loop is short, and each step is bounded by the existing signal checks.
- **[MINOR]** `scripts/setup.sh` (`root_phase_missing`): the docs call the system "installed
  and verified", but the check omits `is-active`, the master key and the PAM template that
  `system_up_to_date` checks. Harmless for the three flag phases, which need none of them. Name
  them in the spec, or say "installed and enabled", so a future phase does not rely on more
  than is checked.
- **[SUGGESTION]** `crates/setup-tui/src/command.rs` (`root_phase_retry_args`): when
  `answers.presence` or `answers.lock_widget` is unset, the phase-only retry only reports. This
  is consistent with the original full command, because the phase cannot fail without its
  option. A doc line saying so would help.

## 5. Final Verdict

**VERDICT: APPROVED**
