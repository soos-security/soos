# Walkthrough 513 — A second independent candid review for security-sensitive diffs

- **Date**: 2026-12-28
- **Issue**: none (owner request) — **Branch**: `chore/second-candid-review`
- **ADR**: 2026-12-28 "Second Independent Candid Review for Security-Sensitive Diffs"
- **Matrix criteria**: QFX6, QFX7 (new)

## 1. Problem

Layer 2 of the candid gate asks for one AI review of the exact diff. The audit of 2026-12-24 confirmed 278
findings in code that is on `main`, 37 of them medium. In the core of the authentication, a missed defect is
expensive.

## 2. Design

- `scripts/candid_subagent.sh` holds the list `SENSITIVE_PATHS`. When the diff touches one of them, the
  report must also carry `Second-Review-Fingerprint` (equal to the current fingerprint) and
  `SECOND_VERDICT: APPROVED`. A git error while checking the paths counts as sensitive.
- `SECOND_VERDICT: CHANGES_REQUESTED` blocks any diff, even one that needed a single review.
- For both readers, a verdict line written as a list item counts, an approval followed by other text (an
  unedited template line) does not, and two different fingerprints under one label fail.
- `--prepare` prints whether the second review is required, lists a moved file under both paths, and
  replaces the patch file in one step, because two readers may run it at the same time.
- The second section lives in the same `AI/candid_review_report.md`, which the fingerprint already
  excludes, so no exclusion, hook or CI step changes. The second reader writes to
  `target/candid_second_review.md` (not versioned) and never opens the first report; the orchestrator
  appends it.

## 3. Scope and cost

The list is the core of the authentication and the gate itself. On the 100 merges before this change, 32
would have needed a second review; 16 of the 37 medium audit findings are in these paths. The owner chose it
over a wider list (installers, packaging, `crates/remote`, command-line tools) of about twice the cost.

## 4. Tests

Eight new tests in `tests/invariants/src/artifact_freshness_contract.rs` run the real script in a scratch
repository or check the list and the documentation. They failed before the script change. No existing test
was edited.

## 5. Limits

- The gate cannot prove that the two readers were independent, and both may run the same model.
- The audit shows that defects get past one review, not that a second reader would have found them.
- QFX7 fails until a new crate is classified. Any other new path is up to its author and its reviewer.
