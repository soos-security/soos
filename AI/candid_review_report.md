# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/extract-presence-core`
- **Base (merge-base)**: `0e8073d6` (re-review after the rebase onto #781 and #783 `soos-companion-state`, and the
  fix `33f1edd2` of the previous MAJOR finding)
- **Reviewed-Diff-Fingerprint**: `00000fb4251ce2a248040cf3e81502b5ac404c2f08a3e2ddfb53099bd28fa317`
- **Audited Files**: the same 54 files as the previous reviews of this branch (presence-core crate, daemon presence
  re-exports, error mapping, moved suites, invariants, records). This review focuses on the rebase hand resolutions in
  `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/lib.rs`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md` and `AI/walkthroughs/380_extract_presence_core.md`, and on commit `33f1edd2`.

## 1. Executive Summary

The production move is unchanged from the first review: the modules are verbatim, the constants are identical, there
is no `unsafe` (`#![forbid(unsafe_code)]`, safe `nix::time::clock_gettime`), and `PresenceError` maps to the same
`DaemonError` variants and messages, so every fail-closed path (clock failure -> `Undeterminable`, config error ->
`DaemonError::Config`) is preserved. The three MINOR findings of the first review are fixed. The MAJOR finding of the
second review (`EXTRACTED` typed `[Extracted; 6]` with seven entries) is fixed by `33f1edd2`, a one-line length change.
No other fixed-size array in the touched files has a length mismatch. The reviewer did not build (a build runs under a
lock); the developer's queued clippy and test build of presence-core, daemon and invariants is the compile evidence.
Verdict: APPROVED.

## 2. Test Changes (mechanical listing, with justification per change)

- The two moved suites are renames with only `use` lines and the Q4 clock-seam type (`DaemonError` -> `PresenceError`)
  changed; no test body, assertion or count changed.
- `presence_config_tests`: two `PresenceConfig::validate` matches move to `PresenceError::Config` with the same
  message check; the `DaemonConfig::validate` assertion is unchanged. Other daemon suites change only clock-seam
  signatures; the admin-cli and gui suites re-point a file path and assert the same string.
- The re-pointed invariants (PAU, PDC, PFU, PTV3, IWP, PFP1, SRP1, PCAL13) assert the same text on the new file; the
  presence scans read a superset of files; SPL4 is tightened; SPL16 gains planted positive and negative cases; the
  daemon allow-list goes 20 -> 19 because `presence_account_tests` moved; SPL17 is added.
- Rebase resolutions: `business_crates` keeps `companion-state` (25 -> 26) and adds `presence-core` (26 -> 27);
  `EXTRACTED` keeps main's `companion-state` entry and adds `presence-core`, now typed `[Extracted; 7]`;
  `PRESENCE_CORE_MODULES` and `PRESENCE_CORE_MOVED_SUITES` are intact; the SPL13 companion-state checks are not
  touched (only the section comment gains the PR 10 clause). No `#[ignore]`, tolerance or escape hatch is added, and
  no assertion is removed or relaxed.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: rebase damage in `EXTRACTED` -> seven well-formed entries (web-crypto, preview-jpeg, companion-http,
  power-supply, admission, companion-state, presence-core) under `[Extracted; 7]`. PASS.
- Tried: other array-length mismatches left by the rebase -> scanned every `const X: [T; N] = [...]` in the touched
  invariant and crate files; `DAEMON_SEPARATE_TEST_BINARIES` (19), `DAEMON_FAMILY_SRC_DIRS` (3),
  `PRESENCE_FAMILY_SRC_DIRS` (2), `BINARY_CRATES` (5) and the presence-core arrays match. PASS.
- Tried: a lost PR 8 fact in the merged SPL rows -> every backticked fragment of each old SPL1-SPL10, SPL16 and SPL17
  row is present in the new row; no row is dropped; no matrix ID is duplicated. PASS.
- Tried: duplicate ADR -> exactly one "Extraction of `soos-presence-core`" entry, with the correct branch name. PASS.
- Tried: constant drift -> the `lib.rs` constants equal the old `presence/mod.rs` set; `PRESENCE_MIN_FACE_RATIO_OFF`
  (0.0) is pinned to `soos_vision::MIN_FACE_RATIO_OFF` at compile time; the `min_face_ratio` default (0.10) is
  untouched. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. PASS.

### Panic Safety & Fail-Closed
- A clock failure in the account guard stays `AccountRefusal::Undeterminable`; the `From<PresenceError>` mapping keeps
  each variant and message; `clock.rs` is the former body verbatim. PASS.

### Test Integrity & Anti-Weakening
- See section 2. PASS.

### Memory, Bounds & Secrets
- No `unsafe`; zeroizing buffers and read bounds moved unchanged; the crate logs nothing. PASS.

### Supply Chain & Automation
- No new external dependency; `scripts/setup.sh` changes comments only. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** Track the move of `switch` and `lost_mode` (with `presence_display_tests`) as an explicit #671
  sub-item so the SPL17 deferral is not lost.

## 5. Final Verdict

**VERDICT: APPROVED**
