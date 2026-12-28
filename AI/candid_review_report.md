# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `fix/gui-password-window`
- **Base (merge-base)**: `c2093f1f`
- **Reviewed-Diff-Fingerprint**: `bb47d8137de94feb479e3f37fbf1caa0c206d8d740aaf12c8c6debd994298578`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/509_gui_password_window.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui/src/app.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/password_window_tests.rs`

## 1. Executive Summary

Second review, of the amended commit `ca3f6852` (GitHub #1047). The first review approved `ee9d38a5` with three minor
findings; the full delta between the two commits was read, and all three are corrected. The app starts every `pkexec`
with `--disable-internal-agent`, reads the start of its standard error in a thread, and names a session without a
password window. No call site is missed, and the argument vectors and program paths are unchanged. No critical, major or
minor defect is open; two suggestions of the first review stay, and one on layout is new.

Run by the reviewer on this commit: the `soos-gui` library tests (7 passed), its `it` suite (628 passed, 1 failed:
`test_dui160_the_input_reaches_the_program`, the known failure of this NixOS host, which has no `/usr/bin/cat`), the
`app::` window tests, which need the `readme-capture` feature (35 passed), `cargo fmt --all -- --check` (clean) and `scripts/candid_review.sh` (passed).
Not run: clippy (the coordinator reports it clean), the full workspace gate, a Nix build of the package, and `pkexec`
with a program. The real refusal by `pkexec` was checked from its manual and binary, not observed.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

| Change | Justification |
|---|---|
| `crates/gui/tests/it/password_window_tests.rs` added, five `test_dui164_*` tests | New contract, matrix row DUI164 |
| `crates/gui/tests/it/main.rs`: one `mod` line added | Registers the new module |
| `crates/gui/src/app/tests.rs`: `test_dui164_the_dialog_says_what_to_do_without_a_password_window` added at the end | New contract, matrix row DUI164 |

The patch removes no assertion and no test attribute, adds no `#[ignore]`, `should_panic` or tolerance, and edits no
existing test.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Missed call sites: searched the whole repository. The only starts of `pkexec` are the profile list, `pkexec_status`,
  the template import and `run_program`; all use `pkexec_command`. `draft.rs` and `feature_control.rs` name
  `PKEXEC_PROGRAM` only as a runner program, which `program_command` turns into `pkexec_command`. The CLI, companion, setup wizard, admin CLI
  and Quickshell files start none. PASS
- Option: the manual and `--help` of polkit 127 document `--disable-internal-agent`. It is placed before the program,
  so the vector after it, which selects the polkit action, is unchanged. PASS
- Classification: the binary holds the exact text "Error executing command as another user: No authentication agent
  found." and separate texts for "Not authorized" and "Request dismissed". The text is in none of the 25 translation
  catalogues shipped with polkit 127. 126 stays "password not given"; any other 127 stays "not allowed". PASS
- The refusal reaches `note_result` as the exact constant from all paths (`save_system`, `run_checked`, list, import,
  status), so the dialog opens. The dialog and its
  words are now tested. PASS
- NixOS: `"/usr/bin/pkexec"` still occurs once, in `privileged.rs`, where `nix/package.nix` replaces it.
  `program_command` compares with the same constant, so the redirection holds after the substitution. PASS
- Walkthrough: the journal of the host shows four failures with "No session for cookie", and `polkitd` replaced about
  0.1 s after the agent had registered. PASS
- Advice for a desktop that starts no agent: the dialog now also says to start the polkit agent. PASS

### PAM Concurrency & Deadlines

- `crates/pam` is untouched. PASS
- Reader thread: it drains standard error to the end, so a program that writes much never blocks. It is joined only on
  127, where `pkexec` normally ran nothing that could hold the pipe. A background child left after a success does not
  delay the result (tested with `sleep 5 &`). PASS
- Standard error is piped only by the paths that start `pkexec` (`run_asking` sets it itself); every other program gets
  `/dev/null` as before this change, so no reader thread is started for `systemctl`. PASS
- Oversized list and deadline: the child is still killed and reaped, `Complaint` is dropped without a join, and the
  thread ends with the pipe. Every started child is waited for on each normal path, so no new zombie. PASS

### Panic Safety & Fail-Closed

- No `unwrap`, `expect` or indexing added in production code. A thread that cannot start or that panics gives the older
  "not allowed" words. No failure becomes a success. PASS

### Test Integrity & Anti-Weakening

- The new tests fail without the option, without the classification, or if the reader blocked. The new
  `test_dui164_a_program_named_pkexec_gets_the_option` fails if `program_command` loses the redirection that Save and the
  switches rely on. PASS

### Memory, Bounds & Secrets

- At most 512 bytes of standard error are kept, in the reader thread, and only a boolean leaves it. Nothing is shown or
  logged. The template still goes through standard input only. PASS
- `pkexec_status` no longer passes the standard error of the program to the terminal. PASS

### Supply Chain & Automation

- No dependency, script or workflow change. PASS

### English-Only Policy

- Code, documents and commit message are in English. PASS

## 4. Detailed Findings & Action Items

Corrected since the first review: the redirection of `PKEXEC_PROGRAM` and the dialog have tests, the dialog names both
remedies, and standard error is piped for `pkexec` only, as the comment of `ProgramRunner::run` now says.

- **[SUGGESTION]** `crates/gui-onboarding/src/privileged.rs:391` — if the app is killed while the password window is
  open, the helper later writes to a pipe without a reader, and a Rust `eprintln!` then panics; `/dev/null` did not have
  this effect. The action fails and nothing is reported as saved, so this is only worth knowing.
- **[SUGGESTION]** `crates/gui/src/app.rs:1607` — the question before closing with a paused service shows the cause
  without the advice that the other dialog gives.

- **[SUGGESTION]** `crates/gui-onboarding/src/feature_control.rs:581`, `Docs/GUI_APPLICATION.md:258` — the two edited
  lines are much longer than the text around them; wrap them.

## 5. Final Verdict

No critical, major or minor finding.

**VERDICT: APPROVED**
