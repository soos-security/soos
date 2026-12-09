# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/release-notes`
- **Base (merge-base)**: `0690a32`
- **Reviewed-Diff-Fingerprint**: `57b4fdf545ad9d109f7d0ccfa810e5994c4c5c70acdc7b45d6e5429a58e43893`
- **Audited Files**: `scripts/release_notes.sh`, `tests/invariants/src/release_notes_contract.rs`, `tests/invariants/src/lib.rs`, `CHANGELOG.md`, `Docs/RELEASING.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/298_release_notes_and_changelog.md`

## 1. Executive Summary

Adds a git-only release-notes generator, a generated CHANGELOG.md and invariants RLW2-RLW4. No CRITICAL or MAJOR defect found. The 19 tests of `release_notes_contract`, `release_workflow_contract` and `readme_contract` pass. Regenerating the 0.1.0 section with `--date Unreleased ROOT 0690a32` is byte-identical to the committed CHANGELOG section. Three MINOR and two SUGGESTION items remain.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/lib.rs` (+4 lines, registers the module, `cfg(all(test, unix))`) and the new `tests/invariants/src/release_notes_contract.rs`.
- Removed or changed assertions: none (the grep for removed `assert`/`#[test]` lines on the patch is empty). No `#[ignore]`, `should_panic`, tolerance or epsilon added.
- `AI/VERIFICATION_MATRIX.md` flips RLW2-RLW4 from Pending to Verified; each cites tests that exist and pass. No existing criterion is weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Hostile subjects (backticks, `$(touch PWNED)`, quotes, backslash, `%s`/`%H`, markdown link, double `(#7) (#8)`): output is inert, nothing executed, only a trailing `(#N)` becomes a link. PASS.
- Footer detection: `-E --grep='^BREAKING[ -]CHANGE: '` matches only line-start footers. An indented or mid-line mention is not breaking. PASS.
- SemVer: 0.x and >=1 branches verified by the tests; tag `vX.Y.Z` or a sha both resolve (sha falls back to the workspace version). PASS.
- Determinism: `LC_ALL=C`, `TZ=UTC`, first-parent order, date from the TO-REF committer date. PASS.
- `Feat: x` (capital) is "Other" and `wip!: x` is "Breaking" (any lowercase word accepted as a type). Consistent with the documented rule. See finding 3.

### PAM Concurrency & Deadlines
Not applicable (no PAM code touched). PASS.

### Panic Safety & Fail-Closed
`set -euo pipefail`, quoted expansions, `die`/`usage_error` exit codes pinned by `test_rlw2_refuses_bad_input`. Missing `Cargo.toml` is handled badly, see finding 1.

### Test Integrity & Anti-Weakening
The golden-output test pins grouping, order, links, empty-group omission, and the default and `Unreleased` dates. A wrong implementation (wrong group, wrong bump, footer ignored, clock date) would fail. Gaps: finding 2.

### Memory, Bounds & Secrets
No secrets, no network. The static test forbids curl/gh/push/tag/fetch/cargo. PASS.

### Supply Chain & Automation
No workflow or dependency change. PASS.

### English-Only Policy
All new text is English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `scripts/release_notes.sh:111,161,182` — when TO-REF has no `Cargo.toml` (or no `[workspace.package]`), `git show` aborts the `$(...)` under `pipefail`: exit 128 with a raw `fatal:` message, and the intended `die` on line 162 is unreachable. This also happens with an explicit `--version`, because `suggested` is always computed (reproduced with `ROOT main --version 1.0.0`). Fix: `workspace_version() { ... || true; }` so `die` emits exit 1, and skip the suggestion when `--version` is given with a tag FROM-REF.
2. **[MINOR]** `tests/invariants/src/release_notes_contract.rs:107` — no test feeds hostile subjects (quotes, `$()`, backticks, `%`, markdown) although the claim "shell-safe" is relied on. Add one fixture commit with such a subject and assert it is printed verbatim and that no file is created. Also no test pins a sha as FROM-REF with a differing workspace version, nor the `Feat:` capital and `BREAKING CHANGE` in a non-conforming subject.
3. **[MINOR]** `scripts/release_notes.sh:146-157` — a `BREAKING CHANGE:` footer on a commit whose subject is not Conventional (falls in `else`) is silently ignored, so the suggested version is not bumped. Treat footer-breaking commits as breaking in both branches, or document the limit.
4. **[SUGGESTION]** `scripts/release_notes.sh:117,122` — `declare -A` and `"${arr[@]}"` on an empty array under `set -u` fail on bash < 4.4 (macOS 3.2). Acceptable while the script runs only on Linux/CI; note it in the header.
5. **[SUGGESTION]** `scripts/release_notes.sh:112` — the awk match `$0 == "[workspace.package]"` fails on trailing whitespace; use `$1`.

## 5. Final Verdict

**VERDICT: APPROVED**
