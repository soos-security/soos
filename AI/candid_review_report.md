# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `d53e09d8`
- **Reviewed-Diff-Fingerprint**: `841d685ae518fa2a568288b3a8b3ec92d6d238ac060400257297ffe857630fdf`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Second round by the same first reader, after three merges of main and a few changed sentences. The first round read the diff
at `03a8514c`; `c3d95c3f` differs from it only by the report of that round.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face. This code is unchanged: the patch of
`crates/`, `tests/docker/` and `tests/invariants/` against main is identical to the one of the first round, and `packaging/`
and `nix/` did not change. One wording of the claim is too wide: `tests/` as a whole did change, through main only.

The merges lost no line of main. The contradiction in `Docs/DAEMON.md` and the old CI reference of the first round are
corrected. No CRITICAL or MAJOR defect was found. Two MINOR findings of the first round are still open.

Run on this tree: `soos-pam` (all tests pass), the 18 `dmr` tests of `soos-daemon`, all 1869 tests of `soos-invariants`, and a
probe of the newly documented exception through the real libpam. The eleven mutations of `crates/pam/src/lib.rs` from the first
round, all detected, were not repeated because the code and its tests are identical.

Not run: the Docker harness (the log of CI run 52412429427 was read), a mutation of the daemon, `shellcheck` on the new script,
anything on real hardware. No CI run of the head `162cfba5` was visible at the time of this review.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `face_service_scope_tests.rs`, `crates/pam/tests/common/mod.rs`, `pending_report_libpam_tests.rs` (new),
`setcred_password_succeeded_tests.rs`, `Dockerfile.systemd`, `password_report_case.sh` (new),
`systemd_unit_acceptance_test.sh`, `face_service_scope_contract.rs`. The list and the removed assertions are the same as in the
first round. No `#[ignore]`, `should_panic`, tolerance or disabled module was added.

| Test | Change | Justification |
|---|---|---|
| `test_password_success_sends_one_password_succeeded_event_for_the_pam_user` | needs a refused authenticate first; the UID is that of the asked user, not an injected number | Owner's agreement of 2026-12-28, spec section 6; criterion 2 of #925 |
| `test_only_establish_cred_reports`, now `test_only_establish_or_reinitialize_cred_reports` | `REINITIALIZE` reports; `DELETE`, `REFRESH` and none stay silent | Owner's agreement; criteria 1 and 4 of #926 |
| `test_a_face_grant_is_consumed_by_one_setcred` | a second `setcred` alone sends nothing | Owner's agreement; criterion 1 of #925 |
| `test_dmr15_only_a_root_password_success_restarts_the_countdown` | the event names the enrolled UID instead of 1000; both assertions kept | Owner's agreement; criterion 4 of #925 |
| `test_a_transaction_soos_granted_by_face_is_not_a_password_success` | same expected result, now for both flags and after an earlier refusal | Stronger |
| `test_an_event_line_never_reports`, `test_unresolvable_user_never_reports`, `test_disabled_module_never_reports`, `test_absent_daemon_is_ignored_quietly` | same expected result; an authenticate runs first | Without it they would pass without testing anything |

