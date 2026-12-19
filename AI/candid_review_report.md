# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `test/crate-size-guard`
- **Base (merge-base)**: `886c92c4`
- **Reviewed-Diff-Fingerprint**: `88966c2ed19defc59462a3a927af36e6b6528951117c3333567077981efd33f9`
- **Audited Files**: `AGENTS.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/458_crate_size_guard.md`, `tests/invariants/src/build_loop_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary
The change turns the crate-granularity split threshold (20,000 lines of Rust in a crate's `src/`)
into a build check: invariant BL7 scans every `crates/*/src`, counts newline bytes of every `*.rs`
file recursively without following symbolic links, and fails naming each crate over the limit.
A planted-tree test checks the counter and a third test ties the constant to the `AGENTS.md`
wording. No production code changes. No CRITICAL or MAJOR finding. This is the second review: the
two MINOR items of the first review (fingerprint `095921d8…`) are fixed, see section 4.

## 2. Test Changes
- `tests/invariants/src/lib.rs`: doc comment only, `rows BL1-BL6` -> `rows BL1-BL7`.
- `tests/invariants/src/build_loop_contract.rs`: module doc `BL1-BL6` -> `BL1-BL7`; three new
  tests added. Mechanical greps: no removed or changed assertion, no `#[ignore]`, `should_panic`,
  tolerance or epsilon added, no inline `mod tests` touched. No existing contract weakened.

## 3. Deep Reasoning Audit
### Logic & Architecture
- `wc -l` semantics: counting `\n` bytes equals `wc -l` (a last line without newline is not
  counted by either). Cross-checked with `find crates/<c>/src -name '*.rs' | xargs cat | wc -l`:
  remote 17,415, daemon 17,388, gui 17,037, admin-cli 14,077, identical to the walkthrough figures.
  `find` does not follow links by default, matching the symlink-skipping counter. PASS.
- Vacuous pass: guarded by `sizes.len() >= 30` (49 crates today) and `remote > 10_000`; a wrong
  root fails. `read_dir` errors panic instead of returning 0. PASS.
- Coverage: all 49 entries under `crates/` have a `src/` directory; no symbolic link in
  `crates/` at depth 1-2; future `macos-*` crates are counted, which is correct since the rule
  applies to them. Test-only members under `tests/` are excluded, as the rule states. PASS.
- Threshold comparison is `> 20_000`, consistent with "passes about 20,000". PASS.
- Mutation evidence (author: limit 17,000 fails naming daemon/remote/gui) is consistent with the
  measured figures above. PASS.
### PAM Concurrency & Deadlines
- No PAM code touched. N/A.
### Panic Safety & Fail-Closed
- Panics only in test code, where they are the failure signal. PASS.
### Test Integrity & Anti-Weakening
- Planted tree: 3 + 2 lines counted, `.md` (4 lines) and `link.rs` symlink (3 lines) excluded;
  a counter that followed links or ignored the extension would give 8 or 12, so the test can fail
  against plausible wrong implementations. Temp dir name is `soos-bl7-<pid>`: unique per process
  (nextest runs one process per test; `cargo test` has only this one test using the name), stale
  leftovers are removed first, cleanup happens before the assert. A leftover dir on an
  `unwrap` panic mid-setup is acceptable for test code. PASS.
- `cargo test -p soos-invariants --lib -- bl`: 135 passed, 0 failed (shared target, under the
  build lock).
### Memory, Bounds & Secrets
- Each file is read whole into memory in a test; source files are small. No secrets. PASS.
### Supply Chain & Automation
- No manifest, CI or script change. N/A.
### English-Only Policy
- All added text is English. PASS.
- No duplicate ADR title (amendment appended to the existing 2026-12-02 entry); matrix ID BL7
  appears once; walkthrough number 458 is unique.

## 4. Detailed Findings & Action Items
- Resolved: `AGENTS.md:164` now says the splits "were tracked in GitHub #671 (closed once BL7
  enforced the threshold)". No invariant pins the old wording (checked by grep of
  `tests/invariants/src`).
- Resolved: `AI/DECISIONS.md:187` header and `tests/invariants/src/lib.rs:4452` doc comment now
  say BL1–BL7 / BL1-BL7.
- **[SUGGESTION]** `tests/invariants/src/build_loop_contract.rs` — the temp tree could be cleaned
  by a drop guard so a setup panic leaves nothing behind; not taken by the author, not required.
- Delta since the first review (`git diff ac812db3 1cb8cdd7`): only these three one-line text
  changes; the BL7 test code is byte-identical to the reviewed version.

## 5. Final Verdict
**VERDICT: APPROVED**
