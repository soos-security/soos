# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `7a7e7bb9e4f029dd92ea9a36e591c7d98022ac3ea660b7f651c1431542519de4`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Fifth review, on `9697d2c6`: one test fixed after a CI failure on the `ubuntu-26.04` image, a walkthrough renumbered to
477, and a rebase on `bd01204a` (#912). `setup.sh` and `scripts/` are byte-identical to the approved `f68245a3`. The test
is stricter than before. No CRITICAL or MAJOR defect was found. The MINOR and the SUGGESTION of the fourth review are
still open.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/setup_contract.rs` (the child module line) and
  `tests/invariants/src/setup_screen_contract.rs` (new against `origin/main`).
- Removed or changed assertions against `origin/main`: none. New `#[ignore]`, `should_panic` or tolerances: none.
- SSC24 runs the functions of `setup.sh` from a file instead of `bash -c`, and compares stdout and stderr together. The
  expected steps are unchanged, so it still fails when the bar goes back, and now also on any error message.
- SSC16 follows the new walkthrough number.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `git diff f68245a3 9697d2c6 -- setup.sh scripts` is empty. PASS.
- Without #912, the branch differs from the approved one only in SSC24 and in the number 475 changed to 477 (ADR, matrix
  heading and rows, walkthrough name and title, SSC16). The remaining mentions of 475 belong to #912. PASS.
- Rebase: against `bd01204a`, `AI/DECISIONS.md` (1 line), `AI/VERIFICATION_MATRIX.md` (33) and `AI/BACKLOG.md` (1) only
  gain lines; SSC1 to SSC28 appear once each; no conflict marker. PASS.
- bash 5.3, by reading: `setup.sh` and the changed parts of `scripts/` use no construct known to me to behave differently.
  The one place that fails when `BASH_SOURCE` is unset, `ROOT_DIR`, is always run from a file. PASS, with the limit below.

### PAM Concurrency & Deadlines

- No PAM or daemon code changed by this branch. PASS.

### Panic Safety & Fail-Closed

- Unchanged since the approved version. PASS.

### Test Integrity & Anti-Weakening

- Replayed here: the old form prints the unbound `BASH_SOURCE[0]` error and goes on; the new form prints only the steps.
  The CI log shows an empty stdout but not stderr, so the cause given for the failure is plausible, not proven. The new
  form does not depend on it.
- Dependence on this PC: no test of `setup_screen_contract.rs` reads the real `/dev`, group, home, display or camera. They
  use the harness `PATH`, a fixed `/usr/bin/script`, and the host's `bash`, `stty`, `setsid` and coreutils.
- Evidence from the failed run on `ubuntu-26.04`: SSC1, SSC11, SSC12, SSC14, SSC15 (the explicit update), SSC16, SSC17 and
  SSC21 passed there, among them three complete runs through the pseudo-terminal; shards 2 and 3 were green. PASS.
- Most exposed to another bash or a slow machine: SSC28 (order of a trap and the end of a command substitution), SSC20
  (Ctrl-Z) and SSC23 (more than two refreshes within one second). No defect found in them. PASS.

### Memory, Bounds & Secrets

- Unchanged since the approved version. PASS.

### Supply Chain & Automation

- No dependency, workflow or download added. `bash -n` passes on the changed scripts. PASS.

### English-Only Policy

- PASS.

### Not verified

- No cargo command was run. No bash 5.3 is available here: the statement about it comes from reading only, and the next
  CI run is the proof. Which of the other screen tests belong to the part of shard 1 that did not run is not known.
- Ubuntu 26.04 may ship other implementations of `sudo` and coreutils. The tests replace `sudo` with a stub, so the real
  `sudo -v -p`, `sudo -n -v` and `sudo -k` were not exercised there.
- The limits of the fourth review still apply: no real `pam-auth-update`, `authselect`, Tailscale, `sg` or camera, and no
  complete run on a real PC.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `scripts/pam_activate.sh:465` — unchanged from the fourth review. After a Ctrl-C during `pam-auth-update` or
   `authselect`, the helper's answer goes to stderr. If the restore also fails, the page warns but shows "failed (exit 4)"
   instead of the repair command, which is only in the log. Smallest fix: `exec 3>&1` at the start of the helper and
   `>&3` on the `printf` lines of `fail`.
2. **[SUGGESTION]** `scripts/pam_activate.sh:339` — unchanged. Repeated signals during the early `exit 3` can leave an
   empty `.pam-activate.*` directory. Smallest fix: start `cleanup_work` with `trap '' HUP INT QUIT TERM`.

## 5. Final Verdict

**VERDICT: APPROVED**
