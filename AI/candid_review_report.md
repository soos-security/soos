# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/extract-companion-state`
- **Base (merge-base)**: `c7271b58` (re-review after the rebase onto #781)
- **Reviewed-Diff-Fingerprint**: `b951426cac7b6a2ac76d0b97098c1eb894bca5817ff22dfb462890c626f87f5c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/379_extract_companion_state.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/COMPANION_STATE_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/companion-state/Cargo.toml`, `crates/companion-state/src/lib.rs`, `crates/companion-state/src/state_file.rs`,
  `crates/remote/Cargo.toml`, `crates/remote/src/alerts.rs`, `crates/remote/src/credentials.rs`,
  `crates/remote/src/enroll.rs`, `crates/remote/src/journal.rs`, `crates/remote/src/offline.rs`,
  `crates/remote/src/passkey_watch.rs`, `crates/remote/src/push.rs`, `crates/remote/src/server.rs`,
  `crates/remote/src/sessions_revoke.rs`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_battery_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`

## 1. Executive Summary

PR 8 of the GitHub #671 split moves the owner-checked state-file primitives of `soos-remote` (`read_owned_file`,
`read_owned_file_with_capacity`, `check_parent_dir`, `write_atomic`, `try_lock_file`, `StoreLock`, `FileStamp`) and
the `UnixClock` / `BoxFuture` aliases into the new leaf crate `soos-companion-state` (`nix` + `thiserror` only). A
line-by-line comparison of the removed `credentials.rs` block and the new `state_file.rs` shows identical bodies: same
open flags (`O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` on reads, `O_NOFOLLOW | O_CLOEXEC` + `create_new` + `0600` on the
temp file, `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` + `0600` on the lock file), same owner/mode masks (`0o077` file,
`0o022` directory), same `bound` / `bound + 1` take, same `ELOOP -> Insecure` mapping, same `EWOULDBLOCK -> Ok(None)`,
same temp-file cleanup and best-effort directory fsync. The only changes are the error type (`StoreError` ->
`StateFileError {Io, Insecure, TooLarge}` with an exhaustive one-to-one `From` back) and the generic CSPRNG closure of
`write_atomic`. No security-relevant behaviour changed. Re-review after the rebase onto `origin/main` with #781 (fixed-length Web Push bodies): the `push.rs` hunks (imports and `from_store_error` taking `impl Into<StoreError>`) are identical to the pre-rebase diff and do not touch the #781 padding code; no remaining caller imports a moved primitive from `crate::credentials`; the forbid-unsafe list has 27 entries, matching the project facts; matrix IDs and walkthrough 379 are unique; exactly one ADR entry remains (`d0a45dc1` dropped the stale copy left by the rebase) and both records name the branch `chore/extract-companion-state` (the two MINOR findings of the first review, fixed in `e834cae1`).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_battery_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`.
- Removed/changed assertion lines (`^-...assert`): one hit only, the SPL8 row of `AI/VERIFICATION_MATRIX.md` (a
  documentation line that contains the word "assert"; its replacement extends the PR list). No test assertion removed.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules touched: `tests/invariants/src/lib.rs` `mod tests` gains one list entry.
- Per change:
  - `lib.rs` `test_business_crates_forbid_unsafe_code`: `companion-state` added to the list (strengthening).
  - `remote_battery_contract.rs` RBS-S6: `soos-companion-state` added to the exact `[dependencies]` key set of
    `crates/remote`. Planned Contract Migration (spec rule 6, ADR item (5)); the set stays exact, `nix` and
    `thiserror` remain required, nothing else is admitted. Justified.
  - `remote_companion_contract.rs` RMC-S4: `soos-companion-state` admitted as a soos dependency of `crates/remote`
    and `crates/companion-state/Cargo.toml` added to the extracted manifests held to the forbidden list
    (strengthening); `REMOTE_FAMILY_SRC_DIRS` gains `crates/companion-state/src`, so every family scan also covers
    the new crate (strengthening). Justified by the spec section 4 graph.
  - `crate_split_contract.rs`: `EXTRACTED` and `REMOTE_SOOS_DEPS` extended; the SPL4 fixture plants a forbidden
    pattern in `crates/companion-state/src` and the expected `caught` list gains it; new SPL13 tests. All additive.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Error mapping: every former `?`/`map_err` path in `credentials.rs` now goes through `From<StateFileError>`; the
  `From` match is exhaustive without a wildcard, so a new variant cannot silently map to `Io`. `offline.rs` and
  `push.rs` `from_store_error` now take `impl Into<StoreError>` and still match on `StoreError`; both `StoreError`
  and `StateFileError` inputs give the same `Refused`/`Malformed`/`Locked`/`Io` result as before. `enroll.rs` drops
  the `StoreError::Malformed` arm, which `read_owned_file` never produced; `TooLarge` still maps to
  `EnrollError::Malformed`, `Insecure` to `Insecure`, the rest to `Io`. `passkey_watch.rs`, `alerts.rs` and
  `sessions_revoke.rs` discard the error type (`Err(_)`, `map_err(|_| ...)`, `let _ =`). PASS.
- `write_atomic<R: Deref>` with `R::Target: Fn(&mut [u8]) -> Result<(), E>`: every caller passes `&RandomSource`
  (`Arc<dyn Fn...>`) or `&system_random()`; the random fill is the first statement, so a failing source returns `Io`
  before any path is created (scenario "random fails -> temp file left" not reachable). PASS.
- Public paths kept by re-export (`credentials::{FileStamp, StoreLock}`, `server::UnixClock`, `journal::BoxFuture`);
  `StoreError` keeps all variants and messages (enum body not in the diff). PASS.
- Spec contradiction (section 4 graph `nix, thiserror` vs PR list "depends on 1") resolved in favour of the graph and
  recorded in ADR item (4); SPL2 stays exact with `soos_deps: &[]`. PASS.

### PAM Concurrency & Deadlines
- No `crates/pam` change; the new crate has no Tokio and no threads. N/A, PASS.

### Panic Safety & Fail-Closed
- New production code has no `unwrap`/`expect`/indexing; `u64::try_from(bound).unwrap_or(u64::MAX)` is the moved
  code. Symlinked file or lock file -> `Insecure`; wrong owner or group/world bits -> `Insecure`; oversize ->
  `TooLarge`; every store still refuses on these. No path turns an error into success. PASS.

### Test Integrity & Anti-Weakening
- See section 2: no assertion removed or relaxed; the two allow-list additions are planned migrations that keep the
  sets exact. SPL13 strength: it pins the exported name set from both the crate root and all sources, forbids
  `pub mod` and glob re-exports, forbids `tracing`/`tokio`/`zbus`/`soos_remote`/`soos_web_crypto`/`std::process`/
  `create_dir`, pins `[dependencies]` to exactly `nix` + `thiserror` with no features/dev/build tables, forbids
  re-definition of every moved item anywhere in the remote family, pins the three re-exports and the three mapping
  arms, and that only `soos-remote` depends on the crate. Tried: adding a `pub fn extra` (caught by the name-set
  equality), a `pub mod` (caught), re-defining `write_atomic` in `crates/remote` (caught), a mapping arm
  `TooLarge => Self::Io` (caught: the expected arm string is missing). The parser has its own unit check. Behaviour of
  the primitives stays covered by the unchanged store suites (`offline_tests` asserts no `.tmp-` residue,
  `credentials_tests`, `push_tests`, `enroll_tests`). PASS.

### Memory, Bounds & Secrets
- `read_owned_file_with_capacity` keeps the caller-supplied capacity (`push.rs` still passes `MAX_PUSH_STORE_BYTES + 1`
  so the secret buffer never reallocates) and the `take(limit + 1)` bound. No logging in the crate. No `unsafe`;
  `#![forbid(unsafe_code)]` present and registered. PASS.

### Supply Chain & Automation
- The new member uses workspace `nix`/`thiserror`, `publish.workspace = true` (private-crate exemption of
  `deny.toml`), `[lints] workspace = true`; `Cargo.lock` adds only the internal package entry. No scripts or workflows
  changed. PASS.

### English-Only Policy
- All code, comments and documents are in English. PASS.

### Registration Completeness (AGENTS.md crate rules)
- Workspace member and `[workspace.dependencies]` entry, `Docs/COMPANION_STATE_CRATE.md` and its `Docs/README.md`
  index entry, `AGENTS.md` and `AI/ARCHITECTURE.md` trees, forbid-unsafe list (invariant, ARCHITECTURE list, project
  facts), exactly one new ADR, SPL13 row moved to Verified with unique IDs, walkthrough 379 unique. SPL10 timings are
  agent-box figures only (stated in the walkthrough). PASS (branch name now `chore/extract-companion-state` in both records, one ADR entry).

## 4. Detailed Findings & Action Items

- **[RESOLVED]** `AI/DECISIONS.md`, `AI/walkthroughs/379_extract_companion_state.md:5` — the wrong branch name
  `chore/extract-companion-state-slice` of the first review is corrected (`e834cae1`), and the stale ADR copy left by
  the rebase is removed (`d0a45dc1`).
- **[SUGGESTION]** `tests/invariants/src/crate_split_contract.rs` `public_names` — matches only `pub ` followed by a
  space; a `pub` split across lines or a `#[macro_export] macro_rules!` would escape the allow-list. Rustfmt never
  emits the former; consider also rejecting `macro_export` in the crate.

## 5. Final Verdict

**VERDICT: APPROVED**
