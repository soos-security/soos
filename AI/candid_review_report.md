# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `669daeb21ff2af0d8f12411d70630af6c4e20a4b6ffd9bbb2087046b23dc42ab`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/setup_logo.awk`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Ninth review. Everything up to `65df9330` was approved by the seventh review and was not audited again. The last commit,
the logo drawn by `scripts/setup_logo.awk` and a layout that follows the window, was reviewed as `0f5d45fd` (eighth
review, CHANGES_REQUESTED: a small window hid the page "Do not log out or restart yet"). It is now `d5e7d46d`.

That defect and the three smaller findings on `setup.sh` are fixed, and the three fixes in its code were replayed here.
No CRITICAL or MAJOR defect remains. One new minor finding: under 7 rows the warning still has no room.

## 2. Test Changes (mechanical listing)

- Test files touched by the branch: `setup_contract.rs` (one module line) and `setup_screen_contract.rs` (new against
  `origin/main`). Removed or changed assertions against `origin/main`: none. New `#[ignore]`, `should_panic` or
  tolerances: none.
- Changes of `d5e7d46d` to earlier tests: `awk` and the logo program are added to the fake checkout; SSC16 counts 34 rows
  instead of 32 (stricter); SSC29 looks for `▄` instead of `▀`, in colour and in plain text, because the new logo is made
  of other block characters. No test was weakened.
- New: SSC33 (every page follows the window; a small window keeps the login warning) and SSC34 (contours, sizes and choice of the logo).

## 3. Deep Reasoning Audit

Experiments ran on a fake PC (stub `sudo`, engine, Tailscale helper and `soos-remote`) in a pseudo-terminal, bash 5.2.21,
mawk 1.3.4. What changed since `0f5d45fd` was replayed on `d5e7d46d`; the other experiments ran on `0f5d45fd`, whose code for
them is the same.

### Logic & Architecture

- Failed restore of the PAM stack in a window made small during the build: the warning is shown at 18 x 80 and at 9 x 40,
  the whole page comes back at 24 x 80, and `q` in a small window prints the repair text. PASS. At 5 x 30: FINDING 1.
- `s` or `q` typed while the phone step was still working: the pairing page is shown and waits. PASS.
- Link printed while the Tailscale page is being widened: 0 of 3516 links at the wrong place in 63 changes of size; it was
  3 of 600 in 18 changes before the fix. PASS.
- Tailscale page made small, then large: the link can be lost in a terminal that forgets it. The spec now names this limit
  and the way out. PASS.
- 202 quick presses of Down, with and without a resize storm: none lost, none doubled. Ctrl-D is ignored. PASS.
- 12 runs with a new size every 10 ms from the password to the next question: nothing of the background painter stayed on
  the next page. PASS.
- Pairing page under a resize storm: one code, one "Waiting" line. 20 x 60, 15 x 50, then 37 x 64: the right sentence each
  time, then a complete code. A phone that pairs then counts. PASS.
- Without `awk`: one-line band and a working page. With a UTF-8 locale that is not installed, in 256 colours, and with
  `LANG=C`: the bar and the columns keep their width. PASS.
- Logo: mawk and busybox give the same bytes at the three sizes. It takes 0.06 s at most with mawk, 0.5 s with busybox, and
  is kept until the size of the logo changes. The program has no main rule, so it never reads the terminal. PASS.
- `set -e`, by reading: the new functions run in the background end on commands that succeed. PASS.

### PAM Concurrency & Deadlines

- No PAM or daemon code changed. PASS.

### Panic Safety & Fail-Closed

- Ctrl-C at the welcome page and at the password (130), SIGHUP at the welcome page (129), `q` at the questions, and the
  normal end: echo, line mode, wrap and cursor are back, and no process is left. Ctrl-\ is ignored. PASS.
- SIGTERM or SIGHUP sent to the script alone during the password or the build waits for the running command, as before.
- The HOLD buffer: every page ends with `flush`, and `close_screen` leaves HOLD first, so the restore sequences are always
  written. PASS.

### Test Integrity & Anti-Weakening

- `cargo test --locked -p soos-invariants`: 1724 passed, 0 failed. PASS.
- `test_ssc33_a_small_window_keeps_the_login_warning` looks for the exact title at 18 x 58. The text printed at the end is
  worded differently, so by reading the test fails without the fix. It does not try fewer rows (finding 1).
- SSC34 checks the contours and the sizes, not the drawing itself; the pictures taken here show the right shapes. PASS.

### Memory, Bounds & Secrets

- After a full run with a sign-in link and a pairing code, neither is in the log or in any file written by the setup.
  `widen` never holds the link. The log is 0600. PASS.
- The password is read by `sudo` or `doas` only; the background process of that page reads only the size. PASS.
- Every wait of the new loops ends: the background loops stop when the script is gone. PASS.

### Supply Chain & Automation

- No dependency, workflow or download added; `awk` is optional. PASS.

### English-Only Policy

- PASS.

### Not verified

- Real terminals (the pictures come from a small emulator): what each one keeps when its window shrinks (a comment in
  `widen` says that most keep the link), and how the block
  characters look in its font.
- The real `sudo`, `sudo-rs`, `doas` and PAM modules that write their own text (such text is erased when the page is drawn
  again), gawk, bash 5.3, a Linux console, a real Tailscale account and a real scan of the code.
- Whether a phone that is registering when the window changes loses its code; the spec accepts a new code at each size.
- `shellcheck` is not installed here. The other gates of the workspace (`clippy`, `cargo deny`, other crates) were not run.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `setup.sh:276-289` — in a window that is too small, the page still leaves room for choices that are not
   drawn (`RESERVE`). Replayed with a login at risk: at 9 x 40 the last sentence is missing, and at 5 x 30 only "soos" is
   shown, without the warning. A page with more choices is empty in a few more rows. Not a regression: `65df9330` had no
   room for that title either. Smallest fix: `RESERVE=0` before `too_small` in `show`.
2. **[MINOR]** `scripts/pam_activate.sh:465` — carried over from the seventh review, not changed by this commit. After a
   Ctrl-C during `pam-auth-update` or `authselect` and a failed restore, the page shows "failed (exit 4)" instead of the
   repair command, which is only in the log.
3. **[SUGGESTION]** `scripts/pam_activate.sh:339` — carried over. Repeated signals during the early `exit 3` can leave an
   empty `.pam-activate.*` directory.

## 5. Final Verdict

**VERDICT: APPROVED**
