# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/release-notes`
- **Base (merge-base)**: `0690a32`
- **Reviewed-Diff-Fingerprint**: `74e0d8768f695b9f4b849218a42e0654aa41775dcc48c66ddec28a0c77d6b701`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/298_release_notes_and_changelog.md`, `CHANGELOG.md`, `Docs/RELEASING.md`, `scripts/release_notes.sh`, `scripts/release_notes_subjects.tsv`, `tests/invariants/src/lib.rs`, `tests/invariants/src/release_notes_contract.rs`

## 1. Executive Summary
Adds a git-only release notes generator, its English subject replacement table, the first
`CHANGELOG.md`, documentation, matrix rows RLW2-RLW4 and 9 invariant tests (all pass). No production
Rust code, no PAM/IPC path touched. No CRITICAL or MAJOR finding; three MINOR robustness notes.

## 2. Test Changes (mechanical listing)
- Test files touched: `tests/invariants/src/release_notes_contract.rs` (new), `tests/invariants/src/lib.rs` (+4 lines, module registration only).
- Removed or changed assertions: none (the patch removes only the three matrix `Pending` rows, which are replaced by `Verified` rows).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests`: none.

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: `!` breaking, `BREAKING CHANGE` and `BREAKING-CHANGE` footers, indented footer, non-conventional subject
with footer, capitalised type, two `(#N)` suffixes (greedy match keeps the last), empty groups, empty range,
non-ancestor FROM-REF, `ROOT` suggestion, FROM-REF given as a SHA, missing Cargo.toml. 0.x/1.x bump rules match
the header and the ADR. Regenerated `CHANGELOG.md` with `--date Unreleased ROOT origin/main`: byte-identical to
the committed body. PASS.
### PAM Concurrency & Deadlines
Not applicable (no PAM code). PASS.
### Panic Safety & Fail-Closed
Shell: `set -euo pipefail`; unknown ref, bad version/date and malformed table fail with exit 1; usage exit 2.
All expansions are quoted, subjects are only printed through `printf '%s\n'` (never evaluated); the hostile
subject test proves backticks, `$()` and `%s` stay inert. PASS (see MINOR 1 and 2).
### Test Integrity & Anti-Weakening
Expected output is pinned byte for byte; the tests would fail against a wrong grouping, wrong bump or wrong
ordering. PASS.
### Memory, Bounds & Secrets
No secrets, no network, no writes outside `target/` scratch dirs. PASS.
### Supply Chain & Automation
No `Cargo.*`, workflow or hook change; the script runs no `curl`, `gh`, `git push/tag/fetch`, enforced by a test. PASS.
### English-Only Policy
Non-ASCII added characters are only em dashes (`CHANGELOG.md:66,69,70,247,261`, `scripts/release_notes.sh:3`,
`Docs/RELEASING.md:44,45,98`, walkthrough title), which are typography, not non-English text. Full read of
`CHANGELOG.md`: all six French squash subjects (bb1b79a, 45fb12c, 6a191e9, a5bad02, df38036, 83aaaa1) are
replaced by English subjects from the table; no French word remains. French words appear only inside the test
fixture that proves the replacement (`release_notes_contract.rs:418,443,476-482`), which is a needed test input.
PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `scripts/release_notes.sh:127,148` — failures of the process-substituted `git log` are not seen by `set -e`; they surface only as "no commit in the range" (line 130) or silently as no breaking footer (line 148). Acceptable today (refs are validated at 109-116); consider `commits=$(git log ...)` to propagate failures.
- **[MINOR]** `scripts/release_notes.sh:138` — a CRLF-edited `release_notes_subjects.tsv` would leave a trailing `\r` in the replacement subject. Strip it or reject it.
- **[SUGGESTION]** `tests/invariants/src/release_notes_contract.rs:475-482` — the French-word guard lists 7 words; a future non-English subject would pass it. The tsv SHA list (461-468) is the real contract; consider a generic check that every `CHANGELOG.md` line is ASCII except em dashes.

## 5. Final Verdict
**VERDICT: APPROVED**
