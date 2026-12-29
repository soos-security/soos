# Walkthrough 514 — A Password Success Is Reported Only by the Transaction That Had One

- **Date**: 2026-12-28
- **Issues**: GitHub #925 (finding F-002 of the audit of 2026-12-24) and #926 (F-005) — **Branch**: `fix/password-success-report`
- **Matrix criteria**: FBO15, FBO18 to FBO21, DMR15, DMR18

## 1. Context & Objectives

After ten presentation-attack vetoes the face stays refused until a password is typed. `pam_soos.so` reported that password
from `pam_sm_setcred`, with two mistakes: a key-based SSH login and a cron job counted as a password, and the password typed
for `sudo` did not.

## 2. Architect Design

Spec: `AI/architect_spec_password_success_report.md`. When the face line does not grant, it leaves the UID it was asked for in
the PAM handle. `pam_sm_setcred` reports only that UID, once. The daemon restarts the dead-man countdown only for an enrolled
face. The owner chose, on 2026-12-28, to correct the documentation for polkit and for `su` on Arch Linux, and not to count an
account that has only a security key.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`, written by the same session: approved after one finding. The mock daemon of the PAM matrix keeps
no back-off, so the real programs run in the systemd harness.

## 4. Tester Contract

libpam refuses `pam_set_data` outside a module call, so `pending_report_libpam_tests.rs` lets the real libpam load the
`pam_soos.so` of the build from a private service directory. On the old code four of its first eight tests fail when they run one
at a time, and more when they run together. That difference showed a defect that the issues do not name: the list of face
grants was global to the process, so two transactions of one user at the same time could report a face grant as a password.

Four contract tests changed with the owner's explicit agreement; section 6 of the spec shows old and new. The other tests of
`setcred_password_succeeded_tests.rs` keep their expected result and now run an authenticate first. DMR18 failed on the old
daemon.

## 5. Auditor Constraints

| # | Constraint | Met by |
|---|---|---|
| 1 | `setcred` always returns `PAM_IGNORE`; no error becomes `PAM_SUCCESS` | `pam_sm_setcred`; FBO15 |
| 2 | No report without an authenticate of the same handle | FBO15, FBO18 |
| 3 | A face or key `Allow` forgets an earlier refusal of the same handle | FBO15, FBO18 |
| 4 | `PAM_USER` is never read at `setcred` time | `setcred_with_feedback`; FBO18 |
| 5 | The one new `unsafe` call reads a type that only the module stores, and copies it at once | `take_pending_report` |
| 6 | No blocking step, no secret, no process-global state | handle data only; `FACE_GRANTS` removed |
| 7 | An unknown enrolment never restarts the countdown | DMR18; `Ok(true)` only |

Clearance: CLEARED.

## 6. Implementation

- `soos-pam`: `PamFeedback::set_pending_report` and `take_pending_report`; `SoosPam::setcred_with_feedback` replaces
  `setcred_with_uid_resolver`.
- `soos-daemon`: one condition in `apply_password_succeeded`.
- `tests/docker/password_report_case.sh`, part 8 of the systemd harness: the real `ssh`, `cron` and `sudo`, the real module,
  the real daemon. It is a file of its own because the contract SUA1 keeps `sudo` out of the harness file, which also runs on
  the host; the case refuses to run outside the container.

## 7. Candid Review

Done by a separate agent without the context of this change. The first review found no defect in the code and asked for one
correction: the documents promised a report from every `sudo` that asks for the password, but `sudo -v`, which `soos-cli` uses,
never calls `pam_setcred`. It also led to a test of the spent lookup budget and to retries of the first `ssh` connection in
part 8.

The final diff has two readers who do not know what the other found (walkthrough 513). In their first round one approved and the
other found a defect in the code: the `event=password-failed` line dropped the pending report, but on NixOS that line runs
before the `ldap`, `kanidm`, `sss` and `krb5` modules, so the password of a network account was never reported. The line now
keeps the report, with a test through the real libpam that failed before. They also led to the case of a failed enrolment
lookup in DMR18 and to a more exact host table. See `AI/candid_review_report.md`.

Two sentences of the settings page are left as they are, because DUI50 pins them with words that the owner approved: the
dead-man row does not say that an account without a face does not count, and the back-off row says "a login or sudo prompt"
without the exception of `sudo -v`.

## 8. Verification Results

The results of the full gate are in the pull request.

## 9. Known Limitations / Follow-ups

- Part 8 runs in CI only: the development PC has no Docker. It passed in CI run 52412429427, 2026-12-29 (FBO19).
- The GNOME unlock was read in the machine code of GDM 46.2. On real hardware, before the fix, a login reset the state and an
  unlock with the password did not. The check with the fix is pending (FBO21).
- On NixOS the event line itself reports a failed password each time a network account types the right one, because it runs
  before the module that accepts. This is older than this change and is not corrected here.
- `at` jobs and `login -f` were not tried. Neither can report without an authenticate on the handle.
