# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/password-success-report`
- **Base (merge-base)**: `ca9fcede`
- **Reviewed-Diff-Fingerprint**: `ce55d040e6e81d7ad017c83ce7649a72a64e459a884053e7a3d0a01cfcad6605`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_password_success_report.md`, `AI/walkthroughs/514_password_success_report.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `crates/daemon/src/dead_man.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/pam/src/lib.rs`, `crates/pam/tests/common/mod.rs`, `crates/pam/tests/pending_report_libpam_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/protocol/src/types.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/password_report_case.sh`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`

## 1. Executive Summary

The face line stores the UID it was asked for in the PAM handle when it does not grant; `pam_sm_setcred` takes that value
once and reports it. The daemon restarts the dead-man countdown only for an enrolled face. The code does what GitHub #925 and
#926 ask, and every acceptance criterion has a test or a real-program run. No path turns an error into `PAM_SUCCESS`, and no
CRITICAL or MAJOR defect was found.

Three MINOR findings remain. The first two concern one residual path that was reproduced: a refused password followed by a
key on the same loopback `sshd` handle still reports. It is disclosed in two documents and denied by a third.

What was run on this diff: `soos-pam` (all test binaries pass), the 18 `dmr` tests of `soos-daemon`, all 1859 tests of
`soos-invariants`, and eleven mutations of `crates/pam/src/lib.rs` in a private copy (all detected), and the old code against the new tests.

What was not run: the Docker harness (its log of CI run 52404554195 was read instead; that run is for the earlier head
`2022aad8`), a mutation of the daemon, `shellcheck` on the new script (not installed here), and anything on real hardware.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `face_service_scope_tests.rs`, `crates/pam/tests/common/mod.rs`, `pending_report_libpam_tests.rs` (new),
`setcred_password_succeeded_tests.rs`, `Dockerfile.systemd`, `password_report_case.sh` (new),
`systemd_unit_acceptance_test.sh`, `face_service_scope_contract.rs`. No `#[ignore]`, `should_panic`, tolerance or disabled
module was added.

| Test | Change | Justification |
|---|---|---|
| `test_password_success_sends_one_password_succeeded_event_for_the_pam_user` | needs a refused authenticate first; the UID is that of the asked user, not an injected number | Owner's agreement of 2026-12-28, spec section 6; criterion 2 of #925 |
| `test_only_establish_cred_reports`, now `test_only_establish_or_reinitialize_cred_reports` | `REINITIALIZE` reports; `DELETE`, `REFRESH` and none stay silent | Owner's agreement; criteria 1 and 4 of #926 |
| `test_a_face_grant_is_consumed_by_one_setcred` | a second `setcred` alone sends nothing | Owner's agreement; criterion 1 of #925 |
| `test_dmr15_only_a_root_password_success_restarts_the_countdown` | the event names the enrolled UID instead of 1000; both assertions kept | Owner's agreement; criterion 4 of #925 |
| `test_a_transaction_soos_granted_by_face_is_not_a_password_success` | same expected result, now for both flags and after an earlier refusal | Stronger |
| `test_an_event_line_never_reports`, `test_unresolvable_user_never_reports`, `test_disabled_module_never_reports`, `test_absent_daemon_is_ignored_quietly` | same expected result; an authenticate runs first | Without it they would pass without testing anything |

Every removed assertion in the patch belongs to one of these tests and has a counterpart. No undeclared weakening was found.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **`setcred` alone** (key-based SSH, cron, `systemd-user`, autologin): no handle data, no event. PASS.
- **`sudo`**: `PAM_USER` changed to root, then `REINITIALIZE_CRED`: one event for the invoking user, through the real libpam. PASS.
- **Face or key `Allow` after a refusal on the same handle**: the start of the authenticate takes the old value. Replacing an
  existing entry allocates nothing in libpam, so this step cannot fail halfway for lack of memory. PASS.
- **Two transactions in one process**: independent. The process-global list is gone. PASS.
- **Shipped stacks**: on Arch, Debian and Fedora the face line comes before every password module, and `pam_setcred` runs it
  whatever jump follows. Its own `Allow` ends or jumps over the password modules. On Fedora a `sufficient` fingerprint or U2F
  line before soos ends the stack before soos is asked, so nothing is stored. PASS.
- **NixOS**: soos at `unix.order - 10`, the event line at `unix.order + 10`. The event line keeps the value, so a module after
  it still leads to a report. The order of the nixpkgs modules themselves was not checked here. PASS.
- **Dead-man rule**: `Ok(true)` only; a symbolic link, an I/O error or no pipeline restarts nothing. The back-off reset stays
  independent of the enrolment. PASS.
