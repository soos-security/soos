# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/release-notes`
- **Base (merge-base)**: `0690a32`
- **Reviewed-Diff-Fingerprint**: `6edcc3e2cf1190bcb9a91042bd520c82eeee6570873f4be634f69b2f0a775937`
- **Audited Files**: `scripts/release_notes.sh`, `CHANGELOG.md`, `Docs/RELEASING.md`, `AI/VERIFICATION_MATRIX.md`, `tests/invariants/src/lib.rs`, `tests/invariants/src/release_notes_contract.rs`, `AI/walkthroughs/298_release_notes_and_changelog.md`

## 1. Executive Summary

Fresh review of the raw diff (the earlier report was stale). The script parses Conventional Commit
subjects safely (no `eval`, quoted expansions, `printf '%s'`), computes SemVer correctly, is
deterministic (`LC_ALL=C`, `TZ=UTC`, first-parent, committer date) and fails cleanly on bad refs,
ranges, values and a missing workspace version. `CHANGELOG.md` was regenerated with
`--date Unreleased ROOT origin/main` and its 0.1.0 section is byte-identical to the script output.
`cargo test -p soos-invariants release_notes`: 8 passed. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/release_notes_contract.rs` (new), `tests/invariants/src/lib.rs` (one `mod` line).
- Removed or changed assertions: none (the grep on `^-` lines finds only Markdown rows). No `#[ignore]`, `should_panic`, tolerance or epsilon added.
- Matrix rows RLW2-RLW4 move from Pending to Verified with real test names that exist.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Hostile subject with backticks, `$()`, quotes, `%s`, backslash, double `(#N)`: output inert, only the last `(#N)` linked. PASS.
- Squash subject with `!`, footer-only breaking, non-conventional subject plus footer, indented footer, capitalised type: PASS (tests pin them).
- SemVer: 0.x and >=1 branches, ROOT uses workspace version, FROM-REF as commit falls back to its Cargo.toml, no leading zeros so no octal arithmetic. PASS.
- Missing `[workspace.package]`: clean `[FAIL]`, exit 1. `--suggest` with `--version` ignores the override as documented. PASS.
- Mid-body "BREAKING CHANGE:" at line start counts as breaking even if not in the footer. Acceptable, see finding 2.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
Not PAM. `set -euo pipefail`; `git show ... || true` inside the pipe avoids SIGPIPE failure; errors from `git log` inside `mapfile` are guarded by prior ref validation. PASS.

### Test Integrity & Anti-Weakening
Tests discriminate most mutations (grouping order, links, dating, errors, hostile input). One gap: finding 1. PASS with MINOR.

### Memory, Bounds & Secrets
No secrets; reads only git. The test pins absence of curl/gh/push/tag/fetch. PASS.

### Supply Chain & Automation
No workflow or dependency change. Script is git-only. PASS.

### English-Only Policy
Code, docs and walkthrough are English. CHANGELOG lines 264 and 266 reproduce two historical French commit subjects verbatim. FINDING (MINOR).

## 4. Detailed Findings & Action Items

1. **[MINOR]** `tests/invariants/src/release_notes_contract.rs:174-175` — the 0.x "breaking -> minor" assertion follows a `feat` that already yields 0.5.0, so an implementation treating a lone breaking change on 0.x as a patch bump would pass. Add a fresh repo with only `fix!:` (expect 0.x+1.0) and, optionally, a lone `feat!` case.
2. **[MINOR]** `scripts/release_notes.sh:127` — the footer grep matches `BREAKING CHANGE: ` at the start of any body line (and a subject starting with it), not only the trailer block. Conservative (over-reports breaking); document it or restrict to the trailer.
3. **[MINOR]** `CHANGELOG.md:264,266` — two French historical subjects enter the repository text. Either translate these lines by hand (and note it) or accept them as quoted history; the policy applies to new deliverables.
4. **[SUGGESTION]** `tests/invariants/src/release_notes_contract.rs:56-72` — scratch repos under `target/` are never removed and the script needs bash >= 4.4 while the test is `cfg(unix)` (macOS ships bash 3.2); skip or locate a newer bash on macOS.
5. **[SUGGESTION]** `tests/invariants/src/release_notes_contract.rs:280-315` — RLW3 only checks headings; it does not detect a stale body. Not blocking: a regeneration check needs full history (shallow CI clones).

## 5. Final Verdict

**VERDICT: APPROVED**
