# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `039ea053`
- **Reviewed-Diff-Fingerprint**: `cfb882f6021da0144f5ea9b1155e466caf92b5c2e0f5dc06ef76578634ef8be6`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Fifth round by the same first reader, after main (`039ea053`, #1061, setup restrictions) was merged. The previous round read
`24fe6018`.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face.

The author's claims hold. The added and removed lines of every file are those of the previous round, in the same order; outside
this report only the base commit in the plan report differs. Nothing under `crates/`, `tests/docker/`, `packaging/` or `nix/`
changed. The only conflict of the merge was this report, and no line of main was lost. The setup documents of main do not
contradict this change.

No CRITICAL or MAJOR defect was found. The two MINOR findings of the earlier rounds are still open.

Run on this tree: `soos-invariants` (1876 passed), `soos-pam` (227) and the 24 `face_service_scope` tests of `soos-daemon`,
without a failure. The full daemon suite passed in the previous round, on identical code. The mutations of the first round were
not repeated for the same reason.

Not run: the Docker harness, a mutation of the daemon, `shellcheck` on the new script, anything on real hardware. The last green
CI run seen is on `9ef4fdcd`; the run of `b0adf092`, the branch just before this merge, was in progress, and none of the head
`32106eae` was visible yet.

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

The changed setup tests (SSC12, SRD12, SRD18) belong to main and are not part of this diff.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge**: compared with a mechanical re-merge, it differs only in this report and the base commit of the plan report. Every
  line that main added since `3aa31918` is present. The three documents that both sides changed (the decisions, the matrix,
  `Docs/PACKAGING_AND_PROVISIONING.md`) carry both changes whole. PASS.
- **Setup documents of main**: they concern the phone companion and `remote.toml` only, and say nothing about which password is
  reported. The merged `setup.sh` still asks with `sudo -v`, or `doas true`, so the host table of `Docs/DAEMON.md` stays right.
  PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, an `Allow` after a refusal, two transactions in one process, the
  shipped stacks, the enrolment lookup**: code identical to the earlier rounds. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- Unchanged: no thread, async code or new socket exchange; 20 ms event budget. PASS.

### Panic Safety & Fail-Closed

- Unchanged: `setcred` returns `PAM_IGNORE` on every path, `PAM_SUCCESS` needs a daemon `Allow`, a failed enrolment lookup restarts
  nothing. PASS.

### Test Integrity & Anti-Weakening

- FBO19, FBO20, DMR15 and DMR18 pass. The evidence of FBO19 (CI run 52412429427 on `c3d95c3f`) stays valid for the PAM module, the
  daemon sources and the harness, which are identical at this head. PASS.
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

- **Second-Review-Fingerprint**: `cfb882f6021da0144f5ea9b1155e466caf92b5c2e0f5dc06ef76578634ef8be6`

Basis: my previous review covered commit 24fe6018. This one covers 32106eae, after the merge of main with GitHub #1061 (setup restrictions).

### Scenarios attempted

**Merge**
- The added and removed lines of this branch against main, before and after the merge, are the same lines in the same order, except the base commit in the plan evaluation. Nothing changed under `crates/`, `tests/docker/`, `packaging/` or `nix/`, nor in `scripts/install.sh`. The author's claim holds.
- The merge computed again from its two parents conflicts in one file only, the candid report (only its name was listed, its content was not read). Outside that file, the merge commit adds nothing but the base commit of the plan evaluation. `AI/DECISIONS.md` merged without a conflict; every entry is there once and the ADR of this change keeps its place.
- Lines of main missing at HEAD: only those that this change replaces on purpose. `setup.sh`, `scripts/` and the two setup contract modules are equal to main. PASS.

**Setup documents of main against this change**
- The new ADR of main, SRD18, SSC12 and `Docs/PACKAGING_AND_PROVISIONING.md` speak of the Funnel answer and of the keys of `remote.toml`. None speaks of the password report, the back-off, the dead-man rule or `pam_setcred`. No contradiction.
- `Docs/DAEMON.md` says that `./setup.sh` asks for the password with `sudo -v`, which does not report: still true in the merged `setup.sh`. PASS.

**Logic & architecture, PAM concurrency & deadlines, panic safety & fail-closed, memory, bounds & secrets**: the code of the patch is the one I reviewed. No report without an authenticate of the same handle, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**Test integrity**: the test part of the patch is unchanged; the changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). PASS.

**Supply chain & automation / English only**: nothing new in this patch. PASS.

### Findings

No finding.

### Not checked

- CI on this exact head. The cited run 52412429427 is on head c3d95c3f; the module, `crates/daemon/src` and the harness are the same since then, but `scripts/install.sh`, which the harness runs, changed in main with GitHub #1060. Part 8 was not run locally.
- The GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- GitHub #1061 itself was read only where it meets this change.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
