# Walkthrough 272 — macOS Port in This Repository

- **Date**: 2026-12-01
- **Issue**: GitHub #360 (macOS port epic); no backlog id — **Branch**: `chore/macos-monorepo`
- **Matrix criteria**: MSR1–MSR4 (new); MAC1–MAC9 unchanged
- **ADR**: "[2026-12-01] macOS Port in This Repository" (supersedes items (1), (3) and the
  repository parts of (7) and (8) of "[2026-10-13] macOS Port in a Separate Repository")

## 1. Context & Objectives

The 2026-10-13 ADR planned the macOS port in a separate private repository, `soos-macos`, that
would consume the portable crates through git dependencies pinned to `shared-v*` tags. The
repository was never created (owner note of 2026-10-21: no Mac to test on), so no macOS code
exists anywhere.

On 2026-12-01 the owner dropped the separate repository: a tag-pinned consumer always lags behind
`main`, and every shared-crate fix would need a tag and a pin bump in a second repository. The
macOS code will live in this repository instead, in isolated crates, and the Linux build must not
change.

## 2. Decision Summary

- macOS-only crates go under `crates/macos-*`, packages `soos-macos-*`, as normal workspace members.
- On Linux they compile to nothing: every dependency table is behind `cfg(target_os = "macos")`,
  `src/lib.rs` carries `#![cfg(target_os = "macos")]`, a binary keeps a non-macOS stub `main`.
- They never depend on a Linux-only crate, and no Linux or portable crate depends on them.
- The Linux immutable decisions of `AGENTS.md` are unchanged; macOS architecture gets its own later ADRs.
- No `shared-v` tag is created. The non-required macOS CI job keeps its scope until the first macOS crate lands.

## 3. Tests First (Red)

Four new contract tests in `tests/invariants/src/portable_crates_contract.rs`:

| Row | Test | Red reason before the docs change |
|---|---|---|
| MSR1 | `test_msr_adr_records_the_same_repository_decision` | ADR missing |
| MSR2 | `test_msr_macos_crates_are_isolated_from_the_linux_build` | green (no macOS crate yet); guards future crates |
| MSR3 | `test_msr_isolation_check_detects_every_violation_kind` | green: hermetic proof that the check fails on each violation kind |
| MSR4 | `test_msr_docs_describe_the_port_in_this_repository` | `AGENTS.md` and docs still pointed to `soos-macos` |

The checker `macos_isolation_violations` reads every workspace member (the `crates/*`
directories and the explicit `members`, so `tests/invariants` and `tests/fixtures` too) and the
root `[workspace.dependencies]`. It parses `key = ...` entries, `[...dependencies.key]`
sub-tables and `package =` renames, honours a custom `[lib] path` and checks every
`src/bin/*.rs`. Forbidden for macOS crates: `FORBIDDEN_PORTABLE_DEPENDENCIES` minus `tokio`,
`tokio-macros` and the dev-only `soos-test-fixtures` (macOS design choices), plus
`soos-lockstatus` and `soos-lock-widget`.

The first candid review (APPROVED) found four minor gaps in a first, narrower checker
(sub-table form, stray package directories, `tests/` members, root workspace dependencies,
renames, `src/bin/`, custom `[lib] path`, the two lock-screen crates), an `AGENTS`-level
question on `tokio` in the OpenPAM module, and an over-broad "`cargo-deny` unchanged" claim. All
were fixed in this branch; the ADR now says `cargo-deny` sees the macOS-only dependencies and
that the OpenPAM module is expected to stay runtime-free.

## 4. Changes

- `AI/DECISIONS.md`: new ADR; supersession note appended to the 2026-10-13 ADR (its text and
  the MAC1 needles are kept, so MAC1 still passes unchanged).
- `AGENTS.md`: mission line, a new "Platforms" immutable rule, `crates/macos-*` in the tree.
- `Docs/MACOS_PORT.md`: retitled; §6 replaces the tag scheme with the isolation rules; §7 shows
  the layout inside this repository; owner checklist and deferred items updated. Every MAC6 needle
  is kept.
- Pointer updates: `AI/ARCHITECTURE.md`, `Docs/README.md`, `Docs/FRAME_CRATE.md`,
  `Docs/VISION_CRATE.md`, `crates/frame/src/lib.rs` (doc comment), `tests/invariants/src/lib.rs`
  (module doc), `.agents/skills/dev-workflow/references/project-facts.md`.
- `AI/VERIFICATION_MATRIX.md`: rows MSR1–MSR4.

No existing test was modified, weakened or deleted (only module doc comments of the contract file).
No production code changes; no dependency change.

## 5. Verification

- `cargo test -p soos-invariants` green, including MAC1–MAC6 and MSR1–MSR4.
- `cargo fmt --check`, `cargo clippy -p soos-invariants --all-targets -- -D warnings` green.

## 6. Remaining

- A Mac (Apple Silicon) is still needed before any `crates/macos-*` crate is written.
- The first macOS crate PR extends the `portable-macos` CI job to the `soos-macos-*` crates.
