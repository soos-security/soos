# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `chore/macos-monorepo`
- **Base (merge-base)**: `0cd12be`
- **Reviewed-Diff-Fingerprint**: `1eb114c585ad2b9bcddb001230b6b9d2477b4eb8472676409cda5ba27bd37551`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/272_macos_port_same_repository.md`, `Docs/FRAME_CRATE.md`, `Docs/MACOS_PORT.md`,
  `Docs/README.md`, `Docs/VISION_CRATE.md`, `crates/frame/src/lib.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/portable_crates_contract.rs`

## 1. Executive Summary

The change records the owner decision of 2026-12-01 (GitHub #360) to drop the separate
`soos-macos` repository and host the future macOS port in isolated `crates/macos-*` crates. It
adds ADR "[2026-12-01] macOS Port in This Repository", a supersession note on the 2026-10-13 ADR,
AGENTS.md platform rules, a rewritten `Docs/MACOS_PORT.md`, walkthrough 272, matrix rows MSR1–MSR4
and four new invariant tests. No production code changes (only a module doc comment in
`crates/frame/src/lib.rs`). No existing assertion was touched. `cargo test -p soos-invariants`:
928 passed, 0 failed. The isolation checker is correct for its stated rules and is proven able to
fail (MSR3); it passes vacuously today (no macOS crate exists), which the matrix row states
explicitly. A few coverage gaps of the checker are recorded as MINOR for the PR that adds the
first macOS crate.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `tests/invariants/src/lib.rs`, `tests/invariants/src/portable_crates_contract.rs`.
- Removed/changed assertion lines (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: **none**.

Changed non-test lines in test files: the module doc comment of `portable_crates_contract.rs`
(line 1), the doc comment of `PORTABLE_CRATES` (the constant's contents are unchanged) and the
doc comment of `mod portable_crates_contract` in `lib.rs`. All are wording only. Appended: helper
`package_name`, checker `macos_isolation_violations`, and tests MSR1–MSR4.

## 3. Deep Reasoning Audit

### Logic & Architecture

- ADR vs AGENTS.md vs `Docs/MACOS_PORT.md`: layout (`crates/macos-*`, `soos-macos-*`), gating
  (`[target.'cfg(target_os = "macos")'.*dependencies]`, `#![cfg(target_os = "macos")]`, stub
  `main`), the allowed exceptions (`tokio`, `tokio-macros`, `soos-test-fixtures`), the CI scope and
  the superseded/in-force items of the 2026-10-13 ADR are stated identically. Linux immutable
  decisions are explicitly unchanged. PASS.
- Tried: a macOS crate with `[dependencies]` → flagged; with `[target.'cfg(unix)'.dependencies]` →
  flagged (prefix mismatch); with `soos-pam` in a gated table → flagged via
  `manifest_dependency_keys`; a Linux crate depending by key or `../macos-` path → flagged; package
  not `soos-macos-*` → flagged. MSR3 asserts exactly six violations and none for the compliant
  crate, so a checker that over- or under-reports would fail. PASS.
- Tried to make MSR2 pass misleadingly: see MINOR findings 1–4 (dotted dependency tables,
  out-of-prefix crates, workspace members outside `crates/`, transitive/unlisted Linux crates).
  None is exploitable today because no macOS crate exists. MINOR.

### PAM Concurrency & Deadlines

No PAM code touched. The ADR keeps the Linux Tokio-free PAM rule unchanged; the macOS OpenPAM
module's runtime choice is deferred to a later ADR while the checker allows `tokio` in macOS
crates (SUGGESTION 5). PASS.

### Panic Safety & Fail-Closed

No production code. ADR and docs restate fail-closed (`PAM_IGNORE`, never grant on
error/panic/timeout) for both platforms. `unwrap` usage is confined to test code. PASS.

### Test Integrity & Anti-Weakening

No assertion removed or modified; `PORTABLE_CRATES` and `FORBIDDEN_PORTABLE_DEPENDENCIES`
unchanged; MSR3 is a hermetic negative proof; MSR4 asserts stale wording is absent from the
listed files. Full suite green (928/928). PASS.

### Memory, Bounds & Secrets

No runtime code; MSR3 writes only synthetic manifests to a per-PID temp directory and removes it.
No host-specific or secret material in docs. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, workflow or script change. Note: `deny.toml` has `[graph]
all-features = true` and no target filter, so future macOS-target dependencies will be checked by
`cargo-deny` too; the ADR phrase "every Linux gate ... unchanged" is accurate for verdicts today
but `cargo-deny` will see the new graph (SUGGESTION 6). PASS.

### English-Only Policy

All added text (docs, ADR, walkthrough, comments, test messages) is English; no non-ASCII French
characters found. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `tests/invariants/src/portable_crates_contract.rs:1064` (and the shared helper at
   `:292`) — a dependency table is recognised only when its header ends with `dependencies`. Dotted
   per-dependency tables such as `[dependencies.v4l]` or `[target.'cfg(unix)'.dependencies.v4l]`
   escape both the ungated-table check and the key collection, so an ungated or Linux-only
   dependency declared that way passes MSR2. Fix when the first macOS crate lands: treat any header
   whose path contains a `dependencies` segment as a dependency table and take the key from the
   header, plus a MSR3 witness.
2. **[MINOR]** `tests/invariants/src/portable_crates_contract.rs:1050` — the macOS rules apply only
   to directories prefixed `macos-`. A package named `soos-macos-*` (or a macOS-only crate) in a
   differently named directory escapes every check. Suggest flagging any `soos-macos-*` package
   outside `crates/macos-*`.
3. **[MINOR]** `tests/invariants/src/portable_crates_contract.rs:1038` — "no other crate depends on
   a macOS crate" is checked only under `crates/`; workspace members `tests/invariants` and
   `tests/fixtures` (root `Cargo.toml:22-23`) and the root `[workspace.dependencies]` are not
   scanned, and a renamed dependency (`alias = { package = "soos-macos-x", ... }` without a
   `../macos-` path) escapes `:1103`. The ADR (item 3) says "no crate outside `crates/macos-*`".
4. **[MINOR]** `tests/invariants/src/portable_crates_contract.rs:1087` — the Linux-only check is
   direct-key only against `FORBIDDEN_PORTABLE_DEPENDENCIES`, which does not list the Linux-only
   `soos-lockstatus`/`soos-lock-widget`; binaries under `src/bin/` or a custom `[lib] path` are not
   checked for the cfg/stub rules. When the first macOS crate exists, add a `cargo tree --target
   aarch64-apple-darwin` guard like MAC1.
5. **[SUGGESTION]** `tests/invariants/src/portable_crates_contract.rs:1012` — `tokio` is allowed in
   every macOS crate, including the planned `macos-pam-openpam`. The future macOS ADR should
   decide explicitly whether the OpenPAM module stays runtime-free like `pam_soos.so` on Linux.
6. **[SUGGESTION]** `AI/DECISIONS.md:163` — "every Linux gate (... `cargo-deny` ...) are unchanged":
   `cargo-deny` evaluates all targets, so macOS-only dependencies will enter its graph; worth one
   clause in the ADR. Also minor grammar ("every Linux gate ... are").

## 5. Final Verdict

No CRITICAL or MAJOR finding. Findings 1–4 are latent gaps of a guard that currently has nothing
to guard and should be closed in the PR that adds the first `crates/macos-*` crate.

**VERDICT: APPROVED**
