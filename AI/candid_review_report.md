# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `42370c78`
- **Reviewed-Diff-Fingerprint**: `f7fff8c90a261c550a11ef3eedc55c30c89feb6e798fac19349c6d2c9857037d`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/513_password_success_report.md`, `Docs/{CI_CD_AND_SECURITY,DAEMON,IPC_PROTOCOL,PACKAGING_AND_PROVISIONING,PAM_MODULE}.md`, `crates/daemon/src/{dead_man,dispatcher}.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/{pending_report_libpam,setcred_password_succeeded}_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/{Dockerfile.systemd,password_report_case.sh,systemd_unit_acceptance_test.sh}`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Second review, after a rebase onto `42370c78` and the corrections of the first (fingerprint `269b2007…`, CHANGES_REQUESTED). The blocking
finding is corrected. No critical or major finding is left; one minor finding and one suggestion remain, neither in the changed code.

- **Production code**: `crates/pam/src`, `crates/daemon/src` and `crates/protocol/src` are identical to the commit first reviewed
  (`be14b364`). The analysis of the first review was made on this same code; section 3 repeats its result.
- **Changed since**: one new test, one `ssh` option in part 8, the documents, the walkthrough number.
- **Rebase**: #1052 touches the `soos-cli` menu only. In the registers, the change removes no line of `origin/main` except the four that it
  amends (two ADR headers, FBO15, DMR15). `soos-cli` still asks for the password with `sudo -v` (`crates/cli/src/elevate.rs:39`).

Run by the reviewer on this tree: all of `soos-pam` with all features (passed), the 24 `face_service_scope` tests of `soos-daemon` (passed),
all of `soos-invariants` (1851 passed), clippy with `-D warnings` on `soos-pam` and `soos-daemon`, `cargo fmt --check`,
`scripts/candid_review.sh`, `sync_issue.py --check`, 60 repeated runs of each of the two report suites (no failure), one mutation. Not run:
the workspace gate, `cargo deny`, ShellCheck, part 8 of the systemd harness (no Docker, so FBO19 waits for its first CI run), a real
`sudo`, a real GNOME unlock (FBO21).

### State of the first findings

1. **[MAJOR] Corrected**: `Docs/DAEMON.md:181-182` and `:190-193`, `Docs/PAM_MODULE.md:165`, item (7) of the ADR and the spec limit the promise to a
   `sudo` that asks for the password and runs a command, and exclude `sudo -v`, `sudo -l` and `soos-cli`. The remedy `sudo -k true` is right:
   `-k` takes no argument, with a command it ignores the ticket (sudo(8)), and a command goes through `init_session`, where sudo 1.9.15p5
   calls `pam_setcred(0x8)`.
2. **[MINOR] Corrected**: FBO18 and the walkthrough give four failures one at a time, more in parallel, as measured.
3. **[MINOR] Corrected**: `-o ConnectionAttempts=10`, inside the 30 s limit.
4. **[MINOR] Corrected**: `test_a_lookup_that_spends_the_budget_still_reports` fails when the line it covers is removed.
5. **[SUGGESTION] Corrected**: the stack without the `event=` line is a named residual risk.
6. **[SUGGESTION] Not followed, with a valid reason**: DUI50 pins the words of the settings page to the design that the owner approved.

## 2. Test Changes

Changed with the owner's agreement, as section 6 of the spec lists them:

- `test_password_success_sends_one_password_succeeded_event_for_the_pam_user`: an authenticate runs first; same assertions.
- `test_only_establish_cred_reports` → `test_only_establish_or_reinitialize_cred_reports`: `REINITIALIZE` now reports; `DELETE`, `REFRESH` and no
  flag still do not.
- `test_a_face_grant_is_consumed_by_one_setcred`: the second report needs a new authenticate.
- `test_dmr15_only_a_root_password_success_restarts_the_countdown`: UID 1000 → the enrolled UID.

The face-granted, event-line, disabled, unresolvable-user and absent-daemon tests keep their result and run an authenticate first, without which
they would pass vacuously. No other existing test is changed by this branch. SUA1 is not edited: part 8 sits in a sourced file, which
the walkthrough discloses, and refuses to run outside a container. New: 8 tests through the real libpam, 6 in
`setcred_password_succeeded_tests.rs`, DMR18, FBO19, FBO20. No `#[ignore]`, no tolerance.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `setcred` without an authenticate, several authenticates on one handle, two soos lines in one stack, a face or key `Allow`, `PAM_USER` changed by
  `sudo`, the frozen chain of `pam_setcred`: no wrong and no missing report. PASS.
- Every row of the host table was compared with the programs of Ubuntu 24.04 (`sudo`, `su`, `cron`, the polkit helper, the GDM worker) or with
  the facts of the issues. PASS.

### PAM Concurrency & Deadlines
- Handle data is memory only; the event keeps its 20 ms budget; no thread, no process-global state. PASS.

### Panic Safety & Fail-Closed
- Every path of `setcred` returns `PAM_IGNORE`; an error of `pam_get_data` or `pam_set_data` means no report. PASS.

### Test Integrity & Anti-Weakening
- The five mutations caught in the first review concern unchanged code and tests; the sixth is now caught. PASS.

### Memory, Bounds & Secrets
- The `unsafe` read is sound: private key, one stored type, copied before it is replaced. One UID, nothing logged. No personal data in the
  diff. PASS.

### Supply Chain & Automation
- No new dependency; three distribution packages in the pinned test image, their services masked. Part 8 checked by reading only. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/settings/src/sections/protection.rs:327-329` (not changed by this branch, also pinned by DUI50) — the settings page says that the face
   is refused "until your password is accepted at a login or sudo prompt". The password that `soos-cli` asks for is a `sudo` prompt and does
   not count. The change makes the sentence true for the usual `sudo`, where it was false before, so it does not block. The walkthrough
   names only the dead-man sentence. Put both sentences to the owner in one follow-up.
2. **[SUGGESTION]** `Docs/DAEMON.md:182` — `./setup.sh`, at the root of the repository, also asks for the password with `sudo -v` (`setup.sh:1082`;
   `scripts/setup.sh` is another file). The row stays true, since it excludes every `sudo -v`; naming it next to `soos-cli` would help a reader.

## 5. Final Verdict

**VERDICT: APPROVED**
