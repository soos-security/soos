# Walkthrough 517 — The PAM stack check explores every credential module

- **Date**: 2026-12-29
- **Issue**: GitHub #948 (audit finding F-007) — **Branch**: `fix/pam-stack-enforcing-rules`
- **ADR**: 2026-12-29 "Credential Modules Are Branch Points of the PAM Stack Check"
- **Matrix criteria**: PSK18 to PSK25 (new)

## 1. Problem

`soos-admin gdm enable` and `soos-admin pam check` compare the rules a face match runs with those a
correct password runs. The simulated password was always accepted by the first credential module. With
`sufficient pam_unix.so`, `required pam_u2f.so`, `sufficient pam_sss.so`, `required pam_deny.so`, the
factor of the directory accounts was never visited: `gdm enable` wrote its rule in front of it and
`pam check` reported the stack as clean.

## 2. Design (`crates/admin-cli/src/pam_check.rs`)

- `Rule::outcomes` forks a credential rule on `PAM_SUCCESS` and on every distinct effect its control
  gives to another code (`refusal_effects`): `user_unknown`, `authinfo_unavail`, `ignore`, any other
  key, and `default` (`bad` when absent). Modules in front of the soos rule are explored as well.
- `Run` follows the verdict of libpam, not only the path: `bad` and `die` fail the login, `ok` and `done`
  grant it, a jump grants nothing, `done` does not end a stack that already failed.
- `password_runs` applies one principle. The answers of the rules that authenticate are the account. A
  failed login is dropped when the same account is let in under no outcome of the conditions, after a
  credential module refused and nothing accepted or `pam_deny.so` came first. The final `pam_deny.so` is
  reached in such runs only.
- When another outcome lets the account in, the rule that refuses it (`Run::gate`) is reported.
- A run that consults no credential module is kept. The issue proposed to keep only the runs with an
  accepted credential, which would have hidden a factor that a condition puts in place of the password.
- Limits: 8 conditional rules, credential modules included, and 6561 combinations. A stack past them,
  one that cannot be followed, or one with a `reset` and nothing to report is not analysable, and
  `gdm enable` refuses it.
- Identical gates are matched once per stack instead of once per combination.

## 3. First review

An independent review of the first version found two stacks reported as clean, confirmed on the real
libpam: a conditional `pam_deny.so` between two credential modules, taken for the final fallback, and a
credential module accepted in front of the soos rule, ignored. It also found a crafted file that took
198 s in a debug build. The principle above replaces the two rules that were wrong. The crafted file of
the same shape now takes 0.7 s in a debug build.

## 4. Search for other stacks

`pam_check_reference_tests.rs` holds a small evaluator of the libpam dispatch loop that shares no code with
the model. Its verdicts were compared once, outside the repository, with the libpam of the development
machine (`pam_start_confdir`, `pam_debug.so`) on 6000 stacks, without a difference. The test generates
stacks from a fixed seed and looks for one in which the face passes, the password of the same account goes
through a rule the face skipped or is refused although other conditions let it in, and the report is clean
or `gdm enable` accepts. While the model was written it found five more kinds of cases:

- a stack in which nothing grants access refuses at its end, without any `pam_deny.so`;
- the refusing rule may be a condition, or the first credential module itself;
- a second identical credential rule was taken for the copy of a gate;
- `gdm enable` accepted a stack it could not follow when it held no enforcing rule;
- a `reset` may forget a gate that ran before the soos rule.

150,000 stacks were run once without a miss; the test runs 3000.

## 5. Tests

Sixteen tests `test_f007_*` in `crates/admin-cli/tests/it/pam_success_done_tests.rs` and the generated one.
The tests of the two reviewed stacks failed before the change. No test committed before was edited.

## 6. Limits

- Not tested at a real GDM greeter with a directory account.
- The generated stacks are short (3 to 8 rules) and use twenty kinds of rules.
- Over-reporting is accepted. The authselect `sssd` profile was already reported for its
  `pam_faillock.so authfail` and `pam_deny.so`, because the conditions in front of both credential modules
  are explored independently. soos supports the local profile only.
- An unlisted module that jumps on success (`[success=1 default=ignore] pam_radius_auth.so`) is taken for a
  condition, not for an authenticator.
- A credential module after a `substack` that holds the soos rule is assumed to answer the same on both
  paths.
