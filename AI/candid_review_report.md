# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `3c8cced44d7e9beca09db5682f2b0f69a0f340c38fc60d4c1aaeafe0ca7dec6a`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Seventh review. The first commit of the branch was approved before. The second, the look of the screen, was reviewed as
`d7fc57be` (sixth review, CHANGES_REQUESTED: the last page could show a phone as connected when none was). It is now
`b827443d`. That defect and four smaller findings are fixed, and each fix in the code was replayed here. No CRITICAL or
MAJOR defect remains. `scripts/` is unchanged by this commit; its two minor findings stay open for a change of their own.

## 2. Test Changes (mechanical listing)

- Test files touched by the branch: `setup_contract.rs` (one module line) and `setup_screen_contract.rs` (new against
  `origin/main`). Removed or changed assertions against `origin/main`: none. New `#[ignore]`, `should_panic` or
  tolerances: none.
- Changes of `b827443d` to earlier tests: a `--version` answer in the `sudo` stub, the `start_after` helper (same command
  line when its argument is empty), and the SSC16 row count from 28 to 32, which is stricter. No test was weakened.
- New: SSC29 to SSC32. Since the sixth review only `test_ssc32_a_skipped_phone_is_not_connected` was added.

## 3. Deep Reasoning Audit

Experiments ran on a fake PC (stub `sudo`, engine, Tailscale helper and `soos-remote`) in a pseudo-terminal, bash 5.2.21.
What changed since `d7fc57be` was replayed on `b827443d`; the other experiments ran on `d7fc57be`, whose code for them is
the same.

### Logic & Architecture

- Exit 8 (Tailscale only), then Skip on the pairing page: the last page now says "Phone not connected: run ./setup.sh again
  to add it". A phone that pairs still counts (SSC18). PASS.
- Pairing page at 60 columns: the whole link is shown, on two lines. In a 36x60 window with a larger code the page moves up
  by one row, the band, and the code stays complete. PASS.
- Line wrap is off again after the pairing code, also when `soos-remote phone` fails, and on again at the end. PASS.
- The filled bar has the same width at every value, also with a UTF-8 `LANG` that is not installed. PASS.
- Window changed during a question (24x80, 20x60, 12x60, 9x40 and back) and during the build: the choices stay visible,
  the chosen row is kept, nothing scrolls. The spec names the pages that are not drawn again. PASS.
- 301 quick presses of Down across the one-second refreshes: none lost, none doubled. PASS.
- Ctrl-C at the welcome page, the password, the "Make this window" pages and the pairing page: the setup ends, with 130, or
  0 when soos is ready. During the build it leads to the problem page; at the Tailscale link, back to the choices. PASS.
- `set -e`: every new function ends on a command that cannot fail by arithmetic; empty arrays, `printf -v` on an array
  element and slices are correct on 5.2. Nothing known to differ on 5.3, by reading only. PASS.

### PAM Concurrency & Deadlines

- No PAM or daemon code changed. PASS.

### Panic Safety & Fail-Closed

- "Do not log out or restart yet" keeps its text, its reason and its choices in a 20x60 window. PASS.
- Terminal: echo and line mode were back after each of the Ctrl-C exits above; the autowrap, cursor, colour, screen and
  title sequences are sent at the end. PASS.

### Test Integrity & Anti-Weakening

- By reading: SSC29 fails when a restore sequence is missing or a colour is left in plain mode; SSC30 fails without the size
  check of `choose`; SSC31 fails without `RESERVE` or without the limit in `line`; SSC32 fails without `blue_page`. PASS.
- The new test takes the scenario of the former MAJOR (exit 8, then Skip). By reading, it fails on `d7fc57be`, on the last
  page and on the line wrap. PASS.
- SSC30 changes the size 2 s after the start and needs the first page before that. The page took 0.6 s here, 0.74 s with 48
  runs at once on 16 cores. PASS.
- The 256 colours and the plain prompt for `sudo-rs` have no test.

### Memory, Bounds & Secrets

- A log line with escape sequences, `\e`, `\c`, `\0033` and `*` is shown as harmless text on the problem and details
  pages. PASS.
- The Tailscale link and the pairing code pass through `sed -u` only: no file, no variable, and the arguments of `sed` hold
  only spaces and colours. `pipefail` still reports a failed `soos-remote phone`. PASS.
- The password is read by `sudo` or `doas` only; the script sees its exit code. PASS.

### Supply Chain & Automation

- No dependency, workflow or download added. PASS.

### English-Only Policy

- PASS.

### Not verified

- No cargo command was run: the test results are the author's.
- The real `sudo`, `sudo-rs` and `doas`: that the original `sudo` prints the prompt unchanged, and the look with its lecture
  or with PAM modules that write their own text, come from knowledge of `sudo`, not from a run.
- bash 5.3, real terminals (the pictures come from a small emulator), a Linux console, a real Tailscale account, a real
  scan of the code, and a painter killed exactly in the middle of a sequence.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `scripts/pam_activate.sh:465` — carried over, not changed by this commit. After a Ctrl-C during
   `pam-auth-update` or `authselect`, the helper's answer goes to stderr. If the restore also fails, the page warns but
   shows "failed (exit 4)" instead of the repair command, which is only in the log. Fix: keep the helper's own output on a
   separate descriptor for the `printf` lines of `fail`. Not descriptor 3: the author reports that debconf uses it under
   `pam-auth-update` (not checked here).
2. **[SUGGESTION]** `scripts/pam_activate.sh:339` — carried over. Repeated signals during the early `exit 3` can leave an
   empty `.pam-activate.*` directory. Smallest fix: start `cleanup_work` with `trap '' HUP INT QUIT TERM`.

## 5. Final Verdict

**VERDICT: APPROVED**
