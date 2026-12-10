# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `chore/docs-review-findings`
- **Base (merge-base)**: `10e3b34`
- **Reviewed-Diff-Fingerprint**: `cc1b35288168c16afedf069e67c5001eb21dd34f4018b09779c1f179ee88e24b`
- **Audited Files**: AI/VERIFICATION_MATRIX.md, AI/walkthroughs/300_docs_review_findings.md, Docs/DISTRIBUTION_DEPLOYMENT.md, Docs/GUI_APPLICATION.md, Docs/NETWORK_LOCK.md, Docs/REMOTE_COMPANION.md, README.md, crates/admin-cli/src/args.rs, packaging/pam/fedora/soos/README, scripts/setup.sh, tests/invariants/src/docs_review_findings_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
Documentation corrections for GitHub #495, #497, #546, #552, #586, #604, plus six pinning invariants (DRF1-DRF6). Every factual claim was checked against the code and packaging; all hold. The only non-doc code changes are a doc comment (`args.rs`) and two printed `info` lines (`setup.sh`). Three recommendation parts are left unaddressed, recorded as MINOR items below; none is a behaviour or security defect.

## 2. Test Changes (mechanical listing)
- New file `tests/invariants/src/docs_review_findings_contract.rs` (6 tests) and a `mod` line in `tests/invariants/src/lib.rs` (+5 lines).
- Removed lines in the patch: 5 prose lines (NETWORK_LOCK gap bullet, GUI doc sentence, REMOTE_COMPANION "counts add up" sentence, README and args.rs test-pam wording). No assertion, `#[test]`, `#[ignore]`, `should_panic`, tolerance or existing test was removed or changed. DRF1/DRF2/DRF6 assert the old wording is gone, which is the intended contract.
- `cargo test -p soos-invariants --lib -- drf`: 6 passed (verified after forcing a rebuild in this worktree).

## 3. Deep Reasoning Audit
### Logic & Architecture
- #495: polkit file is `packaging/polkit/49-soos-network-lock.rules`; `p` < `s` ordering is correct; the logind `allow_active=yes` power-off/reboot/firmware claim matches the issue's extracted policy; `systemctl --user stop soos-remote` matches the user-unit design (ADR 2026-10-06). PASS.
- #497: `test_pam.rs` sends a real `RequestKind::Auth`; README and clap help now say so. PASS.
- #546: `success=done` (Fedora system-auth/password-auth), `success=end` (Debian), `success=4` (Arch) verified in packaging. Effects (homed/ecryptfs/keyring) match the issue's trace. PASS.
- #552: `ColorImage::from_rgb` + `ctx.load_texture` copies are real; doc is accurate. PASS (see MINOR 2).
- #586: node-name statement added in REMOTE_COMPANION section 8 and both printed setup branches. PASS (see MINOR 3).
- #604: `PUSH_TOPIC = "soosalerts"` (push.rs/lib.rs:484), `tag = "soos-alerts"` (sw.js:31) and the cleared carry on `Delivered` match; the old "add up" claim is replaced by the accepted residual (W-11). PASS.
### PAM Concurrency & Deadlines
No PAM code touched. PASS.
### Panic Safety & Fail-Closed
No production logic changed. The PAM caveat text states the face path stays fail-closed. PASS.
### Test Integrity & Anti-Weakening
Nothing weakened; new tests could fail against a plausible wrong edit (text reverted). They are text-pinning only, which is acceptable for a docs change. PASS.
### Memory, Bounds & Secrets
N/A. The GUI doc now discloses the unwiped residual. PASS.
### Supply Chain & Automation
`scripts/setup.sh`: only two added `info "..."` lines inside `print_companion_guide` (Funnel branch and Serve branch); no variable, control flow or command changed. No Cargo/CI changes. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `Docs/NETWORK_LOCK.md:108` — "allow_active=yes" is the stock default for power-off, but logind uses the `*-multiple-sessions` actions (admin auth) when other users are logged in, and some distributions override it. Consider adding "when no other user is logged in; distributions may override".
- **[MINOR]** `Docs/GUI_APPLICATION.md:358` — #552's recommendation also asked for `RLIMIT_CORE=0` / `PR_SET_DUMPABLE=0` for the GUI; this is not done (remote has `process_guard.rs`, `crates/gui` has none). The doc says a core dump can contain frames, which is accurate; track the hardening as a follow-up and mention it in the PR.
- **[MINOR]** `Docs/REMOTE_COMPANION.md:2238` — #586 items 2 and 3 (doctor warning on extra Serve handlers, second session secret) and #495's "also add to NETWORK_LOCK section 1 and REMOTE_COMPANION section 8" are not covered; the PR must not use closing keywords for those parts (or must open follow-ups). `Docs/NETWORK_LOCK.md` section 1 still only says "speed bump".
- **[SUGGESTION]** `AI/DECISIONS.md` ADR 2026-10-06 (8) still says "delivered counts add up"; the REMOTE_COMPANION correction supersedes it. A short note could avoid contradiction.

## 5. Final Verdict
Gate status: `soos-invariants` lib: 1032 passed, 85 failed; all 85 are the known host-only setup/installer/NixOS failures (no `/bin/bash`, install paths); none touches the new module or the changed docs.

**VERDICT: APPROVED**
