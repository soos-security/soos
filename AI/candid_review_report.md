# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/nix-gui-flag-helpers`
- **Base (merge-base)**: `dea9234`
- **Reviewed-Diff-Fingerprint**: `4e561e464990e348cc4f2e329fd19fcec8befd47460575e491ea7c914de53584`
- **Audited Files**: `nix/package.nix`, `Docs/NIXOS.md`

## 1. Executive Summary
The change removes the two `--replace-fail` substitutions for `/usr/bin/touch` and `/usr/bin/rm` from `nix/package.nix`, and their two rows from `Docs/NIXOS.md`. PR #762 had already deleted `TOUCH_PROGRAM` and `RM_PROGRAM` from `crates/gui/src/privileged.rs`, so those patterns matched nothing and `postPatch` failed. The fix is minimal and correct. No Rust, test or script file is touched.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
No test file is touched, no assertion is removed or changed, and there is no new escape hatch. The existing GPA6 test (`crates/gui/tests/feature_control_tests.rs:61-62`) already asserts that `privileged.rs` no longer contains these paths.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Scenario: every remaining pattern must occur exactly once in its target file, because `--replace-fail` fails on zero matches. Counts with `grep -c -F`: `"/usr/bin/pkexec"` 1 and `"/usr/bin/systemctl"` 1 in `privileged.rs`; `"/usr/sbin/usermod"`, `"/usr/bin/journalctl"`, `"/usr/bin/systemctl"` and `"/usr/bin/tailscale"` 1 each in `programs.rs`. PASS.
- Scenario: another FHS path is left unsubstituted. All quoted absolute paths in the two files are `pkexec`, `systemctl`, `usermod`, `journalctl` and `tailscale`, which are substituted, plus `/usr/bin/soos-enroll` and `/usr/bin/soos-admin`. The last two follow `SOOS_BINDIR`, which `nix/package.nix:95` sets to `$out/bin` (`soos_custom_bindir` cfg). PASS.
- Scenario: a stale reference to the removed rows. `grep` for `usr/bin/touch`, `usr/bin/rm`, `TOUCH_PROGRAM` and `RM_PROGRAM` outside `target` and `.git` only hits history. The hits are ADR and walkthrough text describing PR #762 (historical), the GPA6 negative assertions, and old architect and auditor specs. None is a live NixOS doc row or an invariant requiring the substitution. PASS.
- Scenario: the commit follows the build failure's cause. The substitution list now equals the set of FHS constants still in the sources. The author's `nix build` of this branch succeeded. PASS.
### PAM Concurrency & Deadlines
Not affected (no PAM code touched). PASS.
### Panic Safety & Fail-Closed
Not affected. The build now fails closed through `--replace-fail` if a pattern ever disappears. PASS.
### Test Integrity & Anti-Weakening
No tests changed. PASS.
### Memory, Bounds & Secrets
Not affected. PASS.
### Supply Chain & Automation
Only `nix/package.nix` changes, and only by removing lines. No dependency, CI or script change. PASS.
### English-Only Policy
Changed text is English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `nix/package.nix` / `Docs/NIXOS.md` — a source constant and its substitution can drift apart again. A `tests/invariants` check that cross-checks `--replace-fail` patterns against the sources would catch it before the owner's `nixos-rebuild`. Optional, out of scope.

## 5. Final Verdict
**VERDICT: APPROVED**
