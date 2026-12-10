# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/remote-session-cap`
- **Base (merge-base)**: `cf6281c`
- **Reviewed-Diff-Fingerprint**: `4767e4b327c0ee3fa9b0ebfbecffac6efcdcb2a97558345b4d0fe3b86e2e2967`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/303_remote_session_cap.md, crates/remote/src/lib.rs, crates/remote/src/logind.rs, crates/remote/tests/config_tests.rs, crates/remote/tests/session_cap_tests.rs

## 1. Executive Summary
GitHub #609 (RUNL-03): `MAX_LISTED_SESSIONS` 256 -> 8192 (logind default `SessionsMax`), owner filter moved into pure `select_own_sessions`. After the merge of `origin/main`, the DECISIONS and matrix diffs against main only add this branch's ADR and the RSC1-RSC3 block (verified, one added line and eight added lines, no removals). No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)
- `crates/remote/tests/config_tests.rs`: one removed assertion `MAX_LISTED_SESSIONS == 256`, replaced by `== 8192`. Justified by the owner-approved migration recorded in the ADR item (3); no other assertion changed.
- `crates/remote/tests/session_cap_tests.rs`: new (3 tests). No `#[ignore]`, `should_panic`, tolerance or epsilon introduced.

## 3. Deep Reasoning Audit
### Logic & Architecture
Scenarios: 300 foreign sessions plus owner; exactly 8192 vs 8193 rows; 17 own sessions; invalid id `../evil`. Order of checks preserved (listing bound, uid and id filter, own cap); id validation still precedes any per-session call. PASS.
### PAM Concurrency & Deadlines
Not touched (`crates/pam` unchanged). PASS.
### Panic Safety & Fail-Closed
No unwrap/expect/indexing in production code; overflow of either bound returns `TooManySessions` (still fail closed, unavailable/503). PASS.
### Test Integrity & Anti-Weakening
Boundary tests would fail against an off-by-one (`>=`) or the old 256 cap; RSC1 fails against the old code. PASS.
### Memory, Bounds & Secrets
Decoded listing still bounded (8192 tuples, additionally bounded by the D-Bus message size limit); no secrets logged; the `to_string()` of object paths is per row, bounded. PASS.
### Supply Chain & Automation
No Cargo, CI or script change. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `AI/architect_spec_remote_companion.md:468` still lists 256 for `MAX_LISTED_SESSIONS`; it is a historical spec, superseded by the ADR, so no change is required.

## 5. Final Verdict
Gates run: `cargo test -p soos-remote` (session_cap 3, config 32, session 10, server 40) green; clippy `-D warnings` clean; soos-invariants `matrix_citations walkthrough adr` 52 passed.

**VERDICT: APPROVED**
