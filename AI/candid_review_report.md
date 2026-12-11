# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `chore/build-perf-and-crate-split-rule` (GitHub #669; GitHub #671 spec and rule part)
- **Base (merge-base)**: `898da685`
- **Reviewed-Diff-Fingerprint**: `e99e2cf4b91ca06b30638506880c268f650fa48c3a9056b31df949eaee4ed562`
- **Audited Files**: `.agents/skills/architect-agent/SKILL.md`,
  `.agents/skills/dev-workflow/references/project-facts.md`, `.config/nextest.toml`, `AGENTS.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_build_perf.md`,
  `AI/architect_spec_split_remote_daemon.md`, `AI/walkthroughs/327_build_perf.md`,
  `AI/walkthroughs/328_split_remote_daemon_spec.md`, `Cargo.toml`, `Docs/DEVELOPMENT_WORKFLOW.md`,
  `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`, `tests/invariants/src/build_perf_contract.rs`,
  `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The diff switches `[profile.release]` from fat LTO / one codegen unit to `lto = "thin"` /
`codegen-units = 16`, adds a local-only `[profile.release-fast]`, sets dev and test debug info to
`line-tables-only`, adds a cargo-nextest configuration, and records the accepted ADRs and the
amended crate-granularity rule (`src/` lines only) for the `soos-remote` / `soos-daemon` split,
which is specified but not performed. No production Rust code changes. Every release-profile key
that carries a security property (`panic = "unwind"`, `overflow-checks = true`, `strip =
"symbols"`) is unchanged and now pinned by BP1; `lto` and `codegen-units` are optimization
settings with no hardening scheme (no CFI) depending on them. No test was modified or removed; two
new contract modules are added. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:

- Test files touched: `.config/nextest.toml` (runner configuration, matched by the path filter),
  `tests/invariants/src/build_perf_contract.rs` (new), `tests/invariants/src/crate_split_contract.rs`
  (new), `tests/invariants/src/lib.rs` (two `mod` registrations added, nothing removed).
- Removed or changed assertions (`^-...assert|#[test]|proptest!|should_panic`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`): **none**. The three `tolerance`
  hits are comments: two in `.config/nextest.toml` / the walkthrough explaining the VPAD-01 40 ms
  tolerance, one in BP4. The tolerance value of `denial_timing_oracle_tests` is not touched; nextest
  only runs that binary alone (`threads-required = "num-test-threads"`), and CI still runs
  `cargo test`, so no assertion is relaxed.
- Inline `mod tests` changes: **none**.
- Compatibility with existing contracts: `build_loop_contract` (BL rows) still finds "20,000 lines"
  in `AGENTS.md` and the architect checklist after the rule rewording; no other invariant pins
  `lto = true` or `codegen-units = 1` (grep over `tests/`, `scripts/`, `crates/`).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: a later edit sets `lto = "fat"` or adds `debug-assertions = false` to the release
  profile. BP1 requires exactly the six reviewed settings, each once, so any extra or changed key
  fails. PASS.
- Tried: `release-fast` quietly overriding `panic = "abort"` or `package."*".overflow-checks = false`.
  BP2 refuses `panic`, `overflow-checks`, `debug*`, `strip` and dotted `package` keys in the
  profile, and the security flags in every `[profile.release.*]` / `[profile.release-fast.*]`
  sub-table, and a repository `.cargo/config*`. PASS.
- Tried: a build path selecting `release-fast` (`--profile`, `--config profile.*`,
  `CARGO_PROFILE_RELEASE_PANIC`, `RUSTFLAGS=-C panic=abort`, Nix `buildType`). BP8 scans the
  install/packaging scripts and manifests plus every Docker, distro, Nix and workflow file found by
  directory listing, joins shell continuations, and refuses each case; a non-vacuity check requires
  `--release` in the three install scripts. PASS.