- **Refused password, then a key, on one loopback `sshd` handle**: FINDING 1. The documents about it: FINDING 2.

### PAM Concurrency & Deadlines

- No thread, async code or new socket exchange. The report keeps the 20 ms budget of `notify_event`; the handle data is memory
  only. The pending value is taken after the deadline starts, so it is charged to the budget. PASS.
- A lookup that spends the whole budget returns at once and still remembers the UID. PASS.

### Panic Safety & Fail-Closed

- The new code has no `unwrap`, `expect` or indexing, and stays inside the existing `catch_unwind` layers. The fault-injection
  hook still runs before the first libpam access. PASS.
- `setcred` returns `PAM_IGNORE` on every path. `PAM_SUCCESS` still needs a daemon `Allow`. PASS.
- `pam_set_data` refused: no report, face stays refused. PASS.

### Test Integrity & Anti-Weakening

- Mutations, each detected by at least one test: event line clears the value; no clearing at the start; no `PAM_RHOST` check in
  `setcred`; value not consumed; no `REINITIALIZE_CRED`; any flag accepted; value stored on `Allow`; `PAM_USER` read at
  `setcred` time; spent budget not remembered; disabled module ignored; event line reports.
- The old `lib.rs` fails exactly four of the libpam tests in serial order (setcred alone, `sudo`, remote client, another
  transaction), as the walkthrough says. PASS.
- DMR18 puts its symbolic link in the directory that the fixture's store uses, so the failed lookup is real (read, not mutated).
- Part 8 is not vacuous: the last step proves that a report reaches the daemon, `ssh` uses 127.0.0.1 so the remote check does
  not hide the result, and the packaged `sshd`, `cron` and `sudo` files are checked for `common-auth`. PASS.
- SUA1 and the new sourced file: FINDING 3.

### Memory, Bounds & Secrets

- `get_data::<Option<u32>>` is sound: the key is private, both writers box an `Option<u32>`, the value is copied before
  `set_data` frees the box, and the handle is neither `Send` nor `Sync`. pam-bindings 0.3.0 frees the box with the matching type,
  and `pam_end` frees module data before it unloads modules. The `SAFETY` comment is accurate. PASS.
- One `u32` is stored. No name, credential or frame is stored or logged. PASS.
- Public repository: no personal data was found in the added lines or the commit messages; the password in part 8 is a
  container-only test value. PASS.

### Supply Chain & Automation

- No change to `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/`. Three Ubuntu packages join the test image; their
  units are masked. `bash -n` passes on the new script. PASS.
- The script is sourced after the host mode has exited, and its first statement refuses to run without `/.dockerenv`. PASS.

### English-Only Policy

- Code, documents and commit messages are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dispatcher.rs:1459` (`apply_password_succeeded`), with `crates/pam/src/lib.rs:363` — **a login
  without an accepted password can still report.** Scenario: `sshd` listens on the loopback with password logins on. A process
  that already runs as the owner connects to 127.0.0.1, sends a wrong password (the face line is asked, does not grant and
  stores the UID), then logs in with a key on the same connection. `pam_setcred` reports, and "password required" ends without
  the password. Reproduced through libpam up to the event, with and without the event line (authenticate refused,
  `PAM_RHOST=127.0.0.1`, then `ESTABLISH_CRED`: one event); not run with a real `sshd`. It is not a regression, because before
  this change the key alone was enough. It grants no access, and the ADR lists it as a residual risk. It is the attacker that
  caveat `G202-01` names, however. Suggested correction: ignore the event when `is_remote_login_service(&event.service)`
  (`crates/admission/src/event_gate.rs:84`, already used for `PasswordFailed`), or record that this option was rejected.
- **[MINOR]** `Docs/DAEMON.md:190` — "A login without a password resets nothing: a key-based SSH login, ..." is absolute and
  contradicts `Docs/PAM_MODULE.md` section 6 and the ADR, which name the exception above. Add the exception, or remove it by
  correcting finding 1.
- **[MINOR]** `tests/docker/systemd_unit_acceptance_test.sh:840` — SUA1 asserts that the harness "must never use sudo: the host is
  never modified". The harness now uses `sudo` through a sourced file, so the text check no longer sees it. The purpose is kept
  (host mode exits at line 303, and FBO19 pins the container check), and the walkthrough says so openly. The owner's agreement
  covers four tests, not this one. Tell the owner, and pin in FBO19 that the `source` line comes after the host-mode exit.
- **[SUGGESTION]** `Docs/DAEMON.md:182` — "names the user who typed it, not the target user" is not true with `Defaults targetpw`
  or `rootpw`, where the account asked is the target. The plain "yes" was proved with the original `sudo` 1.9 only; `sudo-rs`,
  which `setup.sh` supports, was not checked. One sentence is enough.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md:3713` — FBO19 cites a CI run of the head before the last change of the module.
  Name the run of the final head once it is green.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `ce55d040e6e81d7ad017c83ce7649a72a64e459a884053e7a3d0a01cfcad6605`

