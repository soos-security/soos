# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/split-remote-push`
- **Base (merge-base)**: `469d67d7`. The branch was rebased onto #800, #801 and #799. Its `+`/`-`
  lines are identical to the extraction commit reviewed before these rebases (`5c8c46f3` on
  `e660b7a5`, then `a975fa3f` on `77ac996e`).
- **Reviewed-Diff-Fingerprint**: `78219b02dbb70b725ee29ed202f5205346497a51d109fb32aa1b00692baa9b56`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_extract_push_core.md`, `AI/architect_spec_split_remote_daemon.md`,
  `AI/walkthroughs/395_extract_push_core.md`, `Cargo.lock`, `Cargo.toml`,
  `Docs/COMPANION_STATE_CRATE.md`, `Docs/PASSWORD_ALERTS_CRATE.md`, `Docs/PUSH_CORE_CRATE.md`,
  `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `crates/push-core/Cargo.toml`,
  `crates/push-core/src/lib.rs`, `crates/push-core/src/offline.rs`,
  `crates/push-core/src/push.rs`, `crates/remote/Cargo.toml`, `crates/remote/src/config.rs`,
  `crates/remote/src/lib.rs`, `crates/remote/src/offline.rs`, `crates/remote/src/push.rs`,
  `tests/fixtures/tests/readme_fixture_tests.rs`, `tests/invariants/src/crate_split_contract.rs`,
  `tests/invariants/src/legacy_push_sender_retirement_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_android_contract.rs`,
  `tests/invariants/src/remote_battery_contract.rs`,
  `tests/invariants/src/remote_camera_contract.rs`,
  `tests/invariants/src/remote_companion_contract.rs`,
  `tests/invariants/src/remote_offline_contract.rs`,
  `tests/invariants/src/remote_push_contract.rs`,
  `tests/invariants/src/remote_push_freshness_contract.rs`

## 1. Executive Summary

The change extracts the Tokio-free Web Push domain of `soos-remote` into a new crate,
`soos-push-core` (GitHub #671). `crates/remote/src` now counts 19,982 lines (measured), under
the 20,000-line split rule.

I verified the move mechanically for `push.rs` and `offline.rs`. For each file, I compared the
old `crates/remote/src` version with the new `crates/push-core/src` and `crates/remote/src`
versions taken together. The comparison is line by line, with whitespace normalised and line
order ignored. Every differing line is one of these:

- an import path;
- a doc comment;
- an item made `pub`;
- a re-export;
- the signature of `from_store_error`.

No logic, constant value, serde attribute, wire or file format, or log text changed. There is
no CRITICAL or MAJOR finding.

**Rebase checks.**

After #800 and #801:

- The branch diff has the same 35 files and the same `+2414/-1702` lines as before.
- `Docs/REMOTE_COMPANION.md` merged cleanly. The branch changes only the source-of-truth header.
  The paragraph that #801 added to section 2f is intact, and there are no conflict markers.
- `AI/DECISIONS.md` has exactly one entry "Extraction of `soos-push-core` From `soos-remote`".
- Walkthroughs 395 and 396 are both present.
- `AI/VERIFICATION_MATRIX.md` has no duplicate row IDs.

After #799 (`469d67d7`, a NixOS fix that drops the `touch` and `rm` substitutions of
`soos-gui`):

- The extraction commit `deceac6e` has the same `+`/`-` lines as `a975fa3f`.
- The reviewed diff, and therefore the fingerprint, are unchanged.
- #799 also rewrote `AI/candid_review_report.md` on `main`. This report replaces that file, as
  every branch does.
- **Nix packaging needs no update for the new crate.** `nix/package.nix` takes its sources from
  the whole `../crates` directory through `lib.fileset.unions`, builds with
  `cargoBuildFlags = [ "--workspace" ]`, and reads `cargoLock.lockFile = ../Cargo.lock`. It
  has no per-crate list, so `crates/push-core` is already included, and its `Cargo.lock` entry
  ships with this branch. `nix/` has no `-p` crate flag or other crate list that would need
  `push-core`.

## 2. Test Changes (mechanical listing, with justification)

Test files touched:

- `tests/fixtures/tests/readme_fixture_tests.rs`;
- `tests/invariants/src/{crate_split_contract, legacy_push_sender_retirement_contract, lib, remote_android_contract, remote_battery_contract, remote_camera_contract, remote_companion_contract, remote_offline_contract, remote_push_contract, remote_push_freshness_contract}.rs`.

No `assert` is removed. Every changed line is a path repoint or an allow-list extension:

- `PUSH_RS` and `OFFLINE` now point to `crates/push-core/src/*`.
- Some scans now read both halves of a module: `code_of(PUSH_RS) + &code_of(PUSH_CORE_RS)`.
- RMC-S4 allows `soos-push-core` as a dependency of `soos-remote`. It also adds
  `crates/push-core/Cargo.toml` to the extracted-manifest denylist loop, which is stricter.
- SPL13 and SPL14 allow `soos-push-core` among the crates that may depend on
  `soos-companion-state` and `soos-password-alerts`.
