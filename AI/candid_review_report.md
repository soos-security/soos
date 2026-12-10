# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/daemon-unsafe-guard`
- **Base (merge-base)**: `10e3b34f`
- **Reviewed-Diff-Fingerprint**: `a6890c48a8b9b970d39a1c66226700b82e7322b797e7f8bcf7fa7e5a15550ef8`
- **Audited Files**: AI/ARCHITECTURE.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/301_daemon_unsafe_guard.md, crates/daemon/Cargo.toml, crates/daemon/src/lib.rs, crates/daemon/src/mlock.rs, tests/invariants/src/daemon_unsafe_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
Closes GitHub #647 (XUNS-01): the daemon library root now denies `unsafe_code` with a single module-level allow on `mod mlock`; `mlockall`/`munlockall` move to the safe `nix::sys::mman` wrappers; a new invariant module pins the policy. The change is behavior-preserving and no existing test was touched. Only minor guard-robustness findings remain.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
- Test files in the patch: `tests/invariants/src/daemon_unsafe_contract.rs` (new) and `tests/invariants/src/lib.rs` (one `mod` line added).
- Removed or changed assertions: none (the grep for removed `assert`/`#[test]` lines is empty).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests` modules touched: none.

## 3. Deep Reasoning Audit
### Logic & Architecture
- `nix::sys::mman::mlockall(MCL_CURRENT | MCL_FUTURE).is_ok()` is equivalent to `libc::mlockall(..) == 0` (nix maps -1 to Err via errno). `munlockall` ignores its result, as before. PASS.
- Only the slice `mlock`/`munlock` blocks stay `unsafe`, in a documented module. `deny` rather than `forbid` is required for the one exception. `main.rs` keeps `forbid`. No other `unsafe` exists in crates/daemon/src (grep). PASS.
- Cargo: `mman` feature added to the existing workspace nix dependency; no new crate. PASS.
### PAM Concurrency & Deadlines
Not touched (daemon only). PASS.
### Panic Safety & Fail-Closed
No unwrap/expect added in production code; mlockall failure still yields `false` and the existing warn/health path. PASS.
### Test Integrity & Anti-Weakening
Ran: soos-invariants `daemon_unsafe forbid_unsafe` (8 passed), hardening_tests and swap_protection_tests (5 and 6 passed), daemon clippy on lib and bins with -D warnings (clean). The `arithmetic_side_effects` error in crates/daemon/tests/status_memory_locked_tests.rs:69 under --all-targets is pre-existing and outside the diff. Weaknesses of the new guard are in the findings below. PASS with MINOR findings.
### Memory, Bounds & Secrets
No change in allocation or logging; the mlock semantics are unchanged. PASS.
### Supply Chain & Automation
Only a nix feature flag; no deny.toml or CI change. PASS.
### English-Only Policy
All new text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `tests/invariants/src/daemon_unsafe_contract.rs:98-101` — DUS2 matches only the literal tokens `unsafe {`, `unsafe fn`, `unsafe impl`. `unsafe extern "C" {`, `unsafe trait`, `#[unsafe(no_mangle)]` and the unformatted `unsafe{` are not detected. The compiler `deny(unsafe_code)` still catches them unless an `allow` is added elsewhere, so the invariant alone is incomplete. Suggest a word-boundary scan for `unsafe` followed by anything other than a comment, or an additional check that `unsafe_code` is not named in an `allow`/`expect` attribute outside lib.rs.
- **[MINOR]** `tests/invariants/src/daemon_unsafe_contract.rs:38-45` — `code()` cuts each line at the first `//`, which also cuts at `//` inside a string literal (for example a URL), and ignores `/* */` blocks. An `unsafe` after such a string on the same line is hidden. The effect is limited by the compiler lint.
- **[SUGGESTION]** `tests/invariants/src/daemon_unsafe_contract.rs:98` — DUS2 also does not cover `crates/daemon/build.rs` (none exists today) or a new `src/bin/`; the walk of `src/` does include bins, so only build.rs is open.

## 5. Final Verdict
**VERDICT: APPROVED**