- nextest: the serial selectors match the binaries that `ci.yml` lines 272-273 run with
  `--test-threads=1` (`soos-vision/bench_tests`, `soos-camera-v4l/shutdown_tests`, both exist), and
  BP4 derives the list from `ci.yml` rather than hard-coding it. PASS.
- The split part only records Accepted ADRs, the spec, matrix rows SPL1-SPL19 (most Pending, as
  expected for a spec-only change) and the amended rule; SPL18/SPL19 contracts pin it. No scope
  creep into code. PASS.

### PAM Concurrency & Deadlines
- No change under `crates/pam` or any runtime path. `panic = "unwind"` is preserved, so
  `catch_unwind` in `pam_soos.so` stays effective; Docker case T10 remains the artifact-level proof
  and is cited by the ADR. PASS.

### Panic Safety & Fail-Closed
- Release profile still `panic = "unwind"`, `overflow-checks = true`; thin LTO does not alter
  unwinding semantics. No production code changed, so no new `unwrap`/`expect` path. The test-only
  `#![allow(clippy::unwrap_used, ...)]` in the two invariant modules matches the existing
  convention of `tests/invariants`. PASS.

### Test Integrity & Anti-Weakening
- Zero existing tests modified (section 2). New contracts can fail against plausible wrong
  configurations (extra release key, `release-fast` in a script, missing serial group, Proposed
  ADR status). PASS.

### Memory, Bounds & Secrets
- No runtime code, logging, IPC or file-permission change. `strip = "symbols"` is kept for shipped
  artifacts; `line-tables-only` only affects dev/test builds. PASS.

### Supply Chain & Automation
- No dependency, `Cargo.lock`, `deny.toml`, workflow or hook change. Accelerators (sccache, mold,
  nextest) are documented as developer shell variables only, never in the repository or
  `~/.cargo/config.toml`, with the `setup.sh` / `install.sh --build` boundary stated in
  `AGENTS.md`. PASS.

### English-Only Policy
- All added code, comments, docs, ADRs and walkthroughs are English. PASS.

### Registers (duplicate check)
- `AI/DECISIONS.md`: the three new ADR titles each appear exactly once; the 2026-12-02 "Fast Build
  and Test Loop" ADR is amended in place (one line), not duplicated. `AI/VERIFICATION_MATRIX.md`:
  no duplicated row ID (BP1-BP8, SPL1-SPL19 unique; no duplicated ID anywhere in the matrix) and
  no duplicated component heading. A pre-existing near-duplicate entry "[2026-12-03] Escalating Face
  Back-off and Removal of the PAD Oracles" (lines 188 and 190) already exists on `origin/main` and
  is not introduced by this diff.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/VERIFICATION_MATRIX.md:3805` — the `## Component: build-perf` heading follows the
  SPS10 table row with no blank line. GFM ends the table at the heading, so it renders, but add a
  blank line for consistency with the rest of the matrix.
- **[MINOR]** `AI/DECISIONS.md:211` — the ADR dated 2026-12-02 ("Release Profile: Thin LTO and
  Parallel Codegen") is appended after the 2026-12-10 entries, breaking the chronological order of
  the register. Consider moving it next to the other 2026-12-02 entries.
- **[SUGGESTION]** `AI/DECISIONS.md:188/190` — pre-existing on `origin/main`, out of scope: two
  entries share the title "Escalating Face Back-off and Removal of the PAD Oracles"; worth a
  separate clean-up.
- **[SUGGESTION]** `Docs/DEVELOPMENT_WORKFLOW.md` §11 — the "Narrow to one test target" row still
  uses only `cargo test`; a `cargo nextest run ... -E 'binary(<name>)'` alternative would match the
  updated "Test one crate" row.

## 5. Final Verdict

No CRITICAL or MAJOR finding. No release-profile security flag is weakened, no test is weakened,
and the ADR and matrix registers carry no duplicated entry introduced by this branch.

**VERDICT: APPROVED**
