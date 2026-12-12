# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/setup-phase-model`
- **Base (merge-base)**: `5cdfe3d1`
- **Reviewed-Diff-Fingerprint**: `22c75ab7a2d69ef650b1e4368eb9f8a4e57bc434d32829743b3b3bcd4b7ecb08`
- **Audited Files**: `scripts/setup.sh`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/ui.rs`,
  `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/phase_retry_tests.rs`,
  `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`,
  `tests/invariants/src/lockscreen_installer_contract.rs`, `AI/BACKLOG.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_phase_model.md`,
  `AI/walkthroughs/401_setup_phase_model.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/SETUP_TUI_CRATE.md`

## 1. Executive Summary

The branch extends `scripts/setup.sh --only-phase` from `enrollment` to
`enrollment|companion|lockscreen`. The two new values are user phases. Each of them:
- is refused as root and with `--system-phase` (exit 2);
- never sets `ESCALATE`;
- refuses every option of another phase.

The companion run also checks its earlier-phase outputs read-only before any change. The wizard
gains `RetryScope::Companion` after exit 5 and `companion_retry_args`. Both build their companion
options with the same `push_companion_options` helper as `setup_args`.

I found no CRITICAL or MAJOR defect. The full-run path is unchanged in effect: every guard edit
reduces to the previous expression when `ONLY_PHASE` is empty, and the rest is re-indentation.
Three MINOR notes and one SUGGESTION follow.

## 2. Test Changes

Mechanical listing over the frozen patch:

- **Removed lines in test files.** There are two, both in
  `crates/setup-tui/tests/it/phase_retry_tests.rs`:
  - the module doc comment, which was extended;
  - the `use` line, which was widened to import `companion_retry_args` and `setup_args`.

  No assertion or `#[test]` was removed or changed.
- **New escape hatches.** None: no `#[ignore]`, `should_panic`, tolerance or epsilon.
- **Inline test modules.** None touched.
- **New tests.** All additive:
  - SET45: three tests in `setup_user_phase_contract.rs`.
  - SET46: two tests in `lockscreen_installer_contract.rs`, plus a `Harness::run_bare` helper
    (no `--no-remote` or `--no-enroll`).
  - SET47: one test in `setup_contract.rs`.
  - STW21 and STW22: three tests in `phase_retry_tests.rs`.

SET45–SET47 run the real `scripts/setup.sh` in the existing stub harness: a fake root, a call
log, and `STUB_AS_ROOT`. They assert:
- the exit codes;
- the absence of `uid=0`, `sudo`, `--system-phase`, package, cargo-env, `install.sh`, `add-user`,
  enrollment and readiness calls;
- that the fake-root tree is byte-equal (`root_tree` / `tree`);
- idempotence;
- the rollback on failure (exit 5).

A plausible wrong implementation would fail them: one that escalates, builds `install.sh`,
accepts `--lock-widget`, or skips the group or socket precondition.

Run under the build lock:
- `cargo test -p soos-invariants --all-features set4`: 7 passed, including the 6 new
  SET45–SET47 tests.
- `cargo test -p soos-setup-tui --all-features`: 56 passed.
- `bash -n scripts/setup.sh`: OK.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Full run unchanged.** Checked with `git diff -w`. With `ONLY_PHASE` empty, each changed
  guard reduces to its old form:
  - the `--system-phase` artifact-dir guard: `ONLY_PHASE != enrollment` behaves like
    `-z ONLY_PHASE` for both a full run and enrollment;
  - `phase_builds` and `phase_escalates` are both true;
  - `resolve_companion` and `detect_packages companion` still run;
  - the plan block moved into an `else` branch with the same content.

  `SYSTEM_ARGS` is untouched, and SET47 pins its full-run form. PASS.
- **Enrollment path.** Unchanged. `--enroll-other-user` is still accepted for enrollment only,
  and the dispatch now tests `== enrollment` instead of `-n`. PASS.
- **Wizard.**
  - `setup_args` output is unchanged: the same validated pushes, in the same order, moved into
    `push_companion_options` after the same early `--no-remote` return.
  - STW21 checks that the retry tail equals the end of the full command.
  - `RetryScope::Companion` applies only when the flow waits on `Step::Companion`, the outcome
    is `CompanionFailed` (exit 5), and the companion was not answered off.
  - An exit-2 precondition refusal falls back to the full retry.

  PASS.

