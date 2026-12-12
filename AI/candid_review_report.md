# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/setup-wizard-phases`
- **Base (merge-base)**: `572511ec` (rebased onto #805)
- **Reviewed-Diff-Fingerprint**: `26e8cd5a828f58ed0f58d4c3649ccf3dd6a24b75c219fbb6859289fd402da95e`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_phase_retry.md`, `AI/walkthroughs/399_setup_wizard_enrollment_retry.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/input.rs`, `crates/setup-tui/src/lib.rs`, `crates/setup-tui/src/terminal.rs`, `crates/setup-tui/src/ui.rs`, `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/input_tests.rs`, `crates/setup-tui/tests/it/main.rs`, `crates/setup-tui/tests/it/phase_retry_tests.rs`, `scripts/setup.sh`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

This is the second review of the branch, renewed after the rebase onto #805. It covers three
commits:
- `7ed76b4e`: `setup.sh --only-phase enrollment` and the wizard's `RetryScope`;
- `6a38529c`: the fix for the previous review's findings;
- `0a2f706b`: a new `input::KeyReader` that replaces crossterm's event reader, so a hung-up
  wizard exits 129 instead of spinning.

The previous MAJOR finding is fixed. In enrollment-only mode the root half no longer receives
`--artifact-dir`, and the option is refused there. A new SET44 case covers a `CARGO_TARGET_DIR`
holding `..`. The two previous MINOR findings and the SUGGESTION are also addressed.

The new input reader:
- reads only on request;
- is bounded;
- cannot panic on any byte;
- leaks the ratatui terminal only on the exit-129 paths;
- keeps `#![forbid(unsafe_code)]`.

No CRITICAL or MAJOR finding remains. One MINOR finding and two SUGGESTIONs are recorded below.

**Rebase check (onto #805, `572511ec`).** `git range-diff` shows that all three commits are
patch-identical to the reviewed `2c5a85ff`, `6bdda824` and `27e0a6b5`. Nothing was damaged:
- `AI/DECISIONS.md` holds exactly one "Setup Wizard Retries Face Enrollment Alone" ADR;
- walkthroughs `399_setup_wizard_enrollment_retry.md` and `400_crate_size_assessment.md` are both present;
- `AI/VERIFICATION_MATRIX.md` has no duplicate row ID;
- the diff contains no conflict marker.

Checks run before the rebase, on the identical patches: `bash -n scripts/setup.sh` is clean. Through the build lock, SET44 passed, the
`soos-setup-tui` tests passed (53, including STW18, STW19 and STW20), and
`cargo clippy -p soos-setup-tui --all-targets --all-features -D warnings` is clean.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched:
  - `crates/setup-tui/tests/it/main.rs`: module registration only.
  - `crates/setup-tui/tests/it/phase_retry_tests.rs`: new (STW18, STW19).
  - `crates/setup-tui/tests/it/input_tests.rs`: new (STW20).
  - `tests/invariants/src/setup_contract.rs`: new SET44.
- Removed or changed assertions of existing tests: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, a tolerance): **none**.

Inside the branch, SET44's state check was tightened by `6a38529c`: the two-key `contains` became
a whole-file equality plus a key check. That is a strengthening of a test the branch itself adds.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Full run unchanged.** `git diff -w` shows that the plan block is only wrapped in
  `if/else/fi` on `ONLY_PHASE`. These are gated only when `ONLY_PHASE` is set:
  `resolve_companion`, `detect_packages`, `resolve_target_dir`, `resolve_build_user`,
  `check_target_dir_owner` and `check_cargo_config_ancestors`. With `ONLY_PHASE` empty, the full
  run is byte-for-byte the previous logic. PASS.
- **Empty paths are never used.** In enrollment-only mode `TARGET_DIR` and `ARTIFACT_DIR` are
  empty. Every use of them is in code skipped or never reached in this mode: the plan `else`
  branch, the companion build, the build step, the full-run escalation and `phase_system`. PASS.
- **Root half.**
  - `--system-phase` requires `--artifact-dir` unless `ONLY_PHASE` is set.
  - `--only-phase` plus `--artifact-dir` is refused with exit 2.
  - `run_enrollment_only` exits on every path before `phase_system`.

  PASS.
- **`..` target directory.** The new SET44 case (`CARGO_TARGET_DIR=../repo/target`) completes the
  retry with exit 0, and no logged call carries `--artifact-dir`. PASS.
- **Wizard retry.** After exit 3, Retry runs `--yes --only-phase enrollment [--user X]`. The full
  command stays in `last_args` for later full retries and skips, and the caps are unchanged.
  PASS.

### PAM Concurrency & Deadlines
No change under `crates/pam`. N/A, PASS.

### Panic Safety & Fail-Closed
- **`parse_keys`.** Every access uses `get` and the index advances with `saturating_add`. Each
  inner loop consumes at least one byte, so the work is linear in the chunk (at most
  `READ_CHUNK` = 256 bytes). No byte value can panic. Inputs tried mentally:
  - a lone ESC;
  - `ESC [` with no final byte;
  - `\r` at the end of the chunk;
  - bytes 0x80-0xff;
  - empty input.

  All are handled. PASS.
- **`read_chunk`.**
  - `buf.get(..n).unwrap_or(&[])` cannot panic.
  - EOF and any error give `Closed`.
  - `Interrupted` is retried at most 64 times in a row.

  PASS.
- **`KeyReader`.**
  - **Helper thread.** It loops on the request channel. It ends after `Closed`, or when the
    chunk receiver is gone. When the `Sender` is dropped, it ends at its next `recv`.
  - **Pending reads.** At most one read is pending: a request is sent only when `pending` is
    false.
  - **No read during a run.** `Action::Run` can only follow `Poll::Keys`, which clears
    `pending`. So no read is pending while `setup.sh` owns the terminal, and `wait_for_enter`
    never competes with the helper for the stdin lock. That rules out a deadlock.
  - **Exit.** At process exit a helper still blocked in `read` is not joined, and std's exit
    cleanup flushes stdout only, so the process cannot hang at exit.

  PASS.
- **`ManuallyDrop`.** `leave` leaks the terminal only when `code == EXIT_HANGUP`. On every other
  exit (`Quit`, a signal without SIGHUP) the terminal is dropped normally, and the `Restore` guard
  always drops when `drive` returns.
  - Drop order is unchanged: the terminal drops before the guard.
  - The leak happens only on paths that end the process.
  - Before a run, the terminal and the guard are dropped explicitly, as before.

  PASS.
- **Signals and spawn.**
  - Signals are still checked before the script is spawned (`signals.any()` after the drops).
  - The new `hangup` check runs even before the drops.
  - SIGHUP keeps setting `terminate`, so the "never start the script" behaviour is unchanged.

  PASS.
- **Behaviour change (accepted).** `drive` returning `Err`, which only happens when the full
  screen cannot be entered, now gives 129 instead of `wizard.exit_code()`. This is consistent
  with "the terminal failed", and it is never a success code.

### Test Integrity & Anti-Weakening
- **SET44** runs the real script in the stub harness. It now compares the whole state file
  (`state == state_before` with only `enrolled` flipped) and covers the `..` case. It is not
  vacuous. PASS.
- **STW20** would fail against these plausible wrong implementations:
  - a reader that retries on EOF or EIO (read-count assertions of exactly 1);
  - an unbounded EINTR loop (exactly `MAX_INTERRUPTED_READS`);
  - a read-ahead reader (`reads == 1` after keys are returned, plus `!pending()`);
  - a wrong key map.

  PASS.
- **STW18 and STW19**: as in the first review, they assert the exact argument vectors, the
  bounded retries and the screen texts for both scopes. PASS.
- **SUGGESTION:** `drive`, `leave` and the exit-129 mapping in `terminal.rs` have no automated
  test. They need a pty; a pty-based test that closes the master would pin the 3-hour-spin
  regression end to end.

### Memory, Bounds & Secrets
- **Bounds.** Reads are bounded to 256 bytes per request, with one request in flight, and the
  channels carry at most one chunk at a time.
- **State file.** Atomic `mktemp` under `umask 077`, `chmod 0600`, `mv -f`; root-owned; symbolic
  links refused. The setup-owned keys are kept, and the docs now state that the observed values
  are recomputed.
- **Secrets.** No secret, frame or embedding is logged. The camera tips are fixed strings.

PASS.

### Supply Chain & Automation
- No dependency was added. crossterm is still used only for raw mode, the alternate screen and
  the cursor; its event reader is no longer called.
- In `scripts/setup.sh`:
  - the root-half arguments are an array;
  - the root half validates every value again (`valid_user_name`, `absolute_dir`, the
    `--distro` allow-list);
  - `require_value` rejects values that start with `-`;
  - `--only-phase` accepts only the literal `enrollment`.

PASS.

### English-Only Policy
All added code, comments, docs, test strings and commit messages are in English. PASS.

### `forbid(unsafe_code)`
`#![forbid(unsafe_code)]` is present in `crates/setup-tui/src/lib.rs` and
`crates/setup-tui/src/main.rs` (whose module is `terminal.rs`). `ManuallyDrop::new` is safe.
PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/setup-tui/src/terminal.rs` (`KeyReader::spawn(io::stdin())`): the reader
  wraps the process-wide buffered `Stdin`.
  - **Mechanism.** A 256-byte read through `Stdin` calls `fill_buf`, which can take up to 8 KiB
    from fd 0.
  - **Effect.** Bytes beyond the first chunk, for example from a large paste or from type-ahead
    in one burst, stay in the parent's buffer. `setup.sh`, which reads fd 0 directly, never sees
    them. Later they reach the wizard as keys, or satisfy `wait_for_enter`'s `read_line` early.
    Keys after an action key in the same chunk are also dropped by the `break` in `drive`.
  - **Impact.** It affects typed-ahead input only, never security or exit codes.
  - **Fix.** Read from an unbuffered duplicate of fd 0, for example
    `io::stdin().as_fd().try_clone_to_owned()` into a `File`, which needs no `unsafe`.
- **[SUGGESTION]** Add a pty-based test of `drive` that closes the pty and expects exit 129 in
  bounded time with no panic, to cover `leave` and the hang-up mapping end to end.
- **[SUGGESTION]** `parse_keys` treats an escape sequence split across two reads as Esc plus
  characters, which is rare on a raw-mode terminal. A short carry-over of an incomplete trailing
  sequence would remove it.

## 5. Final Verdict

**VERDICT: APPROVED**
