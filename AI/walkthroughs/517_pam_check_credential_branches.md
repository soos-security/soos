# Walkthrough 517 — The PAM stack check explores every credential module

- **Date**: 2026-12-29
- **Issue**: GitHub #948 (audit finding F-007) — **Branch**: `fix/pam-stack-enforcing-rules`
- **ADR**: 2026-12-29 "Credential Modules Are Branch Points of the PAM Stack Check"
- **Matrix criteria**: PSK18 to PSK22 (new)

## 1. Problem

`soos-admin gdm enable` and `soos-admin pam check` compare the rules a face match runs with those a
correct password runs. The simulated password was always accepted by the first credential module. With
`sufficient pam_unix.so`, `required pam_u2f.so`, `sufficient pam_sss.so`, `required pam_deny.so`, the
factor of the directory accounts was never visited: `gdm enable` wrote its rule in front of it and
`pam check` reported the stack as clean.

## 2. Design (`crates/admin-cli/src/pam_check.rs`)

- `Rule::outcomes` forks a credential rule on `PAM_SUCCESS` and on every distinct action its control
  gives to another code (`refusal_actions`): `user_unknown`, `authinfo_unavail`, `ignore`, any other
  key, and `default` (`bad` when absent).
- `Run::is_failed_login` drops a run in which credential modules were consulted after the soos rule and
  none accepted. The fallback `pam_deny.so` is reached only in such runs, so it stays exempt.
- A run that meets `required` or `requisite` `pam_deny.so` before any acceptance is dropped too, even if
  a later credential module (a `pam_systemd_home.so` in the tail of `gdm-password`) accepts: PAM keeps
  the failure. A later `reset` action cancels this.
- A run that consults no credential module is kept. The issue proposed to keep only the runs with an
  accepted credential, which would have hidden a factor that a condition puts in place of the password.
- Credential modules in front of the soos rule are explored as well: the soos rule may be reached only
  by the accounts the first module does not know.
- Credential modules count towards the 8 conditional rules. One control can name many actions, so the
  combinations are also capped at 6561, the former maximum.

## 3. Tests

Ten new tests `test_f007_*` in `crates/admin-cli/tests/it/pam_success_done_tests.rs`. Seven failed before
the change; two pin behaviour that had to stay; the last one, on the fallback met before a later credential
module, was added after an existing test showed the need. No existing test was edited.

## 4. Limits

- Not tested on real hardware or with a real PAM stack: the check only reads files, and no directory
  account was used at a GDM greeter.
- A module outside `CREDENTIAL_MODULES`, such as `pam_radius_auth.so`, is not taken for a credential: a
  factor that only its accounts run is still not seen.
- The authselect `sssd` profile was already reported for its `pam_faillock.so authfail` and `pam_deny.so`
  (the conditions in front of both credential modules are explored independently). This does not change;
  soos supports the local profile only.
- When a soos rule ends a `substack` only, a credential module after that substack is assumed to answer
  the same on the face path and on the password path.