### Privilege (no path to root)

- **Root start.** `--only-phase companion|lockscreen` started as root, under sudo
  (`SUDO_USER`), or with `--system-phase` hits `usage_error` (exit 2). The check runs right after
  parsing, before any detection. Tested in SET45, SET46 and SET47. PASS.
- **Mixing in options to reach root steps.**
  - `--push-sender`, `--artifact-dir`, `--reinstall`, `--skip-packages`, `--presence`,
    `--lock-widget` and `--no-remote` are refused for every phase.
  - `--local-seat` without `--system-phase` was already refused.
  - `ESCALATE` stays empty, because `phase_escalates` is false.
  - The only `as_root` callers are the enrollment branch and the full-run tail, and the
    user-phase branches `exit` before both.

  PASS.
- **`--user` naming another account.**
  - Companion: `resolve_companion` skips when `TARGET_USER != BUILD_USER`, so the run is refused
    with "nothing to retry".
  - Lock screen: `gnome_enable_blocker` blocks a session user that is not the target.

  PASS.
- **Allow-list.** One `case` label on the exact value, and `*` exits 2. SET47 parses the label
  and checks ten other phase names. PASS.

### Precondition checks (fail closed)

- **Refused, exit 2, read-only, before the plan:** soos not installed (`ENROLL_BIN`), a skipped
  companion, the user not in the `soos` group, no cargo.
- **Push sender.** Refused when its units are installed but the socket is not both enabled and
  active. A failed query also counts as "not active", so it fails closed. Missing units continue,
  as in the full run (SKIP, push unavailable).
- **Camera view.**
  - `daemon.toml` `absent` or `unreadable`: refused.
  - `link`, `elsewhere` or `manual`: the run continues, as in the full-run root step, which
    SKIPs these states and never writes.
- **Races.** `daemon_preview_state` and the lock-widget flag read (`-e || -L`) are unchanged
  read-only helpers. No privileged decision rests on them in these modes: a TOCTOU can only
  change what an unprivileged run prints or skips.

PASS.

### PAM Concurrency & Deadlines

Not applicable: the PAM crate is not touched.

### Panic Safety & Fail-Closed

- No `unwrap` or `expect` in the new production Rust.
- `companion_retry_args` returns `CompanionOff`, `InvalidValue` or `Conflict`, and the wizard
  maps any error to `Action::None`.
- Every shell refusal exits non-zero before any change.

PASS.

### Memory, Bounds & Secrets

No new logging of a login, a secret or `remote.toml` content. The existing bounded queries
(`run_bounded`) are reused. PASS.

### Supply Chain & Automation

No dependency, CI or hook change. PASS.

### English-Only Policy

Code, comments, docs, the ADR, the walkthrough and the commit messages are in English. The only
non-ASCII characters are typographic dashes and matrix check marks. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/setup.sh` `companion_only_preconditions`: an `unreadable` `daemon.toml`
  is refused, although the full run tolerates it.
  - Full run: the root half reads an administrator-made 0600 file, SKIPs it as manual, and the
    run continues, so it can still end with exit 5.
  - Companion-only retry offered after that exit 5: it always refuses with exit 2 on such a host,
    and the wizard then falls back to the full retry.

  This fails closed and is documented ("only root creates or reads it"), so it is not a defect.
  Consider distinguishing the refusal message for an existing unreadable file ("exists but is
  not readable by you"), so that "run setup without --only-phase first" does not loop.
- **[MINOR]** `tests/invariants/src/setup_user_phase_contract.rs`: two precondition branches
  have no test, the "no cargo" branch and the `unreadable` camera-view branch (only `absent` is
  tested). Add stub cases in a follow-up.
- **[MINOR]** The lock-screen run reads `<sysconfdir>/soos/lockwidget.disable` as the
  unprivileged user (`-e || -L`). If an administrator made `/etc/soos` non-searchable, the flag
  reads as absent (on).
  - This is the same pre-existing read as the user half of a full run, so it is not a
    regression.
  - The ADR wording "a flag that exists or is a link means off" holds only when the directory is
    traversable.
- **[SUGGESTION]** The companion-only run does not query the `companion` package group. Today
  that group holds only the printed Tailscale tools, so this changes nothing. If the group ever
  gains a build dependency, mention the skipped query in the plan line.

## 5. Final Verdict

**VERDICT: APPROVED**