- RBS-S6 adds `soos-push-core` to the expected dependency set.
- The business-crate list goes from 28 to 29 entries.
- `REMOTE_FAMILY_SRC_DIRS` goes from 7 to 8 entries, which widens every scan of the family.

Every repointed `PUSH_RS` reads an item that now lives in push-core:

- LPR5 reads `push_socket_candidates`.
- The #568 freshness contract reads `utc_minute_label`, `EventTime` and `mutable`.
- RMC-S37 reads `PushSubscription` and `PushStoreFile`. Its no-tracing loop now covers both
  files.
- The camera contract reads `PushService`.

No new `#[ignore]`, `should_panic`, tolerance or `cfg(any())`.

The new SPL20 contract only adds checks. It pins:

- the closed API;
- the re-exports at the former paths;
- a single definition of each moved item;
- no tracing, tokio, spawn, socket or clock in the crate;
- the exact `[dependencies]`;
- no feature, dev or build table;
- `soos-remote` as the only dependent.

No assertion is weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **`from_store_error` claim: verified.**
  - Its only callers pass the errors of four `soos-companion-state` functions:
    `read_owned_file_with_capacity`, `try_lock_file`, `check_parent_dir` and `write_atomic`.
    Each returns `Result<_, StateFileError>`.
  - `StateFileError` has three variants, `Io`, `Insecure` and `TooLarge`. The old
    `From<StateFileError> for StoreError` mapped each one to the variant of the same name.
  - So the dropped `Malformed` and `Busy` arms were unreachable, and every reachable result is
    the same as before: `Insecure` or `TooLarge` gives `Refused`, and `Io` gives `Io`.
  - A busy lock is still `Ok(None) => Locked`. PASS.
- **0600 store.** These moved byte-identically:
  - `PushStore::{load, lock, write, load_or_create, reset}`;
  - the owner and mode checks and `O_NOFOLLOW`;
  - the 16 KiB bound;
  - `write_atomic`;
  - the redacted `Debug` of `PushStore`.

  PASS.
- **#602 and #568 code.** The fixed-length payload builders, `EventTime` / `data.t`,
  `utc_minute_label` and `mutable` moved with no differing line. The freshness contract still
  pins them. PASS.
- **Constants.** The five bounds and the two `const` asserts moved with unchanged values, and
  `soos-remote` re-exports them. A contract pins that each is defined only once. PASS.
- **Dependency direction.** `soos-push-core` depends on `soos-companion-state`,
  `soos-password-alerts`, `soos-push-protocol` and `soos-web-crypto`. None of these depends back
  on it or on `soos-remote`, so there is no cycle. Only `soos-remote` depends on `soos-push-core`.
  PASS.
- **New-crate checklist.** All present:
  - the docs page;
  - the AGENTS.md and ARCHITECTURE.md trees;
  - `#![forbid(unsafe_code)]`;
  - the business-crate list entry;
  - the ADR.

  The `--timings` statement is missing: see MINOR-1.

### PAM Concurrency & Deadlines

No PAM code is touched. N/A, PASS.

### Panic Safety & Fail-Closed

No new `unwrap`, `expect`, `panic!` or indexing, and no error path changes its outcome. PASS.

### Test Integrity & Anti-Weakening

- See section 2.
- Before the rebases, I ran through the lock:
  - `cargo test -p soos-push-core --all-features`: OK;
  - `cargo test -p soos-invariants --all-features spl`: 23 passed.
- I did not re-run anything after the rebases. The coordinator is running the gate.
- The CI failure reported on the previous head is `soos-ring`
  `test_rng_restore_on_every_end_reason` ("timed out waiting for: phase Idle"). This branch does
  not touch `crates/ring` and no dependency of it, so the failure is unrelated to the change.

PASS.

### Memory, Bounds & Secrets

- These items became `pub` for the glue that stays in `soos-remote`:
  - `SecretText` and its field;
  - the route-body schemas;
  - `PushStore::upsert_ref`, `PushView::unavailable` and `OfflineInterval::new`.
- `SecretText`, `SubscribeKeys` and `SubscribeBody` still have no `Debug` or `Display`, and the
  secret stays in `Zeroizing<String>`.
- The crate is `publish = false`, and only `soos-remote` depends on it.
- No logging. Bounds are unchanged.

PASS.

### Supply Chain & Automation

- `Cargo.lock` adds only the local package `soos-push-core`.
- No new external crate.
- No change to `deny.toml`, CI, scripts or `nix/`.
- The Nix build covers the new crate as it is (see section 1).

PASS.

### English-Only Policy

All additions are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR-1]** `AI/walkthroughs/395_extract_push_core.md:84`: the `cargo build --timings`
  critical path before and after was not measured. AGENTS.md "Crate Granularity" asks for it.
  Either measure it, or state the omission in the PR body.
- **[SUGGESTION-1]** `soos-push-core` has no tests of its own. All its coverage comes from the
  `soos-remote` integration tests through the re-exports.
- **[SUGGESTION-2]** `crates/push-core/src/push.rs:143`: the field of `SecretText` is `pub`. A
  private field with an accessor would keep the secret better encapsulated. This is not a
  defect: the type stays inside the workspace and has no `Debug`.

## 5. Final Verdict

**VERDICT: APPROVED**
