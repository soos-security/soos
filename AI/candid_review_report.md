# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/daemon-unsafe-guard`
- **Base (merge-base)**: `origin/main`
- **Reviewed-Diff-Fingerprint**: `aa778686b63e2532d4c4b3ad3382ea2d24b0ec6cf9ca9ed4a0eeabe22bfd84c5`
- **Audited Files**: AI/ARCHITECTURE.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/301_daemon_unsafe_guard.md, crates/daemon/Cargo.toml, crates/daemon/src/lib.rs, crates/daemon/src/mlock.rs, tests/invariants/src/daemon_unsafe_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
Round 2 review (round 1 was APPROVED with two MINOR on the scan). The daemon library root now
denies `unsafe_code` with a single module-level allow on `mod mlock`; `mlockall`/`munlockall` moved to
the safe `nix` wrappers (same success semantics: `is_ok()` equals `== 0`). The strengthened DUS2 scan
closes the round-1 gaps. No production behavior change beyond the wrapper swap. Gate commands pass.

## 2. Test Changes (mechanical listing)
- Test files touched: `tests/invariants/src/daemon_unsafe_contract.rs` (new), `tests/invariants/src/lib.rs` (+4 lines, module registration).
- Removed or changed assertions: none (grep of `-` lines for assert/#[test]/proptest/should_panic is empty).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- No existing test was modified, weakened or deleted.

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: does `deny` plus a module `allow` actually permit the two blocks in `mlock.rs` and nothing else? Yes (clippy `-D warnings` clean on lib and bins). Is `nix` `mlockall` semantics identical to libc (flags, return)? Yes. `munlockall` error is ignored, as before. PASS.
### PAM Concurrency & Deadlines
No PAM crate change. PASS.
### Panic Safety & Fail-Closed
No `unwrap/expect` added in production; failure of `mlockall` still yields `false`. PASS.
### Test Integrity & Anti-Weakening
Round-1 gaps: `unsafe extern`, `unsafe trait`, `#[unsafe(..)]`, `unsafe{` are all caught by the whole-word scan of every daemon source file (self-test pins it, `unsafe_code` identifiers are not false hits). `allow(unsafe_code`/`expect(unsafe_code` outside `lib.rs` is rejected; `lib.rs` is limited to exactly one `#[allow(unsafe_code` placed before `pub mod mlock;`; `forbid` stays allowed (camera_trust.rs has one). `mlock.rs` is pinned to exactly 2 `unsafe` tokens, both `unsafe {` with a directly preceding `SAFETY:` comment. DUS1/DUS2 would fail on previous main. PASS (see MINORs for residual evasions).
### Memory, Bounds & Secrets
No allocation or secret handling change. PASS.
### Supply Chain & Automation
Only a `nix` feature (`mman`) added; no new crate, lockfile unchanged. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `tests/invariants/src/daemon_unsafe_contract.rs:274-277` and `:230-234` — the lint-override check matches the literal `allow(unsafe_code` / `#[allow(unsafe_code`, so `#[allow(unused, unsafe_code)]`, a reordered list, or `allow(warnings)` on a module is not caught. Optional hardening: reject any `allow(`/`expect(` attribute whose argument list contains `unsafe_code`.
- **[MINOR]** `tests/invariants/src/daemon_unsafe_contract.rs:188-196` — `code()` cuts at the first `//`, so a string literal containing `//` earlier on a line hides a following `unsafe`. Theoretical; a line-with-string-aware stripper or rustc's own `deny` (which already fails compilation) covers it.
- **[SUGGESTION]** `#[path = "..."]` modules outside `crates/daemon/src` are not scanned; the compiler `deny(unsafe_code)` still catches them unless an allow is added in `lib.rs`, which DUS1 pins.

None of these is exploitable without also passing the compiler lint and the exact-count check in DUS1.

## 5. Final Verdict
Commands run: `cargo test -p soos-invariants -- daemon_unsafe forbid_unsafe` (10 passed), `cargo clippy -p soos-daemon ... --lib --bins -D warnings` (clean), `cargo test -p soos-daemon ... --test hardening_tests --test swap_protection_tests` (5 + 6 passed), `cargo fmt --check` (clean).

**VERDICT: APPROVED**
