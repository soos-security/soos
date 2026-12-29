# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `1697fd6e`
- **Reviewed-Diff-Fingerprint**: `d1444d0e0e6b3c7081593c8c9f2f2da05da692a2668df93ec14cd9988311d5b7`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Third round by the same first reader, after main (`1697fd6e`, #1059, `soos-enroll rekey`) was merged. The previous round read
`162cfba5`.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face.

The author's claims hold. The changes of this branch to `crates/`, `tests/`, `packaging/` and `nix/` against main are the same,
line for line, as in the previous round. Outside this report, only the wording of the two residual cases changed (the decision,
`Docs/PAM_MODULE.md`, the spec), and the base commit in the plan report. The merge lost no line of main, and the rekey change
does not disturb the enrolment check of the dispatcher.

No CRITICAL or MAJOR defect was found. The two MINOR findings of the earlier rounds are still open; both suggestions about the
wording of the residual cases are closed.

Run on this tree: `soos-daemon` integration tests (1107 passed), `soos-biometric-store`, `soos-pam` and `soos-invariants` (1869
passed), all green. The mutations of the first round were not repeated, because the code and its tests are identical.

Not run: the Docker harness, a mutation of the daemon, `shellcheck` on the new script, a rekey next to a running daemon,
anything on real hardware. CI was green on `d8d03687`, the branch just before this merge; no run of the head `fb1503c8` was
visible yet.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

The list is the same as in the previous rounds: `face_service_scope_tests.rs`, `crates/pam/tests/common/mod.rs`,
`pending_report_libpam_tests.rs` (new), `setcred_password_succeeded_tests.rs`, `Dockerfile.systemd`,
`password_report_case.sh` (new), `systemd_unit_acceptance_test.sh`, `face_service_scope_contract.rs`. This diff adds no
`#[ignore]`, `should_panic`, tolerance or disabled module.

| Test | Change | Justification |
|---|---|---|
| `test_password_success_sends_one_password_succeeded_event_for_the_pam_user` | needs a refused authenticate first; the UID is that of the asked user, not an injected number | Owner's agreement of 2026-12-28, spec section 6; criterion 2 of #925 |
| `test_only_establish_cred_reports`, now `test_only_establish_or_reinitialize_cred_reports` | `REINITIALIZE` reports; `DELETE`, `REFRESH` and none stay silent | Owner's agreement; criteria 1 and 4 of #926 |
| `test_a_face_grant_is_consumed_by_one_setcred` | a second `setcred` alone sends nothing | Owner's agreement; criterion 1 of #925 |
| `test_dmr15_only_a_root_password_success_restarts_the_countdown` | the event names the enrolled UID instead of 1000; both assertions kept | Owner's agreement; criterion 4 of #925 |
| `test_a_transaction_soos_granted_by_face_is_not_a_password_success` | same expected result, now for both flags and after an earlier refusal | Stronger |
| `test_an_event_line_never_reports`, `test_unresolvable_user_never_reports`, `test_disabled_module_never_reports`, `test_absent_daemon_is_ignored_quietly` | same expected result; an authenticate runs first | Without it they would pass without testing anything |

The new test in `crates/daemon/tests/it/config_tests.rs` and those of the two stores and of `soos-enroll` belong to main.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge**: compared with a mechanical re-merge, it differs only in this report, the three reworded documents and the base commit
  of the plan report. Every line that main added since `d53e09d8` is present, except those of this report file, which each branch
  overwrites. Main's new decision and its matrix component stand next to those of this branch, whole. PASS.
- **`BiometricStore::exists` after the rekey change**: main did not touch `store.rs`, so the call and its three answers are the
  same. A rotation rewrites each template by an atomic rename over the old file, and the staged key uses another file name; a
  lookup during a rotation therefore still finds the template. PASS.
- **Same directory on both sides**: the dispatcher asks the store of the pipeline, opened on `[pipeline] biometrics_dir`.
  `soos-enroll` now reads the same key of `daemon.toml`. With a relocated store, an account enrolled by the CLI without options
  is therefore now one that the dispatcher sees as enrolled; before, it could be written elsewhere. The change of main helps
  this branch. PASS.
- **Empty store**: `exists` answers `Ok(false)`, the countdown is not restarted, the back-off is still reset. PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, an `Allow` after a refusal, two transactions in one process, the
  shipped stacks**: code identical to the earlier rounds. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- Unchanged: no thread, async code or new socket exchange; 20 ms event budget. PASS.

### Panic Safety & Fail-Closed

- Unchanged: `setcred` returns `PAM_IGNORE` on every path, `PAM_SUCCESS` needs a daemon `Allow`, a failed enrolment lookup restarts
  nothing. PASS.

### Test Integrity & Anti-Weakening

- DMR15 and DMR18 pass with the store crate of main. The evidence of FBO19 (CI run 52412429427 on `c3d95c3f`) stays valid: the
  PAM module, the daemon sources and the harness are identical at this head. PASS.
- SUA1 and the sourced file: FINDING 2, open.

### Memory, Bounds & Secrets

- Unchanged: the one new `unsafe` call is sound, one `u32` is stored, nothing secret is logged. No personal data in the added
  lines or in the commit messages of the branch. PASS.

### Supply Chain & Automation

- Against main, no `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` file changes. PASS.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dispatcher.rs:1459` (`apply_password_succeeded`), with `crates/pam/src/lib.rs:363` — **open since the
  first round.** A process that already runs as the owner connects to a loopback `sshd` that accepts passwords, sends a wrong
  password, then logs in with a key on the same connection: "password required" ends without the password. It was reproduced
  through libpam up to the event, not with a real `sshd`. It grants no access, is not a regression (the key alone was enough
  before), and is disclosed. Correction: ignore the event when `is_remote_login_service(&event.service)`
  (`crates/admission/src/event_gate.rs:84`), or write in item (6) of the decision why this option was rejected; it says neither.
- **[MINOR]** `tests/docker/systemd_unit_acceptance_test.sh:840` — **open since the first round.** SUA1 asserts that the harness
  "must never use sudo: the host is never modified"; the harness now uses `sudo` through a sourced file that the check does not
  read. The purpose is kept (host mode exits at line 303, FBO19 pins the container check) and the walkthrough says so. The
  owner's agreement covers four other tests. Tell the owner, and pin in FBO19 that the `source` line comes after the host-mode
  exit.
- **[SUGGESTION]** `Docs/DAEMON.md:182` — open: with `Defaults targetpw` or `rootpw` the account asked is the target, not the user who
  typed, and `sudo-rs` was not checked.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `d1444d0e0e6b3c7081593c8c9f2f2da05da692a2668df93ec14cd9988311d5b7`

Basis: my previous review covered commit 162cfba5. This one covers fb1503c8, after the merge of main with GitHub #1059 (`soos-enroll rekey`).

### Scenarios attempted

**Merge**
- The branch's own changes against main, before and after the merge, are identical for `crates/`, `tests/`, `packaging/`, `nix/`, `scripts/` and the Cargo files. In `AI/` and `Docs/` exactly four lines differ: the wording of the residual cases in the ADR, the spec and `Docs/PAM_MODULE.md`, and the base commit in the plan evaluation. The author's claim holds.
- `git show --remerge-diff` finds no conflict and only those four edits, made inside the merge commit. No line of main is lost: every line of main that is missing is one that this change replaces on purpose. The two files of the reviewed patch changed on both sides are `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md`; both sides are present. PASS.

**This branch with the new rekey code**
- `BiometricStore::exists` and the whole of `store.rs` are unchanged by main, and so is `crates/daemon/src`. The dispatcher asks the same store that the pipeline opened in the configured directory. PASS.
- Password reported during a rotation: each template is replaced by an atomic rename, so `exists` never sees an enrolled account as absent. PASS.
- Rotation refused or interrupted, template readable with neither key: `exists` tests the file and does not decrypt, so the account still counts as enrolled, as before the merge. PASS.
- The new empty-store refusal and the parser of the store paths are used by `soos-enroll`, not by the event path. PASS.

**Logic & architecture, PAM concurrency & deadlines, panic safety & fail-closed, memory, bounds & secrets**: the module, the daemon condition and the protocol comment are byte for byte those I reviewed. No report without an authenticate of the same handle, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**New sentences against the code**: the second residual case now names `pam_succeed_if`, the module with which I reproduced it; this answers my previous remark. The three documents agree with each other and with `Docs/DAEMON.md` section 1.4. PASS.

**Test integrity**: the test part of the patch is unchanged; the changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). PASS.

**Supply chain & automation / English only**: nothing new in this patch. PASS.

### Findings

No finding.

### Not checked

- CI on this exact head. The cited run 52412429427 is on head c3d95c3f; the module, `crates/daemon/src` and the harness are the same since then. Part 8 was not run locally.
- The GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- GitHub #1059 itself was read only where it meets this change.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
