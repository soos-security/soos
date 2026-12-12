# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/crate-size-assessment`
- **Base (merge-base)**: `dfab112f`
- **Reviewed-Diff-Fingerprint**: `076f31c0ef411f2b1ec54189208780bb799dc3e8ff91b9abdc4de92779df170b`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_crate_size_assessment.md`, `AI/walkthroughs/400_crate_size_assessment.md`,
  `Docs/PASSWORD_ALERTS_CRATE.md`, `Docs/PUSH_CORE_CRATE.md`, `Docs/README.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/password-alerts/src/alerts.rs`,
  `crates/password-alerts/src/lib.rs`, `crates/push-core/Cargo.toml`, `crates/push-core/src/lib.rs`,
  `crates/push-core/src/offline.rs`, `crates/remote/src/alerts.rs`, `crates/remote/src/lib.rs`,
  `crates/remote/src/offline.rs`, `tests/fixtures/mod.rs`,
  `tests/fixtures/tests/readme_fixture_tests.rs`, `tests/invariants/src/crate_split_contract.rs`,
  `tests/invariants/src/remote_offline_contract.rs`

## 1. Executive Summary

Two parts. (1) A pure code move (GitHub #671): the NetworkManager-free part of
`crates/remote/src/offline.rs` (classifier, run marker, tracker, `remote-network.json` store, view
types) and 4 constants move to `soos-push-core`; the Web Push trigger rule and the lock-screen
resolution, with 3 constants, move to `soos-password-alerts`. Everything is re-exported at the old
paths. (2) A documentation-only assessment ADR deciding that `soos-daemon`, `soos-gui` and
`soos-admin-cli` are not split now, with a new contract SPL21.

The move was checked mechanically: the removed lines of each old file were diffed against the
added lines of each new file. The only differences are module docs, section banners, import paths,
`crate::journal::EXE_DELETED_SUFFIX` → imported `EXE_DELETED_SUFFIX`, two `fn` → `pub fn`
(with `#[must_use]` and a doc line), and the `from_store_error` signature. Constants are
byte-identical, including the compile-time bound
`MAX_OFFLINE_INTERVALS * 192 + 256 <= MAX_NETWORK_STORE_BYTES`. No blocking finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Files touched: `tests/fixtures/mod.rs` (one doc-comment path),
  `tests/fixtures/tests/readme_fixture_tests.rs`, `tests/invariants/src/crate_split_contract.rs`,
  `tests/invariants/src/remote_offline_contract.rs`.
- Removed assertion lines:
  - `crates/remote/src/lib.rs`: `const _: () = assert!(MAX_OFFLINE_INTERVALS * 192 + 256 <= MAX_NETWORK_STORE_BYTES);`.
    This is not a test. The compile-time bound moved verbatim to `crates/push-core/src/lib.rs`,
    which now owns both constants.
  - ROA-S3 `lib.contains("pub const MAX_NETWORK_STORE_BYTES: usize = 8192;")` and
    `...MAX_OFFLINE_INTERVALS: usize = 32;`. They are replaced by the same two string assertions
    on `crates/push-core/src/lib.rs`, with the same values. This is a path migration only; the
    re-export is enforced by compilation of `soos-remote`.
- `readme_fixture_tests.rs`: `OfflineState`, `NetworkMonitor` and `OfflineView` are now read from
  `crates/push-core/src/offline.rs`. The expected values are unchanged, so this is a path
  migration only.
- `crate_split_contract.rs`: closed allow-lists grow (`PASSWORD_ALERTS_CONSTANTS` 17→20,
  `PUSH_CORE_CONSTANTS` 5→9, `PASSWORD_ALERTS_HISTORY_API` 16→23, `PUSH_CORE_OFFLINE_API`
  4→20). The "not defined again in remote" deny-lists grow too, which strengthens them. One
  re-export exemption was added: `reresolve_with_coverage`, which was private before and so has
  no former path, the same case as `probe_line_is_root`. New SPL21 test.
- No `#[ignore]`, `should_panic`, tolerance, or inline test module change.

Verdict: no assertion is weakened, and every change is an allow-list or path migration that the
move requires.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Byte identity.** Ran a line diff of the removed and added blocks for both modules: all logic
  is identical. Log/audit text is untouched, because the audit events stay in `soos-remote`. The
  store format is unchanged: `STORE_VERSION`, field names and the size and interval bounds.