### Scenarios attempted

**Logic & architecture**
- `pam_setcred` alone (`sshd` after a public key, `cron`, `login -f`, a systemd unit with `PAMName=`): the handle holds no pending report, nothing is sent. PASS.
- `sudo`: `PAM_USER` changed to the target, then `PAM_REINITIALIZE_CRED`: one event for the invoking user. PASS (test through libpam, and the real `sudo` in CI on the earlier head).
- Wrong password, then the right one on the same handle: the next face line replaces the report. PASS.
- Two face lines in one stack (own probe through the real libpam): one event, not two. PASS.
- User switched between two attempts on one handle, both reaching the face line: the report names the second user. PASS.
- NixOS order (`pam_unix`, event line, `pam_sss`): the report is kept. PASS.
- Every credential refused and the host calls `pam_setcred` anyway (own probe): an event is sent. Documented residual in the ADR, the spec and `Docs/PAM_MODULE.md`.
- First user refused by the face line and the password, second user accepted by a `sufficient` module placed before the face line (own probe): an event names the FIRST user. FINDING 1.
- Daemon: event without a template, with a failed lookup, from an unprivileged peer: no countdown restart. The production dispatcher is always built with a pipeline, so the new condition does not disable the rule. PASS.

**PAM concurrency & deadlines**: the clearing step and the storing step are memory only; the budget starts before them; the event keeps its 20 ms ceiling; `FACE_GRANTS` and its mutex are gone. PASS.

**Panic safety & fail-closed**: `setcred` returns `PAM_IGNORE` on every path; no path reaches `PAM_SUCCESS` other than a daemon `Allow`; a failed `pam_set_data` means no report. PASS.

**Test integrity**: the mechanical listing shows removed assertions in `setcred_password_succeeded_tests.rs` only, plus the UID of DMR15. Three tests of that file and DMR15 change their contract: they are the four of section 6 of the spec (the owner's agreement was given to me as a fact). The other tests keep their expected result with an authenticate added. No `#[ignore]`, no new tolerance. Nine mutants of `crates/pam/src/lib.rs` in a private copy (no clearing, event line clears, no `PAM_RHOST` check, handle not emptied, `ESTABLISH` only, every flag, UID read from `PAM_USER`, report kept on `Allow`, no report on a spent budget) were each killed by at least one test. PASS.

**Memory, bounds & secrets**: read `pam-bindings` 0.3.0: `set_data` frees the box on failure, the cleanup catches panics, `get_data` rejects null. The only writer of the key stores `Option<u32>` and the value is copied before the next libpam call. Only a UID is stored. PASS.

**Supply chain & automation**: no Cargo or workflow change; three Ubuntu packages in a test image; part 8 refuses to run outside a container. PASS.

**English only**: PASS.

### Findings

- **[MINOR]** `Docs/PAM_MODULE.md:165` (also spec section 7 and item (7) of the ADR; code `crates/pam/src/lib.rs:434`) — the documents name one known case of a report without an accepted credential for that user. There is a second one. libpam does not end the `setcred` chain at a `sufficient` module whose `pam_sm_setcred` returns `PAM_IGNORE`, and `pam_succeed_if` is such a module. Stack: `auth sufficient pam_succeed_if.so user ...`, face line, password. On one handle the owner is refused (face and password), then `PAM_USER` becomes another account that the first line accepts: the face line does not run again, so nothing clears the report, but its `setcred` hook runs and reports the owner. Reproduced through libpam 1.5.3 with `pam_succeed_if.so quiet user = root`: the event named `nobody`, the refused user. It needs a host that reuses the handle for a second user and such a line before the face line, so the exposure is small, and it never grants access. Correction: add this case to the residual risks; no code change is required for this pull request.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md` FBO19 — the cited CI run 52404554195 tested head 2022aad8; `crates/pam/src/lib.rs` changed afterwards. Cite the run of the final head once it is green.

### Not checked

- Part 8 on the final head (no Docker run here), the GNOME unlock (FBO21), other display managers, `doas`, `su`, `at`, a real NixOS.
- The daemon condition was checked by reading and by running DMR15 and DMR18, not by mutation.
- The full workspace gate.

**SECOND_VERDICT: APPROVED**
