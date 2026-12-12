# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/daemon-test-binaries`
- **Base (merge-base)**: `b0f0e433` (fourth review: after `9239799f`, which fixes the third
  review's MAJOR finding; earlier reviews: APPROVED twice on base `cd0b2887`, CHANGES_REQUESTED
  once on `b0f0e433`)
- **Reviewed-Diff-Fingerprint**: `c1999411b34139ce266da33314d6d8ef0feaf1010ec218bc7bc06f926728cd2e`
- **Audited Files**: 104 suites renamed into `crates/daemon/tests/it/`; `it/main.rs`;
  `common/mod.rs`; two doc comments in production sources (`crates/daemon/src/logging.rs`,
  `crates/vision/src/pipeline.rs`); `tests/invariants/src/crate_split_contract.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/pam_response_expiry_contract.rs`;
  `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/375_daemon_test_binaries.md`; six `Docs/` pages.

## 1. Executive Summary

The branch moves 104 `soos-daemon` integration test suites into one `it` target. Twenty suites
stay separate, on the allow-list pinned by SPL16, which gives 21 binaries in all.

`9239799f` removes the stale copy of the ADR left by the rebase. The ADR "Daemon Test-Binary
Allow-List" now appears once, as its current version:
- branch `chore/daemon-test-binaries`;
- `template_account_binding_tests` on the allow-list;
- no `-slice` branch name left.

The `AI/DECISIONS.md` diff against `origin/main` is now that single added line.

Everything else is unchanged from the second and third reviews:
- the `#[test]`/`#[tokio::test]` count in `crates/daemon/tests` is 1,011 at both `origin/main`
  and `HEAD`;
- the only edits are path-only (`use crate::common;` and `include_str!` path depth);
- no assertion, attribute or `#[ignore]` changed;
- no conflict markers, and no duplicate matrix IDs;
- no production code change.

## 2. Test Changes

- **Renames**: 104 suites, either pure renames or renames with path-only edits.
- **Invariant path**: `pam_response_expiry_contract.rs:341` now reads the renamed
  `wire_discriminator_tests.rs` path.
- **SPL15**: strengthened with a `tests/it/` clause.
- **SPL16**: new daemon check, backed by a 20-entry closed allow-list.
- **Removed or weakened checks**: none.
- **New escape hatches**: none.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **`it/main.rs`**: declares the 104 suite files plus a single `common` module.
- **`AI/DECISIONS.md`**: the ADR register now holds one consistent entry.
- PASS.

### PAM Concurrency & Deadlines
- No change under `crates/pam`. PASS.

### Panic Safety & Fail-Closed
- No production code change. PASS.

### Test Integrity & Anti-Weakening
- **Process-global state**: no moved suite installs a global subscriber or panic hook, changes
  the environment or the current directory, changes rlimits, prctl or umask, or locks memory.
- **Account lookup cap**: both suites that hold its slots for long are separate binaries.
- PASS.

### Memory, Bounds & Secrets
- No change. PASS.

### Supply Chain & Automation
- No `Cargo.*`, CI or script change.
- No stale moved-suite path remains in live docs, scripts or CI.
- PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** The thread-local log-capture suites in `it` share `tracing` callsite interest:
   - `log_throttle_tests.rs:117`
   - `log_flood_tests.rs:226`
   - `graceful_shutdown_tests.rs:67`
   - `root_invoker_cap_tests.rs:315`
   - `preview_remote_view_tests.rs:921`
   - `sd_notify_stamp_tests.rs:126`
   - `common/mod.rs:123`

   This is an accepted, documented risk. If a flake appears, move that suite to the allow-list.

The third review's MAJOR finding (the duplicated ADR at `AI/DECISIONS.md:257`) is resolved.

## 5. Final Verdict

**VERDICT: APPROVED**
