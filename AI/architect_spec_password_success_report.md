# Architect Spec: Report a Password Success Only for the Transaction That Had One

- **Issues**: GitHub #925 (audit 2026-12-24, finding F-002) and GitHub #926 (finding F-005)
- **Branch**: `fix/password-success-report`
- **Amends**: ADR 2026-12-03 "Face Back-off Enabled by Default, Ending in Password Required" and
  ADR 2026-12-11 "Opt-In Dead-Man Rule Arms Lost Mode"

## 1. Problem

`pam_sm_setcred` reported `PasswordSucceeded` for whoever `PAM_USER` named at that moment, when the flags
held `PAM_ESTABLISH_CRED` and the process held no face grant for that UID.

- **Too often (#925)**: libpam runs the hook of every auth module even when `pam_authenticate` never ran on
  the handle. A key-based SSH login and a cron job do that, so both lifted "password required" and
  restarted the dead-man countdown without a password.
- **Too rarely (#926)**: `sudo` 1.9 calls `pam_setcred(PAM_REINITIALIZE_CRED)` after it changed `PAM_USER`
  to the target user, so a real password was never reported. The GDM 46 worker also chooses between
  `PAM_ESTABLISH_CRED` and `PAM_REINITIALIZE_CRED` (read in its machine code), most likely the second for
  an unlock.

Accepting `PAM_REINITIALIZE_CRED` alone would make #925 worse: `cron` passes both flags in turn, and a
`sudo` with a valid timestamp or `NOPASSWD` passes it without a password.

## 2. Owner decisions (2026-12-28)

1. The four contract tests that pin the old behaviour may change (section 6).
2. **polkit, and `su` on Arch Linux**: the documentation is corrected; no PAM stack line is added.
3. **Dead-man rule**: only a UID with an enrolled face template restarts the countdown on a password. An
   account with only a security key does not count; a key unlock still restarts it.

## 3. The pending report (`crates/pam/src/lib.rs`)

The PAM handle carries one value under the name `pam_soos_pending_report`: the UID that the face line was
asked for and did not grant. libpam frees it with the handle, so it never outlives the transaction.

```rust
pub trait PamFeedback {
    /// Remembers in the handle that soos was asked for `uid` and did not grant.
    fn set_pending_report(&mut self, _uid: u32) {}
    /// Takes the pending report: a second call returns `None`.
    fn take_pending_report(&mut self) -> Option<u32> { None }
}

impl SoosPam {
    /// Replaces `setcred_with_uid_resolver`.
    pub fn setcred_with_feedback(&mut dyn PamFeedback, &PamConfig, PamFlag) -> PamResultCode;
}
```

The default methods store nothing, so a caller without a handle never reports (fail closed).

| Step | Rule |
|---|---|
| Face line, start of every `pam_sm_authenticate` | Forgets a pending report first |
| `event=` line | Keeps it: on NixOS it runs between `pam_unix` and the `ldap`, `kanidm`, `sss` and `krb5` modules, which may still accept |
| Face line, target UID resolved, no `Allow` | Remembers the UID, also when the daemon is absent or the lookup spent the budget |
| Face line, `Allow` (face or key) | Remembers nothing |
| Disabled, remote client, unresolved user, `uid=` mismatch, panic | Remembers nothing |
| `pam_sm_setcred` with `PAM_ESTABLISH_CRED` or `PAM_REINITIALIZE_CRED` | Takes the pending report and sends one event for that UID; never reads `PAM_USER` |
| `pam_sm_setcred` with other flags only, on the `event=` line, disabled, or for a remote client | Sends nothing |

`FACE_GRANTS`, `note_face_grant` and `take_face_grant` are removed: no process-global state is left.

## 4. The daemon (`crates/daemon/src/dispatcher.rs`)

`apply_password_succeeded` keeps the root-peer rule and the back-off reset. It restarts the dead-man
countdown only when `BiometricStore::exists(uid)` answers `Ok(true)`. An error or a daemon without a
pipeline does not restart it (fail closed: lost mode may arm earlier, never later).

The root peer is deliberately not required to be in a local session of the user: at `setcred` time of a
console or display-manager login that session does not exist yet.

## 5. Invariants

- Every entry point still returns `PAM_IGNORE` from `setcred`; no error becomes `PAM_SUCCESS`.
- No new blocking step: the report keeps the 20 ms event budget; the handle data is memory only.
- No credential, name or secret is stored: one `u32`.
- The wire format is unchanged.
- One new `unsafe` call (`PamHandle::get_data`): the key is private to the module and always holds the same
  type; the value is copied before any other libpam call.

## 6. Contract tests changed with the owner's agreement

| Test | Before | After |
|---|---|---|
| `test_password_success_sends_one_password_succeeded_event_for_the_pam_user` | `setcred` alone reports | reports after an authenticate that soos did not grant |
| `test_only_establish_cred_reports`, renamed `test_only_establish_or_reinitialize_cred_reports` | only `ESTABLISH` reports | `ESTABLISH` and `REINITIALIZE` report; `DELETE`, `REFRESH` and none do not |
| `test_a_face_grant_is_consumed_by_one_setcred` | a second `setcred` alone reports | a second `setcred` needs a new authenticate |
| `test_dmr15_only_a_root_password_success_restarts_the_countdown` | event for UID 1000, enrolled or not | event for the enrolled UID |

The other tests of `setcred_password_succeeded_tests.rs` keep their expected result; their setup now runs
an authenticate first, otherwise they would pass without testing anything.

## 7. Which hosts report

Every "yes" needs the soos face line in the PAM stack of that program, and no disable file.

| Host | Reports |
|---|---|
| `sudo` that asks for the password and runs a command, console `login`, `su` where its PAM file includes the shared stack, GDM login | yes |
| GNOME unlock through GDM | expected yes, to confirm on a real PC |
| Other display managers, `doas` | yes when they pass one of the two flags; not checked one by one |
| `sudo -v` and `sudo -l` (no `pam_setcred`), so the password asked by `soos-cli` too | no |
| `sudo` without a password prompt, `cron`, key-based SSH, remote clients | no |
| polkit (its helper never calls `pam_setcred`), `su` on Arch Linux (own PAM lines) | no |
| Lock screens that run as the user (`hyprlock`, `swaylock`) | no (not a root peer) |

Residual, unchanged: any credential accepted after soos counts, a fingerprint included. A host that calls
`pam_setcred` after every credential of the stack failed would report; two cases are known: a refused password
followed by a key on the same loopback `sshd` handle, and a host that, after a refusal, changes `PAM_USER` on the same handle
to an account that a line before the face line accepts, for example `pam_succeed_if` (the report then names the first user).
