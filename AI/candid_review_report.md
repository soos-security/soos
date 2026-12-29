# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `eb41097a`
- **Reviewed-Diff-Fingerprint**: `57a7e19dd621e9d8c5c6764f69dd9b714a074a5b89ec0e36d4444a72f5cb8d8f`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Seventh round by the same first reader, after main (`eb41097a`, #1063, PAM stack check of `soos-admin`) was merged. The previous
round read `7f391e89`.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face.

The author's claims hold. The added and removed lines of every file are those of the previous round, in the same order; outside
this report only the base commit in the plan report differs. The conflicts were this report and `AI/DECISIONS.md`, where both
entries are kept whole. No line of main was lost. The new stack check of main does not contradict this change.

No CRITICAL or MAJOR defect was found. The three MINOR findings of the earlier rounds are still open.

Run on this tree: `soos-pam` (227 passed when run alone), `soos-admin-cli` (555), `soos-invariants` (1876) and the 24
`face_service_scope` tests of `soos-daemon`. A first `soos-pam` run had the 8 failures of finding 3, just after another cargo command
had started in the same directory. The mutations of the first round were not repeated, because the code and its tests are
identical.

Not run: the Docker harness, a mutation of the daemon, `shellcheck` on the new script, anything on real hardware. CI was green on
`3266e3d5`, the branch just before this merge; no run of the head `37215fae` was visible yet.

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

The new tests of the stack check (PSK18 to PSK26) belong to main.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge**: compared with a mechanical re-merge, it differs only in this report, the resolved conflict of `AI/DECISIONS.md` and the base
  commit of the plan report. Every line that main added since `cad282a3` is present. Against main, the register differs only by the
  entry of this change and the notes in the two older entries that it amends. PASS.
- **Face line and event line in the stack check**: main counts a `pam_soos.so` rule as the face line only when it has no `event=`
  argument. This is the rule of the module: the event line never sets, takes or reports the pending value. PASS.
- **Several password modules**: main now explores a stack where `pam_unix.so` refuses an account and a later module accepts it. It is
  the case for which the event line keeps the pending report here. The two descriptions agree. PASS.
- **Reach of `setcred`**: the new text of `Docs/DISTRIBUTION_DEPLOYMENT.md` says nothing about `pam_setcred` or the end of "password
  required", and the stack lines that it shows are unchanged. The check covers the `auth` phase and writes nothing. PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, face and key grants, two transactions in one process, the enrolment
  lookup**: code identical to the earlier rounds. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- Unchanged: no thread, async code or new socket exchange; 20 ms event budget. PASS.

### Panic Safety & Fail-Closed

- Unchanged: `setcred` returns `PAM_IGNORE` on every path, `PAM_SUCCESS` needs a daemon `Allow`, a failed enrolment lookup restarts
  nothing. PASS.

### Test Integrity & Anti-Weakening

- FBO19, FBO20, DMR15 and DMR18 pass. The evidence of FBO19 (CI run 52412429427 on `c3d95c3f`) stays valid for the PAM module,
  `dispatcher.rs` and the harness, which are identical at this head. PASS.
- The module that the libpam tests load: FINDING 3, open.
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
- **[MINOR]** `crates/pam/tests/pending_report_libpam_tests.rs:179` (`built_module`) — **open since the sixth round, seen again.** The
  tests load `libpam_soos.so`, a file name shared by every build of the module in one build directory. The test builds of
  `soos-daemon` and `soos-admin-cli` write it without the feature `test-daemon-uid`. If one of them runs at the same time, 8 of
  the 9 tests fail with "the face line asked the daemon", which names the wrong cause, and
  `test_setcred_without_authenticate_reports_nothing` passes without testing anything. In this round a test build of `soos-daemon`
  was seen running just before the failed run, and the suite passed alone. CI builds with one set of features and is not concerned; nor
  is the shipped code. Correction: make `built_module` refuse a module without the feature, with a message that says so.
- **[SUGGESTION]** `Docs/DAEMON.md` section 1.4, host table, `sudo` row — open: with `Defaults targetpw` or `rootpw` the account asked
  is the target, not the user who typed, and `sudo-rs` was not checked.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `57a7e19dd621e9d8c5c6764f69dd9b714a074a5b89ec0e36d4444a72f5cb8d8f`

Basis: my previous review covered commit 7f391e89. This one covers 37215fae, after the merge of main with GitHub #1063 (PAM stack check of `soos-admin`).

### Scenarios attempted

**Merge**
- The added and removed lines of this branch against main, before and after the merge, are the same lines in the same order, except the base commit in the plan evaluation. The merge computed again from its two parents conflicts in two files: `AI/DECISIONS.md` and the candid report (its name was listed, its content was not read). The author's claim holds.
- `AI/DECISIONS.md`: main's new entry and the ADR of this change are both there once, with their text unchanged, and no conflict marker is left. Outside the candid report the merge commit adds nothing else but the base commit.
- Lines of main missing at HEAD: only those that this change replaces on purpose. `pam_check.rs` is equal to main; nothing changed in the module, the daemon, the protocol, the harness or the packaging. PASS.

**The PAM stack check of main against this change**
- The check takes as the face rule a `pam_soos.so` line without an `event=` argument, the same rule that the module uses: only that line leaves a pending report, and the `event=password-failed` line neither leaves nor clears one. PASS.
- It counts the face rule as `PAM_IGNORE` on the password path. This is the case in which the module leaves its report. PASS.
- It describes accounts accepted by a module after `pam_unix` (`pam_sss`, `pam_ldap`, `pam_krb5`, `pam_winbind`). This agrees with the reason why the event line keeps the report: such a module may still accept. PASS.
- It simulates the authentication phase only, and says that `done` ends a stack that has not failed. My documented second residual case is about the `pam_setcred` phase, where libpam goes on after a `sufficient` module whose hook returns `PAM_IGNORE`. The new texts of main make no statement about that phase, so there is no contradiction. PASS.
- `pam check` and `gdm enable` only read or refuse stacks; no stack that this change describes gets a new line. PASS.

**Logic & architecture, PAM concurrency & deadlines, panic safety & fail-closed, memory, bounds & secrets**: the code of the patch is the one I reviewed. No report without an authenticate of the same handle, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**Test integrity**: the test part of the patch is unchanged; the changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). PASS.

**Supply chain & automation / English only**: nothing new in this patch. PASS.

### Findings

- **[SUGGESTION]** `AI/walkthroughs/514_password_success_report.md:42` — open from my previous round: the walkthrough cites FBO15 and FBO18 for "a face or key `Allow` forgets an earlier refusal", and both use a face `Allow` only. The behavior with a key is right (my probe on the same module code), but no committed test covers it. A short case in `crates/pam/tests/key_relay_tests.rs` would close it. It does not block this change.

### Not checked

- CI on this exact head. The cited run 52412429427 is on head c3d95c3f; the module and the harness are the same since then, `scripts/install.sh` and `crates/daemon/src/hwkey_unlock.rs` changed in main. Part 8 was not run locally.
- The GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- GitHub #1063 itself was read only where it meets this change.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
