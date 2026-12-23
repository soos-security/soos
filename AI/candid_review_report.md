# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `7b405529beff6ca8f046110049dd2873987bbf41fab9c30a1e19f9f6851c4b15`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/setup_logo.awk`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Tenth review. Everything up to `859f5854` was approved by the ninth review and was not audited again in depth. This review
covers the last commit, `ce55ee72`: characters cut by a slanted line in the setup logo where the terminal draws them itself
(VTE 0.76 or later), and the login warning kept in a very small window (finding 1 of the ninth review).

Finding 1 of the ninth review is fixed. No CRITICAL or MAJOR defect was found. One new minor finding: the warning loses the
end of its last word in a window of 30 columns or less.

## 2. Test Changes (mechanical listing)

- Test files touched by the branch: `setup_contract.rs` (one module line) and `setup_screen_contract.rs` (new against
  `origin/main`). Removed or changed assertions against `origin/main`: none. New `#[ignore]`, `should_panic` or
  tolerances: none.
- Changes of `ce55ee72` to earlier tests: one line replaced, the loop of SSC34 over 3 sizes, which now runs over the same 3
  sizes with and without slanted characters. Every earlier assertion is still there. No test was weakened.
- New assertions: SSC33 also asks for the login warning at 5 x 30; SSC34 checks that slanted characters appear only with
  `slant=1`, and on the screen for five pairs of `TERM` and `VTE_VERSION`, one of them hostile.

## 3. Deep Reasoning Audit

Experiments ran on a fake PC (stub `sudo`, engine, Tailscale helper and `soos-remote`) inside the real VTE 0.76.0 engine,
off screen, with bash 5.2, mawk and busybox awk.

### Logic & Architecture

- Geometry: the ends and the filled side of all 22 characters U+1FB3C to U+1FB51 were compared with their Unicode names,
  none is missing or wrong. All 24 characters (with U+25E2 and U+25E3) were also drawn by VTE and compared point by point
  with the table: at most 1.8 % of a cell differs with a 19 x 38 cell, 2.7 % with a 10 x 19 cell (smoothed edges). PASS.
- Pictures at 24 x 80, 36 x 116 and 48 x 152, with and without slanted characters: the right shapes, smooth corners and
  star, no hole; same drawing in 256 colours. PASS.
- mawk and busybox awk give the same bytes at the 3 sizes, with `slant` 0, 1 and empty. The program needs `LC_ALL=C`
  (a French locale changes its output) and `setup.sh` sets it. PASS.
- Time, best of 5 on a loaded PC, for 4, 6 and 8 rows: mawk 0.06, 0.18 and 0.22 s (0.02, 0.02 and 0.03 s before this commit);
  busybox 0.18, 0.46 and 0.56 s. It is paid once for each change of logo size. Acceptable. PASS.
- `VTE_VERSION`: 7600, 8203, 10000 and 99999 turn the characters on; 7599, 760, 0, empty, unset, a leading zero, a minus
  sign, a space, two lines, 6 and 20 digits, full-width digits and `a[$(command)]` do not. No command ran. In some locales
  the pattern accepts digits of another script: bash then prints one arithmetic error, before the screen opens, and goes on. PASS.
- `TERM` of tmux, screen and the Linux console, `LANG=C` or `LC_ALL=C`: no slanted character. `NO_COLOR`: no logo at all.
  ssh does not pass `VTE_VERSION` by default, so the block characters are used there (by reading). PASS.
- 130 quick changes of size over the welcome, password and build pages, including 5 x 30: the next pages are complete,
  drawn once, with the logo of the right size. PASS.
- Login at risk, 18 x 58 down to 3 x 30: the warning is the first line; with 1 or 2 rows only "soos" is shown; the whole
  page comes back at 24 x 80 and `q` in the small window prints the repair text. Without a login at risk, 5 x 30 to 1 x 2: no
  error, and the page comes back. PASS, except FINDING 1.
- Pairing page in a low window: its keys are now a sentence, because the words of a paragraph are joined by one space; `s`
  and `q` are still read (by reading). PASS.
- The specification, the matrix line SSC34 and the walkthrough match the code. PASS.

### PAM Concurrency & Deadlines

- No PAM or daemon code changed. PASS.

### Panic Safety & Fail-Closed

- The new test of `VTE_VERSION` is an `if`: its failure cannot stop the script under `set -e`. `RESERVE=0` is local to
  `too_small`, so the choices of the next page keep their room. A logo with a wrong number of lines still gives the
  one-line band. PASS.

### Test Integrity & Anti-Weakening

- Run here: `cargo test --locked -p soos-invariants -- test_ssc33 test_ssc34 test_ssc31`: 4 passed, 0 failed. The whole
  suite was not run in this review.
- With the fix of `too_small` removed on the fake PC, 5 x 30 shows only "soos": the new step of SSC33 cannot pass without it. PASS.
- SSC34 does not check the geometry of the slanted characters: a mirrored one would pass. It was checked here instead. PASS.

### Memory, Bounds & Secrets

- The new code handles no secret, and writes no file. The loops of the logo have fixed bounds. PASS.

### Supply Chain & Automation

- No dependency, workflow or download added. PASS.

### English-Only Policy

- PASS.

### Not verified

- gawk (not installed; by reading, nothing in the program is specific to mawk), bash 5.3, and a real tmux or ssh session (only
  their environment was tried).
- VTE versions other than 0.76.0, and what a terminal without these characters in its font shows.
- The real `sudo`, `doas` and PAM, a real Tailscale account and a real scan of the code.
- The whole `soos-invariants` suite, `clippy`, `cargo deny` and `shellcheck` were not run here.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `setup.sh:299` — in a window of 30 columns the warning needs 31 (two spaces, then 29 characters), so it reads
   "Do not log out or restart yt"; at 20 columns, "Do not log out ort". SSC33 does not see it, because it reads what is
   written and not what the terminal shows. The meaning stays clear at 30 columns. Smallest fix: `local PAD=""` next to
   `RESERVE=0` in `too_small`.
2. **[MINOR]** `scripts/pam_activate.sh:465` — carried over from the seventh review, not changed by this commit. After a
   Ctrl-C during `pam-auth-update` or `authselect` and a failed restore, the page shows "failed (exit 4)" instead of the
   repair command, which is only in the log.
3. **[SUGGESTION]** `setup.sh:179` — `VTE_VERSION` is inherited: another terminal opened from GNOME Terminal, or tmux set to
   `TERM=xterm-256color`, also gets the slanted characters and needs a font that has them. Only the look of the logo is
   concerned. No change required.
4. **[SUGGESTION]** `scripts/pam_activate.sh:339` — carried over. Repeated signals during the early `exit 3` can leave an
   empty `.pam-activate.*` directory.

## 5. Final Verdict

**VERDICT: APPROVED**
