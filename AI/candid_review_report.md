# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `chore/remote-next-extraction`
- **Base (merge-base)**: `3c317dd0`
- **Reviewed-Diff-Fingerprint**: `74e1969e9ff8f3b170096579e7c5bb81fd2515207917ba90a52db5d26f46e336`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_extract_companion_credentials.md`, `AI/architect_spec_split_remote_daemon.md`, `AI/walkthroughs/430_extract_companion_credentials.md`, `Cargo.lock`, `Cargo.toml`, `Docs/COMPANION_CREDENTIALS_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `crates/companion-credentials/Cargo.toml`, `crates/companion-credentials/src/{lib,credentials,enroll,passkey_watch,websession}.rs`, `crates/remote/Cargo.toml`, `crates/remote/src/lib.rs`, `crates/remote/src/{credentials,enroll,passkey_watch,websession}.rs` (deleted), `tests/invariants/src/{crate_split_contract,lib,remote_battery_contract,remote_companion_contract,remote_direct_biometric_contract,remote_passkey_contract}.rs`

## 1. Executive Summary

GitHub #671 extraction of `soos-companion-credentials` from `soos-remote`. Verified with
`git diff -M origin/main...HEAD`: the four modules are renames at 98-99 % similarity, and the
only hunks in each are the `use` blocks (`crate::auth::RandomSource` / `RandomError` and
`crate::webauthn::b64url_*` replaced by the identical `soos_web_crypto` items that
`crates/remote/src/auth.rs:42` and `crates/remote/src/lib.rs` already re-exported, so trait and
type identity is unchanged). The 16 constants removed from `crates/remote/src/lib.rs` reappear
in `crates/companion-credentials/src/lib.rs` with identical values, types and doc lines, and the
two compile-time asserts (`WEB_SESSION_EVICT_IDLE_MS < WEB_SESSION_IDLE_MS`,
`MAX_PASSKEYS * 67 + 64 <= MAX_PASSKEY_BASELINE_BYTES`) moved with them. The former paths are
re-exported (`pub use soos_companion_credentials::{credentials, enroll, passkey_watch,
websession}` and the constant list). `p256`/`sha2` left `crates/remote/Cargo.toml`; no remaining
`p256::`/`sha2::` use in `crates/remote` (tests included). The moved modules had no inline test
modules; their tests in `crates/remote/tests` reach them through the re-exports. The pattern
matches the push-core extraction (d6e197e2). No behaviour change found. `crates/remote/src` is
now 19,028 lines, below the 20,000 threshold, as AGENTS.md states.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed check lines: only the two `const _: () = assert!(..)` in `crates/remote/src/lib.rs`
  (moved verbatim to the new lib.rs) and comment/doc text. No `#[test]` removed.
- No new `#[ignore]`, `should_panic`, tolerance or `#[cfg(any())]`.
- `remote_passkey_contract.rs` RMC-S13: the `p256`/`sha2` workspace-dependency assertion moved
  from `crates/remote/Cargo.toml` to `crates/companion-credentials/Cargo.toml` (same property on
  the crate that now uses them; forbidden-crate scans still cover every listed manifest; SPL22
  adds that `crates/remote` must not regain them). Same-property migration.
- RMC-S17: cookie constants read from the new lib.rs, where they are now defined; the exact same
  literals are asserted. `passkey_sources()`: paths migrated, still asserts each file exists.
- `remote_direct_biometric_contract.rs`: `CREDENTIALS` path migrated only.
- `remote_battery_contract.rs` RBS-S6: the allow-list of remote dependencies swaps `p256`,`sha2`
  for `soos-companion-credentials` (narrower: two third-party crates out, one in-house crate in).
- `remote_companion_contract.rs`: family scan dirs extended (wider coverage); the RMC-S4 leaf
  rule allows the new in-house crate and applies the forbidden list to its manifest (stricter).
- `crate_split_contract.rs`: new crate added to `EXTRACTED`, `REMOTE_SOOS_DEPS`, the SPL4 plant
  fixture, the SPL7 constant list and the SPL13 consumer list; new SPL22 test. All additive.
- `tests/invariants/src/lib.rs`: crate added to `test_business_crates_forbid_unsafe_code`.

All changes are Planned Contract Migrations (spec rule 6) or additions; no weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture
Scenarios: a constant value silently changed during the move (all 16 compared line by line:
PASS); a `RandomSource` trait split into two distinct traits (both paths resolve to the
`soos_web_crypto` item: PASS); a moved module keeping a `crate::` reference to a remote-only
item (grep: none: PASS); a dependency cycle (the new crate depends only on
`soos-companion-state` and `soos-web-crypto`, never on `soos-remote`: PASS). PASS.

### PAM Concurrency & Deadlines
No `crates/pam` change. PASS.

### Panic Safety & Fail-Closed
Code bodies unchanged; no new `unwrap`/`expect`/indexing introduced. PASS.

### Test Integrity & Anti-Weakening
See section 2. Every modified assertion keeps its property; SPL22 adds new checks. PASS.

### Memory, Bounds & Secrets
Bounds, `Zeroizing`, constant-time comparison and owner-checked file I/O moved unchanged;
SPL22 forbids `tracing`, spawn, sockets and the wall clock in the new crate. PASS.

### Supply Chain & Automation
No new third-party crate (all workspace-pinned, already in `Cargo.lock`);
`#![forbid(unsafe_code)]` and `[lints] workspace = true` present; tokio limited to workspace
features already in use. PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/VERIFICATION_MATRIX.md` (SPL1, SPL2, SPL3, SPL4, SPL7 rows): the edit replaced
  "and the push extraction" with "the push extraction ... and the owner-credentials extraction"
  without a separating comma ("walkthrough 380) the push extraction"). Add the comma.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md` SPL7 row: the italic note lists the constants
  moved by PR 9 and the push extraction but not the 16 moved here (only SPL22 mentions them);
  add one sentence for consistency.

## 5. Final Verdict

No CRITICAL or MAJOR finding.

**VERDICT: APPROVED**
