# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `chore/docs-review-findings`
- **Base (merge-base)**: `4de9e0e`
- **Reviewed-Diff-Fingerprint**: `576e6f0eb4fa1443b2c8cea35c81baac72a34b041fdcca2bea9637b97857de1c`
- **Audited Files**: AI/VERIFICATION_MATRIX.md, AI/walkthroughs/300_docs_review_findings.md, Docs/DISTRIBUTION_DEPLOYMENT.md, Docs/GUI_APPLICATION.md, Docs/NETWORK_LOCK.md, Docs/REMOTE_COMPANION.md, README.md, crates/admin-cli/src/args.rs, packaging/pam/fedora/soos/README, scripts/setup.sh, tests/invariants/src/docs_review_findings_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
The six documentation corrections (#495, #497, #546, #552, #586, #604) are factually sound and match their issues. The merge with origin/main, however, left four stale duplicate release rows in the verification matrix (see finding 1). Everything else of main is intact and lib.rs registers each module exactly once.

## 2. Test Changes (mechanical listing)
- Test files touched: `tests/invariants/src/docs_review_findings_contract.rs` (new, DRF1-DRF6) and `tests/invariants/src/lib.rs` (one `mod` line added).
- Removed or changed assertions in the patch: none. No `#[ignore]`, `should_panic`, tolerance or epsilon added.
- The DRF tests assert wording presence and the absence of the old wording; they fail against the old docs.

## 3. Deep Reasoning Audit
### Logic & Architecture
Scenario: merge resolution dropped or duplicated main content. lib.rs: `docs_review_findings_contract` once, `release_tag_workflow_contract` and `release_notes_contract` once each, no duplicate `mod`. Matrix: main's RLW5-RLW8 rows (verified) are intact at lines 3629-3632, but the patch re-adds an older RLW5-RLW8 block (PR 3 placeholders, Pending) at lines 3634-3637. FINDING.
Doc claims checked: the issue titles match; `Topic` header is set in crates/push-sender/src/lib.rs:321; `packaging/polkit/49-soos-network-lock.rules` exists; the walkthrough number 300 follows 299 with no clash.
### PAM Concurrency & Deadlines
No PAM code touched. PASS.
### Panic Safety & Fail-Closed
Only help text and printed lines changed in args.rs and setup.sh. PASS.
### Test Integrity & Anti-Weakening
No test weakened. `cargo test -p soos-invariants -- docs_review matrix_citations walkthrough release_`: 80 passed, 0 failed. PASS.
### Memory, Bounds & Secrets
N/A (docs). The GUI residual is now stated honestly. PASS.
### Supply Chain & Automation
Only printed `info` lines in setup.sh; no new commands executed. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MAJOR]** `AI/VERIFICATION_MATRIX.md:3634-3637` — merge residue: stale duplicate rows RLW5-RLW8 ("PR 3 of #716", Pending) re-added after main's verified RLW5-RLW8 (lines 3629-3632). The matrix now has duplicate IDs with contradictory status. Delete lines 3633-3637 (the blank line and the four stale rows) so only main's rows remain, then keep the blank line before the `docs-review-findings` heading.

## 5. Final Verdict
**VERDICT: CHANGES_REQUESTED**
