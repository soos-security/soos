# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `cad282a3`
- **Reviewed-Diff-Fingerprint**: `cbb67bd8e7d5086012f35b0d2d3e47b2823aa78d305781242562afd4bae4af4b`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

Sixth round by the same first reader, after main (`cad282a3`, #1062, security key sticks and PIN protocol) was merged. The previous
round read `32106eae`.

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value once
and reports it. The daemon restarts the dead-man countdown only for an enrolled face.

The author's claims hold. The added and removed lines of every file are those of the previous round, in the same order; outside
this report only the base commit in the plan report differs. The only conflict of the merge was this report, and no line of main
was lost. The key unlock of main and the pending report work together: a probe of the PIN relay left no pending report after a key
`Allow`, and left one after every refusal.

No CRITICAL or MAJOR defect was found. The two MINOR findings of the earlier rounds are still open. One new MINOR finding concerns
the new libpam tests: they fail when another cargo command replaces the module they load. This happened during this review.

Run on this tree: `soos-daemon` integration tests (1108 passed), `soos-hwkey-adapter` (92), `soos-invariants` (1876), `soos-pam`
(227 passed in a separate build directory, after a first run with 8 failures explained in finding 3). The mutations of the first
round were not repeated, because the code and its tests are identical.

Not run: the Docker harness, a mutation of the daemon, `shellcheck` on the new script, a real security key, anything else on real
hardware. CI was green on `e5e2d7b9`, the branch just before this merge; no run of the head `7f391e89` was visible yet.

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

The new security key tests (HWK50 to HWK53, HWP9, HWP10) belong to main.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge**: compared with a mechanical re-merge, it differs only in this report and the base commit of the plan report. Every line
  that main added since `039ea053` is present. The three documents that both sides changed (the decisions, the matrix,
  `Docs/DAEMON.md`) carry both changes whole. `crates/pam`, `dispatcher.rs`, `dead_man.rs` and the harness are unchanged. PASS.
- **Key `Allow`**: whatever the mode (`key_only`, `key_and_face`, `fallback`), the relay ends with the same `Response` as the face, and
  the module decides on its verdict alone. Probed in the PAM relay with a mock daemon and key: after the right PIN,
  `PAM_SUCCESS` and no pending report, also when one was left before. PASS.
- **Key refused**: a wrong PIN, no PIN, a replayed token and a stalled daemon each leave the pending report, so a password typed
  next is reported. A panic in the PIN prompt leaves none: the face stays refused (fail closed), as the spec says. PASS.
- **Key without PIN protocol 2** (new in main): the daemon answers `Unavailable` without a prompt, before any relay. For the module
  this is an ordinary refusal: the pending report stays and the password counts. PASS.
- **Dead-man rule**: a key `Allow` still restarts the countdown in the dispatcher itself, without the enrolment check, as the owner
  decided; a password needs an enrolled face. Main did not touch either path. PASS.
- **`setcred` alone, `sudo` after a change of `PAM_USER`, two transactions in one process, the shipped stacks**: code identical to the
  earlier rounds. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1, open.

### PAM Concurrency & Deadlines

- Unchanged: no thread, async code or new socket exchange; 20 ms event budget. PASS.

### Panic Safety & Fail-Closed

- Unchanged: `setcred` returns `PAM_IGNORE` on every path, `PAM_SUCCESS` needs a daemon `Allow`, a failed enrolment lookup restarts
  nothing. PASS.

### Test Integrity & Anti-Weakening

- DMR15, DMR18 and the key tests of main (HWK29 fallback, HWK35, HWK53) pass together. The evidence of FBO19 (CI run 52412429427 on
  `c3d95c3f`) stays valid for the PAM module, `dispatcher.rs` and the harness, which are identical at this head. PASS.
- The module that the libpam tests load: FINDING 3.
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
- **[MINOR]** `crates/pam/tests/pending_report_libpam_tests.rs:179` (`built_module`) — **new.** The tests load `libpam_soos.so`, a file
  name shared by every build of the module in one build directory. The test builds of `soos-daemon` and `soos-admin-cli` write it
  without the feature `test-daemon-uid`. If one of them runs while the libpam tests run, 8 of the 9 tests fail with "the face line
  asked the daemon", which names the wrong cause, and `test_setcred_without_authenticate_reports_nothing` passes without testing
  anything. This fits the 8 failures seen once in this review, in a directory that other sessions use too, and was reproduced by
  putting such a build in place. Commands run one after the other are safe, because cargo rebuilds the module each time. CI builds
  with one set of features and was green. The failure is loud and the shipped code is not concerned. Correction: make `built_module`
  refuse a module without the feature, with a message that says so (for example by looking for `daemon_uid` handling).
- **[SUGGESTION]** `Docs/DAEMON.md` section 1.4, host table, `sudo` row — open: with `Defaults targetpw` or `rootpw` the account asked
  is the target, not the user who typed, and `sudo-rs` was not checked.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `cbb67bd8e7d5086012f35b0d2d3e47b2823aa78d305781242562afd4bae4af4b`

Basis: my previous review covered commit 32106eae. This one covers 7f391e89, after the merge of main with GitHub #1062 (security key sticks and PIN protocol).

### Scenarios attempted

**Merge**
- The added and removed lines of this branch against main, before and after the merge, are the same lines in the same order, except the base commit in the plan evaluation. The merge computed again from its two parents conflicts only in the candid report (its name was listed, its content was not read), and the merge commit adds nothing else. The author's claim holds.
- Lines of main missing at HEAD: only those that this change replaces on purpose. `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` and `Docs/DAEMON.md`, changed on both sides, hold both. PASS.

**This branch with the security key changes of main**
- `crates/pam`, `crates/protocol`, `crates/ctap-pin`, `dispatcher.rs` and `dead_man.rs` are not changed by main. The one daemon change gives the refusal of a key without PIN protocol 2 its own name (`NoPinRelay`); the answer stays `Unavailable` / `InternalError`.
- Own probe on the relay harness of `key_relay_tests.rs`, in a private copy, with an older pending report already in the transaction. Right PIN and touch (`Allow`): the report is gone. Wrong PIN, no PIN, foreign token, daemon that stalls after the PIN hash: a report is pending, so the password that follows counts. A panic in the PIN prompt: nothing is pending (fail closed). PASS.
- A key that can no longer unlock (PIN protocol 1 only): the daemon sends no challenge and answers a refusal; the module takes the same path as for a refused face, so the password that follows is reported. PASS.
- Fallback mode: the key step runs only when the camera is unavailable; its answer reaches the module as the single final verdict, so there is one decision per authenticate. PASS.
- A stick or key `Allow` restarts the dead-man countdown in the dispatcher without asking for an enrolled face, as the ADR and `Docs/DAEMON.md` say. PASS.
- The new texts of main do not mention `pam_setcred`, the back-off or the countdown: no contradiction. PASS.

**Logic & architecture, PAM concurrency & deadlines, panic safety & fail-closed, memory, bounds & secrets**: the code of the patch is the one I reviewed. No report without an authenticate of the same handle, 20 ms event ceiling, `PAM_IGNORE` on every `setcred` path, one `u32` stored. PASS.

**Test integrity**: the test part of the patch is unchanged; the changed assertions are in the four tests of section 6 of the spec (the owner's agreement was given to me as a fact). One gap, below.

**Supply chain & automation / English only**: nothing new in this patch. PASS.

### Findings

- **[SUGGESTION]** `AI/walkthroughs/514_password_success_report.md`, constraint 3 of section 5 (tests in `crates/pam/tests/key_relay_tests.rs`) — it says that a face or key `Allow` forgets an earlier refusal and cites FBO15 and FBO18, but both use a face `Allow` only. The behavior is right (probe above), because both answers go through the same match, yet no committed test would fail if a later change treated the key relay apart. A short case in `key_relay_tests.rs` with a feedback that keeps the pending report would close it. It does not block this change.

### Not checked

- CI on this exact head. The cited run 52412429427 is on head c3d95c3f; the module and the harness are the same since then, `scripts/install.sh` and `crates/daemon/src/hwkey_unlock.rs` changed in main. Part 8 was not run locally.
- A real security key or stick, the GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- GitHub #1062 itself was read only where it meets this change.
- `clippy`, `cargo deny` and the full workspace test run.

**SECOND_VERDICT: APPROVED**
