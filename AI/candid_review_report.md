# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/pam-stack-enforcing-rules`
- **Base (merge-base)**: `cad282a3`
- **Reviewed-Diff-Fingerprint**: `b0dee7507b55bcbf0d75083f36850afb69d2f9b27d49e0ed3cdb21049441ddfa`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/517_pam_check_credential_branches.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `crates/admin-cli/src/pam_check.rs`, `crates/admin-cli/src/pam_check_reference_tests.rs`, `crates/admin-cli/tests/it/pam_success_done_tests.rs`

## 1. Executive Summary

The findings of both earlier reviews are gone, checked with the reviewer's own stacks. Within the written
assumptions, no plausible stack was found in which a face match skips an enforcing rule and the result is
clean or accepted. The `PAM_IGNORE` assumption is broken by common modules and does hide a gate, but `main`
is no better there, so it is not a regression.

Last pass (commit `5c64853a`, documents only, nothing built or run again): it is the only change since the full review of fingerprint `211c835e0521…`, its new sentences were compared with the code and with the libpam results below, and the first, second and fourth findings remain in the reduced form given in section 4.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- `crates/admin-cli/tests/it/pam_success_done_tests.rs`: 447 lines added, none removed or changed against `main`.
- `crates/admin-cli/src/pam_check_reference_tests.rs`: new file, one generated test.
- No removed assertion, no `#[ignore]`, no `should_panic`.
- One assertion of an earlier commit of this branch (never on `main`) was replaced. The old one expected a report for a login whose `pam_unix.so` refusal is `bad`, which libpam refuses under every condition. The replacement is correct.

## 3. Deep Reasoning Audit

### Logic & Architecture
PASS with MINOR findings.

Method: the reviewer's evaluator and generator (nothing shared with the branch), with arbitrary keys and
actions over 14 return codes. The evaluator gave the verdict of the real libpam on 6000 random stacks
(`pam_start_confdir`, `pam_debug.so`, private directory). A stack is weak when the face passes and either the
password passes through an enforcing rule that the face did not run, or the same credential answers are
accepted under other answers of the remaining rules and refused here.

| Run | Stacks | Weak and called clean or accepted | Reported by `main`, clean now, face passes and skips the rule |
|---|---|---|---|
| Written assumptions, `pam_env.so` succeeds | 480,000 | 3, all with `success=bad` on `pam_env.so` | 0 |
| Same, `pam_env.so` may fail | 320,000 | only gates made of `pam_env.so`, exempt by design | 1 |
| Same, `pam_env.so` answers `PAM_IGNORE` | 160,000 | 17, finding 1 | 0 |
| Every code for every module | 120,000 | findings 1 and 2 | 1 |

`gdm enable` accepted no stack that `main` refused. The stacks that `main` reports and the branch calls
clean are, except the two of the last column (finding 3), stacks in which no combination of answers lets the
face pass.

Layouts written from memory, `gdm enable` as `substack` and `@include`: Ubuntu, Ubuntu with five credential
modules, Arch, Gentoo, NixOS, openSUSE and Fedora local are accepted, and `pam check` is then clean.

### PAM Concurrency & Deadlines
PASS: no change in `crates/pam`.

### Panic Safety & Fail-Closed
PASS: no panic path; limits, unknown actions, `reset` and jumps that cannot be followed fail closed.

### Test Integrity & Anti-Weakening
PASS: 19 `f007` tests, 30 `pstk01` tests and the generated test pass; clippy is clean on the crate. The new
PSK26 tests encode the two stacks that the previous version called clean.

### Memory, Bounds & Secrets
PASS: a file with 1000 gates and eight credential modules of three outcomes is analysed in under a second (debug build, `main` and branch together).

### Supply Chain & Automation
PASS: no dependency, script or workflow change.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/admin-cli/src/pam_check.rs:447` (`plan`) and `Docs/DISTRIBUTION_DEPLOYMENT.md:107` — a plain gate is assumed never to answer `PAM_IGNORE`. The guide now says so, names four such modules and states that a gate can be missed; this is correct. The behaviour stays. On this machine's libpam, `pam_env.so`, `pam_nologin.so` (no nologin file), `pam_faildelay.so`, `pam_group.so`, `pam_keyinit.so`, `pam_warn.so`, `pam_sepermit.so` and `pam_wheel.so deny` answered `PAM_IGNORE`. Stack:

  ```
  auth [success=1 default=ignore] pam_unix.so nullok
  auth requisite pam_deny.so
  auth required pam_env.so
  auth [success=1 default=ignore] pam_succeed_if.so user ingroup guests
  auth required pam_permit.so
  ```

  The real libpam, with the real `pam_env.so`, refuses a guest with a correct password and lets a face match in. `pam check` exits 0 and `gdm enable` accepts; without the `pam_env.so` line both report it. Not a regression: `main` exits 0 with and without that line, and no stack that `main` reports was lost this way in 160,000. It is MINOR because refusing by skipping `pam_permit.so` is unusual (stock layouts use `pam_deny.so`) and the assumption is written. Suggested correction: treat the modules that always answer `PAM_IGNORE` in `auth` (`pam_env.so`, `pam_faildelay.so`, `pam_group.so`, `pam_nologin.so`) as constants, like `pam_permit.so`.

- **[MINOR]** `AI/DECISIONS.md` (new ADR, Assumptions) — the assumption that an unlisted `optional` or `sufficient` module never answers `new_authtok_reqd` is now in the guide and in `pam_check_reference_tests.rs:117`, but not in the ADR list.

- **Resolved** `AI/DECISIONS.md` (new ADR, Consequences) — the "in one case only" sentence now also names the stacks in which every password is refused, which covers the counterexample (service: `substack shared` / `[user_unknown=ignore acct_expired=done] pam_unix.so` / `[success=done default=bad] pam_sss.so` / `required pam_deny.so`; `shared`: `[success=done default=ignore] pam_soos.so` / `required pam_deny.so`).

- **[MINOR]** `crates/admin-cli/src/pam_check.rs:439` (`plan`) — an unlisted module whose control turns success into a failure (`[service_err=ignore abort=bad success=ignore] pam_env.so`, or `success=bad`) at the end of a stack is still given the most favourable reading, so a gate made of an exempt module can be missed. Contrived; no action needed beyond the first finding.

- **[SUGGESTION]** `crates/admin-cli/src/pam_check.rs` — two comment lines are much longer than the rest of the file ("anchor's own stack that every login fails at", "Only the rules after it can be skipped").

## 5. Final Verdict

**VERDICT: APPROVED**