- **`StateFileError` mapping.** Before: `StateFileError` → `StoreError` via `From`
  (Io→Io, Insecure→Insecure, TooLarge→TooLarge) → `NetworkStoreError`
  (Insecure|TooLarge→Refused, Malformed→Malformed, Busy→Locked, _→Io). The old call sites passed
  only `StateFileError`, from `read_owned_file`, `try_lock_file`, `check_parent_dir` and
  `write_atomic`. `StateFileError` has exactly three variants and is not `non_exhaustive`, so the
  `Malformed` and `Busy` arms were unreachable. The new direct match gives an identical result for
  every input: PASS. The lock-held case still maps through `Ok(None)` → `Locked`.
- **Public API.** Every `pub` item of the old `offline.rs` is either still defined there or
  re-exported from `soos_push_core::offline` (checked with `comm`). The alerts items are
  re-exported in `crates/remote/src/alerts.rs`.
- **Dependency direction.** The `push-core` and `password-alerts` manifests are unchanged apart
  from the description, and `Cargo.lock` is unchanged. Every import they need (`companion-state`,
  `web-crypto`, `serde`, and the password-alerts `journal`) already existed. No new edge and no
  cycle: PASS.
- **ADR figures.** Recounted with `wc -l`: `remote` 19,498/70,265, `daemon` 12,732/50,763,
  `gui` 15,775/30,888, `admin-cli` 10,983/22,467, `tests/invariants` 92,223, push-core 2,248,
  password-alerts 2,103. Also `dispatcher.rs` 2,603, `config.rs` 1,406, `app.rs` 2,713, `gdm.rs`
  2,277 and `pam_stack.rs` 1,110; 43 `gui` and 39 `admin-cli` integration test files; `remote`
  `src/` at the base 20,095. All match the ADR, AGENTS.md and walkthrough 400. The reasoning
  ("no split, group test binaries first") is consistent with ADR 2026-12-10 Q1 (only `src/`
  counts).

### PAM Concurrency & Deadlines
Not touched (no `crates/pam` change): PASS.

### Panic Safety & Fail-Closed
The moved code has no `unwrap`, `expect` or indexing (checked). Error paths still map to
`Refused`/`Malformed`/`Locked`/`Io`, with no new success path: PASS.

### Test Integrity & Anti-Weakening
See section 2. Runs through the build lock:
- `soos-invariants` with filters `spl roa rac`: 1259 passed.
- `soos-push-core` and `soos-password-alerts`: all green.
- `soos-test-fixtures rac`: green.
- `soos-remote` with filters `offline` (33) and `lock_screen` (18): green.
- `cargo clippy -p soos-remote -p soos-push-core -p soos-password-alerts --all-targets --all-features -D warnings`: clean.

### Memory, Bounds & Secrets
- The new `pub` items are `OfflineView::store_failed()` (a constant "store failed" view, no data)
  and `reresolve_with_coverage` (the same lock-screen path resolution already public through
  `reresolve_lock_screen_programs`).
- `LockScreenHistory` keeps no `Debug`, so paths are not printable.
- Nothing sensitive is exposed, and the moved crates add no logging: PASS.

### Supply Chain & Automation
No dependency, `deny.toml`, workflow or script change: PASS.

### English-Only Policy
All added text is English. The only non-ASCII characters are the usual tree, arrow and section
glyphs and ✅: PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/password-alerts/src/lib.rs:12`: one module-doc line runs to about 150
  columns after the edit, because the sentence was appended without rewrapping. rustfmt does not
  wrap comments, so CI is unaffected. Rewrap at 100 columns when convenient.
- **[SUGGESTION]** `AI/walkthroughs/400_crate_size_assessment.md`: number 399 is absent on this
  branch. It is reserved by a parallel branch (`399_setup_wizard_enrollment_retry.md` in another
  worktree), so this is fine. Make sure the merge order does not leave a gap or collision.
- **[SUGGESTION]** ROA-S3 now pins the store bounds in `crates/push-core/src/lib.rs` only. The
  re-export at `soos_remote::MAX_NETWORK_STORE_BYTES` is enforced only by compilation of its
  users. That is sufficient today; a one-line `pub use soos_push_core::{` check could pin it
  explicitly.

## 5. Final Verdict

**VERDICT: APPROVED**
