# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/ci-i686-runner`
- **Base (merge-base)**: `356419f2`
- **Reviewed-Diff-Fingerprint**: `72b58d7973c77bf043bed02137f534c6e50bf507612473347271726c39d4eb2a`
- **Audited Files**: .github/workflows/ci.yml, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/304_ci_runner_pin.md, tests/invariants/src/ci_runner_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
The Clippy job is pinned to `ubuntu-24.04` because gcc-multilib is missing on the 26.04 image. Minimal, correct, consistent with android.yml and browser.yml. New invariant test passes; no findings above MINOR.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
Only one new test file (ci_runner_contract.rs, registered in lib.rs). No assertion removed or changed, no #[ignore], no should_panic, no tolerance. No inline test modules added.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Is `ubuntu-24.04` a valid hosted label: yes, it is already used by android.yml:42 and browser.yml:55. PASS.
- Image-dependent steps in the clippy job: caches use `runner.os` (Linux) plus hashFiles(Cargo.lock), not the image version; Swatinem rust-cache keys on rustc, not the image. Pinning cannot poison caches. gcc-multilib is installed only in this job (ci.yml:207). PASS.
### PAM Concurrency & Deadlines
Not touched. PASS.
### Panic Safety & Fail-Closed
No production code. PASS.
### Test Integrity & Anti-Weakening
- Job extraction: rest starts at "  clippy:"; the end is the first "\n  " followed by a lowercase letter on a line ending with ':' i.e. the next 2-space-indented job key (nested 4-space lines are skipped because the char after two spaces is a space; comment lines are skipped). It therefore stops at "  test:" (the preceding "# Job 3" comments stay in the slice, harmless). Verified by reading ci.yml: it isolates the clippy job. If the end were ever not found it would fall back to the rest of the file, but the `!contains("runs-on: ubuntu-latest")` check would then fail on the other jobs (fail-closed, not vacuous). The gcc-multilib assertion guards against an empty slice.
- Test run: `cargo test --locked -p soos-invariants --all-features -- ci_runner` passes (1 test).
### Memory, Bounds & Secrets
N/A. PASS.
### Supply Chain & Automation
No action or permission changes; runner label only. PASS.
### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `tests/invariants/src/ci_runner_contract.rs:31-52` — the extraction is convoluted (redundant `rest[3..].find` wrapper, repeated slicing, byte-offset +3 assumes 2-space indentation); a simple scan of lines for the next `^  [a-z]` key would be clearer. Not blocking.
- **[MINOR]** `tests/invariants/src/ci_runner_contract.rs:55` — `contains("runs-on: ubuntu-24.04")` also matches `ubuntu-24.04-arm`; harmless here.
- **[SUGGESTION]** `AI/walkthroughs/304_ci_runner_pin.md` — fine; the matrix row CIR1 matches the test name.

## 5. Final Verdict
**VERDICT: APPROVED**
