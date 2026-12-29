# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `3aa31918`
- **Reviewed-Diff-Fingerprint**: `862fd74ee777b199dc40dacc45301f95f9d348702f4dd83710e50aabbcaed93a`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Fourth round by the same first reader, after main (`3aa31918`, #1060, master key provisioning) was merged. The previous round
read `fb1503c8`.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face.

The author's claims hold. The added and removed lines of every file are those of the previous round, in the same order; outside
this report only the base commit in the plan report differs. The decision of this change has the same text and only moved to its
date. The merge lost no line of main, and main's change of the store errors does not reach `BiometricStore::exists`.

No CRITICAL or MAJOR defect was found. The two MINOR findings of the earlier rounds are still open.

Run on this tree: the integration tests of `soos-daemon` (1107 passed), `soos-biometric-store` (161), `soos-pam` (227) and
`soos-invariants` (1876), without a failure. The mutations of the first round were not repeated, because the code and its tests
are identical.

Not run: the Docker harness, a mutation of the daemon, `shellcheck` on the new script, anything on real hardware. CI was green
on `9ef4fdcd`, the branch just before this merge; no run of the head `24fe6018` was visible yet.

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

The new tests about sealed keys, installation and setup belong to main.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge**: compared with a mechanical re-merge, it differs only in this report, the place of one decision and the base commit of the
  plan report. Every line that main added since `1697fd6e` is present. `packaging/`, `scripts/`, `setup.sh`, `.github/`, `nix/`
  and `crates/biometric-store/` equal main. PASS.
- **Decision register**: the decision of this change stands after "Second Independent Candid Review" and before the three entries of
  2026-12-29. Its text is unchanged. Without it and the two older decisions that it amends, the file equals main's. PASS.
- **`BiometricStore::exists`**: main changed only the texts of two errors about a key kept in two forms. They arise when the key is
  opened or sealed; `exists` only looks at the template file and never touches the key, and `store.rs` is unchanged. The
  dispatcher tests for `Ok(true)` and never reads an error text. PASS.
- **Key in two forms**: opening the key then fails when the pipeline is built, before the dispatcher exists. No countdown can restart
  from such a state. PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, an `Allow` after a refusal, two transactions in one process, the
  shipped stacks**: code identical to the earlier rounds. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- Unchanged: no thread, async code or new socket exchange; 20 ms event budget. PASS.

### Panic Safety & Fail-Closed

- Unchanged: `setcred` returns `PAM_IGNORE` on every path, `PAM_SUCCESS` needs a daemon `Allow`, a failed enrolment lookup restarts
  nothing. PASS.

### Test Integrity & Anti-Weakening

- DMR15 and DMR18 pass. The evidence of FBO19 (CI run 52412429427 on `c3d95c3f`) stays valid for the PAM module, the daemon sources
  and the harness, which are identical at this head. PASS.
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

- **Second-Review-Fingerprint**: `862fd74ee777b199dc40dacc45301f95f9d348702f4dd83710e50aabbcaed93a`

Basis: my previous review covered commit fb1503c8. This one covers 24fe6018, after the merge of main with GitHub #1060 (master key provisioning).

### Scenarios attempted

**Merge**
- The added and removed lines of this branch against main, before and after the merge, are the same lines in the same order, except the base commit in the plan evaluation. The author's claim holds.
- One conflict, in `AI/DECISIONS.md` (two entries added at the end). Main's new entry is kept, and the ADR of this change moved, with its text unchanged, from the end to its date: after "Second Independent Candid Review", before the three entries of 2026-12-29. No entry is doubled and no conflict marker is left. `git show --remerge-diff` shows nothing else than that and the base commit.
- Lines of main missing at HEAD: only those that this change replaces on purpose. `Docs/PACKAGING_AND_PROVISIONING.md`, changed on both sides, holds main's new text and the row of part 8. PASS.

**This branch with the new key code of main**
- In `crates/biometric-store/src` main changed only the text of two errors in `error.rs` (`KeySealIncomplete`, `SealedKeyMismatch`). `BiometricStore::exists` can return neither: it reads the metadata of the template path and never opens a key. `store.rs`, `crates/daemon` and `crates/pam` are unchanged by main, so the dispatcher behaves as before. PASS.
- A store whose key is missing or in two forms: the daemon does not start, so no event is honored and no countdown restarts (fail closed, as before). PASS.
- The install script used by the Docker harness changed in main, not here. It creates a key as before when there is neither a key in another form nor a template, which is the first install of the harness; a later run finds the key. By reading, part 8 is not affected. PASS.

**Logic & architecture, PAM concurrency & deadlines, panic safety & fail-closed, memory, bounds & secrets**: the code of the patch is the one I reviewed. No report without an authenticate of the same handle, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**Test integrity**: the test part of the patch is unchanged; the changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). PASS.

**Supply chain & automation / English only**: nothing new in this patch. PASS.

### Findings

No finding.

### Not checked

- CI on this exact head. The cited run 52412429427 is on head c3d95c3f; the module, `crates/daemon/src` and the harness are the same since then, but `scripts/install.sh`, which the harness runs, is not. Part 8 was not run locally.
- The GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- GitHub #1060 itself was read only where it meets this change.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
