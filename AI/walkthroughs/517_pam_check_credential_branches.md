# Walkthrough 517 — The PAM stack check explores every credential module

- **Date**: 2026-12-29
- **Issue**: GitHub #948 (audit finding F-007) — **Branch**: `fix/pam-stack-enforcing-rules`
- **ADR**: 2026-12-29 "Credential Modules Are Branch Points of the PAM Stack Check"
- **Matrix criteria**: PSK18 to PSK26 (new)

## 1. Problem

`soos-admin gdm enable` and `soos-admin pam check` compare the rules a face match runs with those a
correct password runs. The simulated password was always accepted by the first credential module. With
`sufficient pam_unix.so`, `required pam_u2f.so`, `sufficient pam_sss.so`, `required pam_deny.so`, the
factor of the directory accounts was never visited: `gdm enable` wrote its rule in front of it and
`pam check` reported the stack as clean.

## 2. Design (`crates/admin-cli/src/pam_check.rs`)

- `effects` lists what a control does with every return value of libpam. `Rule::outcomes` keeps one value
  for each distinct action, for any module. No key is special. A credential module always both accepts and
  refuses, also in front of the soos rule.
- `Run` follows the verdict of libpam, not only the path: `bad` and `die` fail the login, `ok` and `done`
  grant it, a jump grants nothing, `done` does not end a stack that already failed.
- `password_runs` applies one principle. The answers of the credential modules are the account. A run in
  which one of them refused and the login fails is dropped when no outcome of the conditions lets the same
  account in through a rule that accepts it. The final `pam_deny.so` is reached in such runs only.
- When another outcome lets the account in, the rule that refuses it (`Run::gate`) is reported.
- A run that consults no credential module is kept. The issue proposed to keep only the runs with an
  accepted credential, which would have hidden a factor that a condition puts in place of the password.
- Limits: 8 conditional rules, credential modules included, and 6561 combinations. A stack past them,
  one that cannot be followed, or one with a `reset` and nothing to report is not analysable, and
  `gdm enable` refuses it.
- Identical gates are matched once per stack instead of once per combination.

## 3. Reviews

The first independent review found two stacks reported as clean, confirmed on the real libpam: a conditional
`pam_deny.so` between two credential modules, and a credential module accepted in front of the soos rule. It
also found a crafted file that took 198 s in a debug build; a file of that shape now takes about 1 s.

The second one found two more, also confirmed on libpam. A module outside the credential list was explored
on `auth_err` and `ignore` only, so a `perm_denied` jump was never taken; one of the two stacks was reported
by `main`. The generated test had the same blind spot. The same rule now applies to every module, and the
special case that kept some failed runs is gone.

## 4. Search for other stacks

`pam_check_reference_tests.rs` holds a small evaluator of the libpam dispatch loop that shares no code with
the model. Its verdicts were compared once, outside the repository, with the libpam of the development
machine (`pam_start_confdir`, `pam_debug.so`) on 20,000 stacks with arbitrary keys, actions and return
values, without a difference. The test generates stacks from a fixed seed and looks for one in which the
face passes, the password of the same account goes through a rule the face skipped or is refused although
other conditions let it in, and the report is clean or `gdm enable` accepts.

The last large run, outside the repository, took 979,941 stacks (3 to 9 rules, 14 seeds) and compared the
analyser of `main` (`3aa31918`) as well:

| | Stacks |
|---|---|
| with a weakness according to the evaluator | 239,824 |
| of these, reported as clean by `pam check` | 0 |
| of these, reported as clean by `main` | 36,410 |
| layouts given to `gdm enable` | 912,012 |
| accepted with a weakness | 0 |
| refused by `main` and accepted now | 0 |
| reported by `main` and clean now (`pam check`) | 16,866 |

Each of the 16,866 was checked over every combination of return values: no face match both passes and skips
the reported rule. In 4,792 the soos rule is never reached, in 10,170 it is reached only after the login
failed, in 1,904 a later rule always fails. An earlier run of 839,950 stacks held one more shape, once: an
identical gate had already run on every face path that passes.

## 5. Tests

Nineteen tests `test_f007_*` in `crates/admin-cli/tests/it/pam_success_done_tests.rs` and the generated one
(1500 stacks). The tests of the reviewed stacks failed before their change. No test of `main` was edited. One
assertion written earlier on this branch was replaced: it expected a report for a login that libpam refuses
under every condition.

## 6. Limits

- Not tested at a real GDM greeter with a directory account.
- The generated stacks are short (3 to 9 rules).
- Over-reporting is accepted. The authselect `sssd` profile was already reported for its
  `pam_faillock.so authfail` and `pam_deny.so`, because the conditions in front of both credential modules
  are explored independently. soos supports the local profile only.
- An unlisted module that jumps on success (`[success=1 default=ignore] pam_radius_auth.so`) is taken for a
  condition, so a gate that only its accounts meet is missed. The guide says so.
- A plain `required` or `requisite` rule outside the list is assumed to succeed or fail, not to answer
  `PAM_IGNORE`. An existing test of `gdm enable` depends on it.
- A credential module after a `substack` that holds the soos rule is assumed to answer the same on both
  paths.