The new tests in `setup_deps_contract.rs` and `setup_screen_contract.rs` belong to main (#1058), not to this diff.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge resolutions**: each merge was compared with a mechanical re-merge. The first two differ only in this report. The third
  had a conflict in `AI/DECISIONS.md`; both decisions are kept whole, without a marker. Against main, that file loses only the
  two older decisions that this change amends. Every line that main added since `ca9fcede` in the register, the matrix, the
  backlog and the two documents it touched is present. `setup.sh`, `scripts/`, `.github/` and `tests/browser/` equal main. PASS.
- **Documents against the merged `setup.sh`**: it still asks with `sudo -v`, as `Docs/DAEMON.md` says. PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, a face or key `Allow` after a refusal, two transactions in one
  process**: read again; correct and covered. PASS.
- **Shipped stacks** (Arch, Debian, Fedora, NixOS): unchanged; the face line comes before the password modules. PASS.
- **Dead-man rule**: `Ok(true)` only; the back-off reset stays independent of the enrolment. PASS.
- **New second exception** (`PAM_USER` changed after a refusal, to an account that an earlier line accepts): tried through
  libpam. It exists, but not for every earlier line: FINDING 3.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- No thread, async code or new socket exchange; the report keeps its 20 ms budget and the handle data is memory only. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect` or indexing in the new production code, all of it under `catch_unwind`. `setcred` returns `PAM_IGNORE`
  on every path; `PAM_SUCCESS` still needs a daemon `Allow`; a refused `pam_set_data` reports nothing. PASS.

### Test Integrity & Anti-Weakening

- **CI run 52412429427**: green, on head `c3d95c3f`. In its `systemd-unit` job part 8 passed and was not skipped. The module, the
  daemon and the harness at `162cfba5` are identical to that head, so the evidence cited by FBO19 is valid. PASS.
- SUA1 and the sourced file: FINDING 2, open.

### Memory, Bounds & Secrets

- The one new `unsafe` call is sound: private key, one stored type, value copied before the box is freed. One `u32` is stored,
  nothing secret is logged. No personal data in the added lines or the commit messages. PASS.

### Supply Chain & Automation

- Against main, the diff changes no `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` file. The version bumps come
  from main unchanged. PASS.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dispatcher.rs:1459` (`apply_password_succeeded`), with `crates/pam/src/lib.rs:363` — **open from the
  first round.** A process that already runs as the owner connects to a loopback `sshd` that accepts passwords, sends a wrong
  password, then logs in with a key on the same connection: "password required" ends without the password. It was reproduced
  through libpam up to the event, not with a real `sshd`. It grants no access, is not a regression (the key alone was enough
  before), and is disclosed. Correction: ignore the event when `is_remote_login_service(&event.service)`
  (`crates/admission/src/event_gate.rs:84`), or write in item (6) of the ADR why this option was rejected; it says neither.
- **[MINOR]** `tests/docker/systemd_unit_acceptance_test.sh:840` — **open from the first round.** SUA1 asserts that the harness "must
  never use sudo: the host is never modified"; the harness now uses `sudo` through a sourced file that the check does not read. The
  purpose is kept (host mode exits at line 303, FBO19 pins the container check) and the walkthrough says so. The owner's
  agreement covers four other tests. Tell the owner, and pin in FBO19 that the `source` line comes after the host-mode exit.
- **[SUGGESTION]** `Docs/PAM_MODULE.md:165`, `AI/DECISIONS.md:353`, `AI/architect_spec_password_success_report.md:109` — the second
  exception is stated for any earlier line that accepts the new account. libpam stops at that line when the module's `setcred`
  returns success, so the face line never runs. Measured with `sufficient` lines: `pam_succeed_if` leads to a report for the
  first user, `pam_listfile` to none. The text errs on the safe side. Add "when the `setcred` of that line is ignored".
- **[SUGGESTION]** `AI/DECISIONS.md:353` — item (7) says that the `sshd` case reports "because" the event line keeps the pending
  report. It reports without any event line too, as measured in the first round. Drop the reason.
- **[SUGGESTION]** `Docs/DAEMON.md:182` — open from the first round: with `Defaults targetpw` or `rootpw` the account asked is the
  target, not the user who typed, and `sudo-rs` was not checked.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `841d685ae518fa2a568288b3a8b3ec92d6d238ac060400257297ffe857630fdf`

Basis: my previous review covered commit 03a8514c. Commit c3d95c3f differs from it only by the candid report. Nothing under `crates/`, `tests/docker/`, `packaging/` or `nix/` differs between 03a8514c, c3d95c3f and HEAD 162cfba5, and main changed no file there either, so the code part of the patch is the one I read and tested before.

### Scenarios attempted

**Merges**
- The three merges replayed with `git show --remerge-diff`: the first two add nothing of their own. The third has one conflict (`AI/DECISIONS.md`, two new entries at the same place); both entries are kept once. It also carries the document changes listed below, with no commit of their own.
- Lines of main lost: none. In `AI/DECISIONS.md` two existing entries differ from main, each only by the amendment note of this change. `Docs/` and the matrix differ from main only by the lines of this change; workflow, setup scripts and browser tests are equal to main. No conflict marker is left. PASS.

**Logic & architecture**
- `pam_setcred` alone, the sequence of `sudo`, wrong then right password, two face lines, a user switched between two attempts, the NixOS order, a remote client, another handle of the same process: unchanged and correct. PASS.
- Daemon: only a root peer, only an enrolled UID, a failed lookup restarts nothing. PASS.

**New sentences against the code**
- The second residual case (first user refused, then `PAM_USER` changed to an account that an earlier line accepts) is now in the spec, the ADR and `Docs/PAM_MODULE.md`, and `Docs/DAEMON.md` refers to it. It matches the behavior I reproduced through libpam on the same code. The four documents agree. PASS, with one remark on precision below.
- CI run 52412429427: head c3d95c3f, conclusion success, and part 8 is logged as passed, not skipped. That head has the same module, daemon and harness as this one. The matrix and the walkthrough cite it correctly. PASS.

**PAM concurrency & deadlines / panic safety & fail-closed / memory, bounds & secrets**: same code, same result: handle data only, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**Test integrity**: the test part of the patch is unchanged. The changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). My nine mutants of `crates/pam/src/lib.rs` were killed on this same code in the previous round. PASS.

**Supply chain & automation**: the dependency bumps come from main and are not part of this patch. PASS.

**English only**: PASS.

### Findings

- **[SUGGESTION]** `Docs/PAM_MODULE.md:165` (also the end of the spec and item (7) of the ADR) — the second case is stated a little too widely. The report of the first user is sent only when `pam_sm_setcred` of the earlier accepting module returns `PAM_IGNORE` (`pam_succeed_if` as `sufficient`); in my probe the same module used as a jump over the face line (`[success=1 default=ignore]`) sent nothing. The sentence errs on the cautious side, so it may stay as it is.

The two findings of my previous round (the undocumented second case, the CI run of an earlier head) are corrected.

### Not checked

- CI on this exact head; part 8 was not run locally.
- The GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- The setup changes of main (#1058) were checked for the merge only, not reviewed.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
