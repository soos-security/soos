# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/extract-password-alerts`
- **Base (merge-base)**: `af9a1482` (after the rebases onto #786, #788 and #785)
- **Review round**: 4. The branch was rebased again onto #785 (`lockstatus --watch --remote-view`). `git range-diff` reports all three commits identical (`80072717`→`8a7e2aad`, `e15ce793`→`e15ce793`, `2fd6164c`→`4c08af42`). The DECISIONS file still has exactly one password-alerts ADR, and the VERIFICATION_MATRIX row IDs are unique. Round 3: After the rebase onto #786 (opaque push topics) and #788 (kill switch and lost mode moved to `soos-presence-core`), the commits are `80072717`, `e15ce793` (the RAC9 fix, formerly `e15ce793`) and `2fd6164c` (drops the stale ADR copy).
- **Reviewed-Diff-Fingerprint**: `b379ba172c0e70ef056cc2b12a3fb9d44d22cbaaf02e4f2fb0691a3c55e641e0`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/383_extract_password_alerts.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/COMPANION_STATE_CRATE.md`, `Docs/PASSWORD_ALERTS_CRATE.md`, `Docs/README.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/password-alerts/Cargo.toml`, `crates/password-alerts/src/{alerts,journal,lib}.rs`,
  `crates/remote/Cargo.toml`, `crates/remote/src/{alerts,journal,lib}.rs`,
  `tests/fixtures/tests/readme_fixture_tests.rs`,
  `tests/invariants/src/{crate_split_contract,lib,remote_alerts_contract,remote_battery_contract,remote_companion_contract}.rs`;
  outside the patch, every consumer of the moved paths (`tests/invariants/src/remote_journal_alerts_contract.rs`).

## 1. Executive Summary

GitHub #671 PR 9 moves the pure part of the failed-password alerts from `soos-remote` into the new leaf business crate
`soos-password-alerts`: the journal parser, trust classifier, follower seam, bounded line reader, correlator, alert
history, acknowledgement file and 17 constants. The `journalctl` adapter and the alerts runtime stay in the companion,
which re-exports every moved item.

The move is clean. Diffing the merge-base `crates/remote/src/{journal,alerts}.rs` against the new files shows only:

- changed `use` paths;
- changed module docs;
- two visibility changes (`AlertBook::view_with`, `probe_line_is_root`).

The runtime and adapter left in `soos-remote` are byte-identical to the original tails. The constant values, trust
classifier, bounds, zeroizing and acknowledgement-file I/O are unchanged.

Round 1 found one MAJOR issue: RAC9 still read the moved structs from the old path. It also found one MINOR issue, a
wrong branch name in the records. Commit `e15ce793` fixes both with a path-only test migration and record updates.
There are no open findings.

## 1a. Rebase Check (round 3)

- **Code and tests unchanged by the rebase.** `git range-diff c22428e0..8a5df56f c037ec4c..2fd6164c` shows changes
  only in the context lines of `AI/DECISIONS.md` and in the SPL17 context row. Every code, test and invariant hunk is
  identical to the version reviewed in round 2.
- **ADR.** `2fd6164c` removes the stale ADR copy (the one naming `-slice`). Exactly one "Extraction of
  `soos-password-alerts`" entry remains, with the correct branch name.
- **Matrix rows.**
  - SPL1–SPL10 and SPL13: the PR only appends text. A word-level diff finds no deleted text, so the PR 10 follow-up
    notes are kept.
  - SPL14: the status cell gains the PR 9 evidence.
  - SPL17 (#788): this PR does not touch it.
- **`EXTRACTED`**: still `[Extracted; 8]`, with 8 entries.
- **ARCHITECTURE**: one forbid paragraph, listing `companion-state`, `password-alerts` and `presence-core`.
- **#786 interplay**: this branch does not touch `crates/remote/src/push.rs`, `crates/web-crypto` or
  `tests/common`.
  - `push.rs` imports `Attempt` and `AttemptKind`, which `crate::alerts` re-exports, and `LiveAttemptSink`, a
    `pub(crate)` type in the runtime that stays in `crates/remote/src/alerts.rs`.
  - `PUSH_MAX_ATTEMPT_AGE_MS` keeps its value and its `soos_remote::` path.
- **Stale paths**: no test outside `tests/invariants/src` reads `crates/remote/src/alerts.rs`.

## 2. Test Changes

Mechanical listing (`target/candid_diff.patch`):

- **Test files touched**: `tests/fixtures/tests/readme_fixture_tests.rs` and
  `tests/invariants/src/{crate_split_contract,lib,remote_alerts_contract,remote_battery_contract,remote_companion_contract}.rs`.
- **Removed or changed check lines** (`^-.*assert…`): the only hits are `AI/VERIFICATION_MATRIX.md` row texts that
  contain "assert". These are matrix note extensions, not tests.
- **New escape hatches** (`#[ignore]`, `should_panic`, tolerance): none.
- **Inline `mod tests`**: none added or removed. The moved files had no inline tests, so their per-file `#[test]`
  count is 0 before and after.

Per change:

- **RAC9** (`readme_fixture_tests.rs:391,420`): the two `struct_fields` paths now point to
  `crates/password-alerts/src/alerts.rs`. The assertions are unchanged. This is a setup-only Contract Migration,
  recorded in the ADR, walkthrough 383 and the SPL9 note.
- **RMC-S25**: the file list grows from 2 to 4 (adapter, runtime, parser, history), so the check is stronger.
- **RMC-S28 and RMC-S43**: re-pointed to the new owner of the types, with identical assertions. RMC-S43's
  `remote_code()` scans the whole family, which now includes `crates/password-alerts/src`. The property is the same.
- **RMC-S31**: the parser checks are re-pointed unchanged. New `BufReader` and `serde_json::Value`/`Map` checks were
  added on the adapter that stayed in the companion, so the check is stronger.
- **RMC-S24 and RJA11**: they still read the adapter, which still holds `spawn_journalctl` and
  `impl JournalSource for JournalctlSource`. The checks are not vacuous.
- **RMC-S4 and RBS-S6**: the new crate is added to the allowed soos dependencies, and its manifest is added to the
  RMC-S4 forbidden-dependency loop. Same property on the new owner.
- **SPL13**: only `crates/password-alerts` is exempted, as the spec section 4 graph planned ("joins with PR 9").
  Every other member is still refused.
- **SPL4 and SPL7**: the new crate's files, planted fixture and 17 constants are added.
- **Business list**: `password-alerts` is added.
- **Fixed-size array lengths** all match their entries:
  - `EXTRACTED`: 8
  - `REMOTE_SOOS_DEPS`: 10
  - `REMOTE_FAMILY_SRC_DIRS`: 7
  - `PASSWORD_ALERTS_CONSTANTS`: 17
  - `PASSWORD_ALERTS_JOURNAL_API`: 30
  - `PASSWORD_ALERTS_HISTORY_API`: 16

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Behaviour preservation: PASS.**
  - Scenario tried: a moved function silently altered during the move.
  - In `journal.rs`, the merge-base file and the new one differ only in the module doc, the adapter that stayed in
    `soos-remote` (re-appearing there verbatim), and `probe_line_is_root` changing from private to `pub`.
  - In `alerts.rs`, they differ only in imports and `view_with` becoming `pub`. `system_random`, `RandomError` and
    `RandomSource` now come from `soos_web_crypto`; `crate::auth` already re-exported them, so they are the same
    items.
  - The original runtime tail is byte-identical in the new `crates/remote/src/alerts.rs`.
- **Constants: PASS.** The 17 values are equal to the removed definitions. The parent only re-exports them, and SPL7
  pins the single source.
- **Dependency graph: PASS.**
  - The new crate depends on `soos-companion-state` and `soos-web-crypto`. Neither depends back on `soos-remote`, so
    there is no cycle.
  - `tokio` is `{ workspace = true }`, and the workspace feature list has no `process`.
- **Registration: PASS.**
  - The crate has a workspace member and a workspace dependency entry, and its manifest uses the workspace lints.
  - `#![forbid(unsafe_code)]` is set and the crate is in the business list. The count is 29, matching project-facts.
  - It has its Docs page and README row, and its entries in the AGENTS and ARCHITECTURE trees.
  - The ARCHITECTURE forbid paragraph that the #784 merge had duplicated is now a single line. No duplicated
    paragraph remains.
- **Consumer migration: PASS (round 2).** `git grep` finds no test outside `tests/invariants/src` that still reads
  `crates/remote/src/{alerts,journal}.rs`.
- **Records: PASS.**
  - There is one ADR entry.
  - The matrix IDs are unique.
  - Walkthrough 383 is unique.
  - The branch name is now `chore/extract-password-alerts` in both the ADR and walkthrough 383.

### PAM Concurrency & Deadlines

- **PASS (not applicable).** Nothing under `crates/pam` changes.

### Panic Safety & Fail-Closed

- **PASS.** No new `unwrap`, `expect` or indexing.
  - The follower still fails closed: when `resolve_journalctl` returns `None`, the result is `NotFound`.
  - The probe still accepts only `_UID` `"0"`.
  - The rejection of non-root and forged lines by `classify_entry` and `TrustContext` is unchanged byte for byte.

### Test Integrity & Anti-Weakening

- **PASS.** No assertion was removed or relaxed (see §2).
- **SPL14 is strong.** A wrong implementation would fail it: a re-added `tracing` call, an extra `pub fn`, or a
  duplicated parser left in the companion. It pins:
  - an exact sorted top-level `pub` allow-list per module, with a self-test of its own parser;
  - the facade re-exports of the moved items;
  - exactly two `pub mod`;
  - no re-definition of a moved item anywhere in the family;
  - forbidden logging, process, socket, bus and Web crypto use;
  - `tokio::` limited to `tokio::io::`;
  - one exact `soos_web_crypto` import line;
  - the exact dependency set, with no feature, dev or build table;
  - `soos-remote` as the only dependent.

### Memory, Bounds & Secrets

- **PASS.**
  - **Debug output**: RMC-S28 still pins that `JournalEntry` has no `Debug` and that `OwnerLogin`, `JournalCursor`
    and `AlertsEpoch` keep their redacted `Debug`.
  - **Zeroizing**: `Zeroizing` lines and `MESSAGE` are unchanged.
  - **No password content**: the history holds only time, source class, account class, kind and count. No attempted
    password is captured, and the new crate has no `tracing`.
  - **Acknowledgement file**: the read is still bounded and opened with `O_NOFOLLOW | O_NONBLOCK`. The write is still
    an atomic `0600` write through `soos_companion_state::write_atomic`.

### Supply Chain & Automation

- **PASS.** No new external crate, and no CI or script change.

### English-Only Policy

- **PASS.**

## 4. Detailed Findings & Action Items

Round 1 findings, both resolved by `e15ce793`:

- **[MAJOR, RESOLVED]** `tests/fixtures/tests/readme_fixture_tests.rs:391,420`: RAC9 now reads `AlertsView` and
  `AlertRecord` from `crates/password-alerts/src/alerts.rs`. Only the paths changed; the assertions are unchanged.
- **[MINOR, RESOLVED]** The ADR and walkthrough 383 now name the branch `chore/extract-password-alerts`.

No open findings.

## 5. Final Verdict

**VERDICT: APPROVED**
