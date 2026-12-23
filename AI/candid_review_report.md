# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `bda60f16c1135dcaa55721994e0ded58e1fe0fb1c9d6785f9d8d7653243da0f5`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/setup_logo.awk`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/docker/pam_rollback_test.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Twelfth review. The eleventh review approved the branch at `11f4d482`. That commit was amended to `c9821897` to answer its
findings, and this review covers the difference: 7 files, about 40 lines. The rest was not audited again; what the eleventh
review established and this change does not touch is marked as such below.

Findings 1 to 5 of the eleventh review are answered. The new comparison accepts the hardened stacks that were refused, and no
damaged password rule that was tried passes it. No CRITICAL or MAJOR defect was found, and no new finding is open. Three small
findings of earlier reviews still hold.

## 2. Test Changes (mechanical listing)

- Test files touched by the branch: `pam_rollback_test.sh` (D8 added), `lib.rs` (one required text added), `setup_contract.rs`
  (stub modes and cases of SPA10, one module line) and `setup_screen_contract.rs` (new against `origin/main`).
- Removed or changed assertions against `origin/main`: none. New `#[ignore]`, `should_panic` or tolerances: none.
- SPA10: the single case with the real form of the rule became a table of six, three accepted and three refused. The first row
  is the earlier case, with the same assertions. Stronger, not weaker.
- SSC34: a terminal without slanted characters must show the block character `▄` again. This is the part of the earlier
  assertion that the eleventh review missed.

## 3. Deep Reasoning Audit

Experiments on the login files ran in a copy, as a normal user, with the real `pam-auth-update` of Ubuntu 24.04 called with
`--root`, inside a sandbox where the rest of the disk is read-only. The shared copy already held the soos rules when this
review started, so every first answer was `active` and proved nothing. The results below come from a new copy, checked to be
identical to the login files of a PC without soos.

### Logic & Architecture

- Now accepted, with the real tool: a rule without `nullok`, set in the profile or in `common-auth`; with `debug`; with
  `audit nodelay`; without `nullok` but with `debug`. FINDING 1 of the eleventh review is fixed.
- Still accepted: stock Ubuntu, with `sss`, with `fprintd`, with the optional smart card, with the notification already there,
  with `pam_faillock` in front, `nullok_secure`, `try_first_pass` already added by hand, and a second run (`active`). PASS.
- Documentation: `Docs/PACKAGING_AND_PROVISIONING.md` now names the added word. `Docs/DISTRIBUTION_DEPLOYMENT.md:17` was left
  as it is, and that is right: it says which lines are added and that the others keep their controls, both still true, and
  section 3.2 shows the rule with `try_first_pass`. "On every default Debian and Ubuntu PC" is exact. PASS.
- Logo: at 8 rows the star after an eighth of a turn no longer has a tip on one corner only. Exactly one line of the output
  changed, at 8 rows with `slant=1`; nothing changed at 4 and 6 rows, or with `slant=0`. mawk and busybox awk still give the
  same bytes at the 3 sizes with `slant` 0, 1 and empty. The picture is right in the real VTE engine. PASS.
- The page of a failed step, the free rows and the very small window did not change since the eleventh review.

### PAM Concurrency & Deadlines

- No PAM module or daemon code changed. The comparison runs nothing and waits for nothing. PASS.

### Panic Safety & Fail-Closed

- Rules put in the profile for the real tool to write, refused with exit 1 and the files restored:
  - from `nullok`: `use_first_pass`; `nullok use_first_pass`; `nullok try_first_pass use_first_pass`; `use_first_pass
    try_first_pass`; `try_first_pass` alone; no argument; `try_first_pass` twice; an unknown argument added;
  - words that only contain it: `try_first_passX`, `xtry_first_pass`, `try_first_pass=no`, `try_first_pass_use_first_pass`,
    `not_try_first_pass use_first_pass`, `nulloktry_first_pass`;
  - from no argument: `use_first_pass`, `try_first_pass use_first_pass`, `nullok` (a weaker rule than before);
  - from `nullok debug`: `debug` lost;
  - from `nullok try_first_pass`: `nullok` lost, `try_first_pass` lost, `use_first_pass` added or put in its place. PASS.
- Two unusual rules pass, and neither is a loss. When `try_first_pass` was already there, the word twice means the same as
  once. When the rule already had `use_first_pass`, it did not ask for the password before this step either. PASS.
- The rules without `nullok` and with `debug` were run with the real `pam_unix.so` and a test account: one password question
  at each try, the right password accepted, a wrong one refused. PASS.
- The pattern is a fixed text with no wildcard, and only the first occurrence is removed. Without any password rule after the
  edit the two sides differ. The branch is limited to `--family debian`. PASS.

### Test Integrity & Anti-Weakening

- Run here, in a separate target directory: SPA1 to SPA12, SSC26, SSC33 (2 tests)
  and SSC34: 16 passed, 0 failed. `cargo fmt --check` passes for the crate.
- The rows without `nullok` and with `debug` fail with the comparison of `11f4d482` (seen with the real tool in the eleventh
  review), so SPA10 can detect a return of finding 1. PASS.
- D8 did not change. Its steps were replayed in the eleventh review and should pass in CI. PASS.
- The main `target/` is shared with another worktree, whose test program can replace the one of this branch. A result of the
  suite counts for this branch only when the SSC tests are in its list (1,724 tests in all).

### Memory, Bounds & Secrets

- No secret is handled and nothing is allocated. PASS.

### Supply Chain & Automation

- No dependency, workflow or download added. PASS.

### English-Only Policy

- PASS.

### Not verified

- D8 in a real `ubuntu:24.04` container (no docker here): only CI runs it.
- Debian itself, other releases of Ubuntu and their `libpam-runtime`; only the one of Ubuntu 24.04 was run.
- A real run of `./setup.sh`, the real `sudo`, a login screen and a real `pam_fprintd` or `pam_sss` conversation.
- gawk, bash 5.3, and VTE versions other than 0.76.0.
- The whole `soos-invariants` suite, `clippy`, `cargo deny` and `shellcheck` were not run here.

## 4. Detailed Findings & Action Items

No new finding. Carried over, not changed by this commit:

1. **[MINOR]** `scripts/pam_activate.sh:468` — from the seventh review. After a Ctrl-C during `pam-auth-update` or
   `authselect` and a failed restore, the page shows "failed (exit 4)" instead of the repair command, which is only in the
   log.
2. **[SUGGESTION]** `setup.sh:179` — `VTE_VERSION` is inherited by a terminal opened from GNOME Terminal, which then needs a
   font with the slanted characters. Only the look of the logo is concerned. No change required.
3. **[SUGGESTION]** `scripts/pam_activate.sh:339` — repeated signals during the early `exit 3` can leave an empty
   `.pam-activate.*` directory.

## 5. Final Verdict

**VERDICT: APPROVED**
