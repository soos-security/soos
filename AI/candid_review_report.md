# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `chore/macos-monorepo`
- **Base (merge-base)**: `0cd12be`
- **Reviewed-Diff-Fingerprint**: `af807f078759bef18db70bd5d919b370fd5c412785c2981968dba73931dd4d5e`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/272_macos_port_same_repository.md`, `Docs/FRAME_CRATE.md`, `Docs/MACOS_PORT.md`,
  `Docs/README.md`, `Docs/VISION_CRATE.md`, `crates/frame/src/lib.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/portable_crates_contract.rs`

## 1. Executive Summary

Second review round of the full diff against the merge-base (commits a8b11d5 and d3f591c). The
change records the owner decision of 2026-12-01 (GitHub #360) to host the macOS port in isolated
`crates/macos-*` crates of this repository instead of a separate `soos-macos` repository: ADR
"[2026-12-01] macOS Port in This Repository" with a supersession note on the 2026-10-13 ADR,
AGENTS.md platform rules, `Docs/MACOS_PORT.md`, walkthrough 272, matrix rows MSR1–MSR4 and four
invariant tests. No production code changes (one module doc comment in `crates/frame/src/lib.rs`).

All six findings of round 1 are addressed: the checker now parses `[...dependencies.key]`
sub-tables and `package =` renames, scans every workspace member (`crates/*` plus explicit root
members, so `tests/invariants` and `tests/fixtures`) and the root `[workspace.dependencies]`,
rejects stray `soos-macos-*` packages, honours `[lib] path` and `src/bin/*.rs`, and forbids
`soos-lockstatus`/`soos-lock-widget`. The ADR now states that `cargo-deny` sees the macOS-only
dependencies and that the OpenPAM module is expected to stay runtime-free.
`cargo test -p soos-invariants`: 928 passed, 0 failed (re-run by the reviewer).

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `tests/invariants/src/lib.rs`, `tests/invariants/src/portable_crates_contract.rs`.
- Removed/changed assertion lines (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: **none**.
- Only two pre-existing lines of `portable_crates_contract.rs` are removed, both doc comments (the
  module doc and the `PORTABLE_CRATES` doc); the constant itself, `FORBIDDEN_PORTABLE_DEPENDENCIES`
  and the shared helper `manifest_dependency_keys` are unchanged. In `lib.rs` only the doc comment
  of `mod portable_crates_contract` changed. The new MSR code uses its own parser
  (`dependency_entries`) and does not alter any MAC1–MAC9 test.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Documents: the ADR, AGENTS.md "Platforms" rule, `Docs/MACOS_PORT.md` §6.1, matrix MSR2/MSR3 and
  walkthrough 272 state the same rules (layout, gating, library root and binaries, forbidden list
  with the `tokio`/`tokio-macros`/`soos-test-fixtures` exceptions and the two lock-screen crates,
  no declaration of a macOS crate by any other member or by the root workspace dependencies,
  `cargo-deny` sees macOS deps). The superseded and still-in-force items of the 2026-10-13 ADR
  match on both sides. PASS.
- Checker scenarios tried: ungated `[dependencies]`; `[target.'cfg(unix)'.dependencies]`;
  sub-table `[target.'cfg(target_os = "macos")'.dependencies.v4l]`; rename to
  `soos-lockstatus` in a gated dev table; custom `[lib] path`; `src/bin/cli.rs` without a stub;
  stray `soos-macos-*` package in `crates/stray`; a `crates/` member by key and path; a `tests/`
  member by `[dev-dependencies.renamed] package = ...`; a root `[workspace.dependencies]` rename.
  All detected; MSR3 asserts exactly these 11 messages, an exact count, and nothing for the
  compliant crate (which itself uses a `src/bin/` stub, `tokio` and a workspace dependency, so
  false positives on the allowed shapes would also fail). PASS.
- Vacuity: MSR2 holds trivially today because no macOS crate exists; the matrix row says so and
  MSR3 proves the checker can fail. Not misleading. PASS.
- Residual gaps: see MINOR 1 and SUGGESTIONS 2–3.

### PAM Concurrency & Deadlines

No PAM code touched; Linux Tokio-free rule unchanged; the ADR now records that the OpenPAM module
is expected to stay runtime-free (enforcement deferred to its own ADR). PASS.

### Panic Safety & Fail-Closed

No production code; fail-closed (`PAM_IGNORE`, never grant on error/panic/timeout) restated for
both platforms. `unwrap` only in test code. PASS.

### Test Integrity & Anti-Weakening

No assertion removed or weakened; new tests have exact expectations; suite green. PASS.

### Memory, Bounds & Secrets

No runtime code; MSR3 uses a per-PID temp directory removed after the run; no secret or
host-specific material in the docs. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, workflow or script change. The ADR correctly notes that `deny.toml`
(`[graph] all-features = true`, no target filter) will evaluate future macOS-only dependencies.
PASS.

### English-Only Policy

All added text is English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `tests/invariants/src/portable_crates_contract.rs:1030` and `:1250` — `[[bin]]`
   tables are skipped, so a binary declared with a custom `path` (or a multi-file binary at
   `src/bin/<name>/main.rs`, which `read_dir` + `is_file` skips) is not checked for the non-macOS
   stub `main`. On Linux such a binary would fail to compile rather than silently pass, so the
   Linux build is still protected by CI; close it when the first macOS binary lands.
2. **[SUGGESTION]** `tests/invariants/src/portable_crates_contract.rs:1044` — `package_rename`
   takes the first `package` substring, so in an inline table where an earlier value contains it
   (e.g. `registry = "packages"` before `package = "soos-macos-x"`) the rename is missed. A path
   rename is still caught by the `/macos-` check; only a registry/version rename escapes, which is
   contrived for unpublished crates. Matching the `package` key at a key boundary would close it.
3. **[SUGGESTION]** `tests/invariants/src/portable_crates_contract.rs:1267` — forbidding every
   `soos-macos-*` entry in the root `[workspace.dependencies]` means macOS crates must depend on
   each other through relative `path` dependencies, never `workspace = true`. That is a sound
   choice, but `Docs/MACOS_PORT.md` §6.1 could state it explicitly so the first multi-crate PR does
   not trip over MSR2.

## 5. Final Verdict

No CRITICAL or MAJOR finding. The round-1 findings are fixed and proven by MSR3; the remaining
items are latent and optional for a guard that currently protects an empty set.

**VERDICT: APPROVED**
