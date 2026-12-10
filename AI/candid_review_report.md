# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/reason-class-oracle`
- **Base (merge-base)**: `0e0c2c6`
- **Reviewed-Diff-Fingerprint**: `915b4873ff01c7ddd9cd41ee708e160a2e28634d464b225f71f897b962cae083`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/302_reason_disclosure.md, Docs/IPC_PROTOCOL.md, crates/daemon/src/dispatcher.rs, crates/daemon/tests/{daemon_followups_tests,lock_state_dispatcher_tests,pad_evidence_tests,pipeline_integration_tests,reason_disclosure_tests}.rs, crates/protocol/src/types.rs

## 1. Executive Summary
GitHub #573 (PROT-01): the daemon sent the detailed `ReasonClass` to every same-UID peer, a PAD-versus-match oracle.
The change adds `ReasonDisclosure` (`RootOnly` default, `AllPeers` test hook) and `disclosed_reason`, applied in the
single `build_response` choke point with the kernel `SO_PEERCRED` UID; `PadFailed` becomes `ScoreBelowThreshold` for
non-root peers. The merge of origin/main was re-verified: the DECISIONS and matrix diffs against main only add this
branch's ADR line and the RDS1-RDS3 block (no removed line). No finding after a real search.

## 2. Test Changes (mechanical listing)
- Test files touched: daemon_followups_tests, lock_state_dispatcher_tests, pad_evidence_tests, pipeline_integration_tests
  (modified), reason_disclosure_tests (new).
- Removed/changed assertions: none. The four modified fixtures only add `.with_reason_disclosure(ReasonDisclosure::AllPeers)`
  (setup) plus import and re-indentation; no `assert*`, `#[test]`, name or expected value changed. Justified by the
  owner-approved ADR item 3.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. The new end-to-end test returns early when run as
  uid 0 (the production-default scenario needs a non-root peer); acceptable, covered by the unit tests in that case.

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: a response path bypassing `build_response` (only `stamp_response` caller in daemon src is `build_response`);
a path passing a wrong UID (all call sites use the kernel peer UID, not `uid_hint`); a root peer losing detail; other
reasons altered. PASS. The `disclosed_reason` call is evaluated twice in `build_response` (harmless, pure).
### PAM Concurrency & Deadlines
No change in `crates/pam`. PASS.
### Panic Safety & Fail-Closed
No unwrap/expect/indexing added; the mapping only downgrades a diagnostic and never alters the verdict (`Deny` stays
`Deny`). The default is the restrictive policy; `AllPeers` is reachable only from a test hook, no config key. PASS.
### Test Integrity & Anti-Weakening
Tried a plausible wrong implementation (hardcoded identity mapping, mapping root too, mapping all reasons): the
exhaustive 14-variant loop in RDS1/RDS2 and the end-to-end test fail on each. PASS.
### Memory, Bounds & Secrets
Detailed reason goes to a debug log line with the UID only; no frame, embedding or credential. PASS.
### Supply Chain & Automation
No Cargo, CI or script change; main's `deny(unsafe_code)` is untouched by the diff. PASS.
### English-Only Policy
Code, comments, docs, ADR, walkthrough in English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs` (`build_response`) — compute `disclosed_reason` once and compare,
  instead of calling it twice.
- **[SUGGESTION]** `crates/daemon/tests/pipeline_integration_tests.rs` (`test_573_*`) — the spoof reply is asserted
  equal to the documented non-match reason, not compared with a real non-match reply; acceptable.

Gate evidence (run by the reviewer): 5 daemon suites green (16, 15, 6, 17, 3 passed); `clippy -p soos-daemon --lib
--bins -D warnings` clean; `soos-invariants` filters `daemon_unsafe matrix_citations walkthrough adr` 57 passed.

## 5. Final Verdict
**VERDICT: APPROVED**
