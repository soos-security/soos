# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/tap-unlock-activity-notice`
- **Base (merge-base)**: `6292a81c`
- **Reviewed-Diff-Fingerprint**: `6470dc0a086dc3940b58d29f1328675d86c00b2da28ced6c6dc7d10aae02f5e9`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_tap_unlock_activity_notice.md` (new),
  `AI/walkthroughs/470_tap_unlock_activity_notice.md` (new), `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`,
  `Docs/PROXIMITY_CRATE.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`, `Docs/PUSH_CORE_CRATE.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/proximity/mod.rs`,
  `crates/daemon/src/proximity/tap_notice.rs` (new), `crates/daemon/src/proximity/tap_unlock.rs`,
  `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/tap_unlock_notice_tests.rs` (new),
  `crates/protocol/src/lib.rs`, `crates/protocol/src/types.rs`, `crates/protocol/tests/tap_unlock_notice_tests.rs` (new),
  `crates/proximity/src/lib.rs`, `crates/proximity/src/notice.rs` (new), `crates/proximity/tests/it/main.rs`,
  `crates/proximity/tests/it/tap_notice_tests.rs` (new), `crates/push-core/src/lib.rs`, `crates/push-core/src/push.rs`,
  `crates/push-core/src/tap_notice.rs` (new), `crates/remote/src/daemon_request.rs`, `crates/remote/src/lib.rs`,
  `crates/remote/src/main.rs`, `crates/remote/src/push.rs`, `crates/remote/src/server.rs`,
  `crates/remote/src/tap_notice.rs` (new), `crates/remote/tests/it/main.rs`,
  `crates/remote/tests/it/tap_notice_tests.rs` (new), `tests/invariants/src/lib.rs`,
  `tests/invariants/src/tap_unlock_notice_contract.rs` (new)

## 1. Executive Summary

This is the fourth review of the branch. The three earlier ones (fingerprints `cdcf00c3…2f430`,
`7cbc543c…e39b3`, `9bba8c1f…5066b`) approved the change. Since the third, `main` moved to `6292a81c` (#903, the
phone app pairing) and was merged into the branch (merge commit `0cfd32c9`), so the earlier fingerprint no longer
bound anything.

The change is the activity notice of a proximity tap unlock (GitHub #684): the root daemon keeps one record
(count, time, 32-bit fingerprint of the phone's random device id), written by the tap driver after its single
`UnlockSession` call returned; the read-only request kind `RequestKind::TapUnlockNotice` (wire index 7) answers it
with `TapUnlockNoticeResponse`; `soos-remote` polls it and adds a tap part to the Web Push activity notice. Off by
default (`[proximity] tap_unlock = false`).

How the delta was established: I kept the patch of the third review (5,659 lines) and compared it with the new
frozen patch (5,660 lines) section by section. Same 39 files. **36 sections are byte-identical, hunk line numbers
included.** Three differ:

- `tests/invariants/src/lib.rs`: the hunk position only (line 4680 becomes 4693, #903 registered two modules
  above it); the added lines are identical.
- `AI/VERIFICATION_MATRIX.md`: the hunk position only (line 4496 becomes 4514, #903 added its rows above); the
  content is identical.
- `AI/walkthroughs/470_tap_unlock_activity_notice.md`: two sentences (the merge of #903 in section 7, the suite
  count after it in section 8).

**Every Rust section is byte-identical to the third review except the line number of that one hunk in
`tests/invariants/src/lib.rs`.** No production or test logic moved, and nothing else moved either.

Result: the merge is clean on both sides, and it produced no new finding. The one MINOR process point stands;
two suggestions remain. No CRITICAL or MAJOR finding.

Limit of this review: I ran no build and no test (task constraint). The test results cited are the author's
(walkthrough section 8).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Against the new merge-base `6292a81c` (the frozen patch):

- Existing test files edited: `crates/daemon/tests/it/main.rs`, `crates/proximity/tests/it/main.rs`,
  `crates/remote/tests/it/main.rs` (one added `mod` line each), `tests/invariants/src/lib.rs` (7 added lines: a doc
  comment, `#[cfg(test)]`, the `mod` line). No line removed from a test file: the 49 removed lines of the patch
  are in production and document files, as in the third review.
- New test files: `crates/daemon/tests/it/tap_unlock_notice_tests.rs`,
  `crates/protocol/tests/tap_unlock_notice_tests.rs`, `crates/proximity/tests/it/tap_notice_tests.rs`,
  `crates/remote/tests/it/tap_notice_tests.rs`, `tests/invariants/src/tap_unlock_notice_contract.rs`.
- Removed or changed checks: one hit, patch line 31, the prose of the ADR entry of 2026-11-20 in
  `AI/DECISIONS.md` (it contains "an existing-passkey assertion"). Not a test. **No existing assertion changed or
  was removed.**
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`): none. Inline test
  modules: none.
- The test files that #903 added or changed (`android_pairing_scan_contract.rs`,
  `remote_pairing_landing_contract.rs`, `android_twa_contract.rs`) are not in the diff: the tree holds them as
  they are on `main`.

Inside the branch since the third review: no test file changed.

## 3. Deep Reasoning Audit

### Logic & Architecture

Merge, tried to find a casualty on either side:

- Something of #903 lost. The frozen patch is the difference between `6292a81c` and the tree. For the four
  files both sides touched (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `Docs/REMOTE_COMPANION.md`,
  `tests/invariants/src/lib.rs`) it holds this branch's hunks and nothing else, so no line of #903 was dropped or
  altered there; 18 other files of #903 (Android, the web app assets, its script, spec, walkthrough and three
  contracts) are absent from the patch, so the tree holds them unchanged. Its two remaining files are the
  review-report singletons, which are outside the fingerprint and keep this branch's versions. Spot checks on
  the tree: both module registrations of #903 are in `tests/invariants/src/lib.rs` (`:615`, `:621`),
  section 2o of `Docs/REMOTE_COMPANION.md` and the PPF rows of the matrix are present. PASS.
- Something of this branch lost. The hunks of those four files are identical to the third review: ADR
  2026-12-19 item (15) (one occurrence), the amendment of ADR 2026-11-20 naming item (15) (one occurrence), rows
  PTN1–PTN14 (14 rows), the tap paragraph of section 2d (`Docs/REMOTE_COMPANION.md:839`), the registration of
  `tap_unlock_notice_contract` (`tests/invariants/src/lib.rs:4701`). PASS.
- Conflict markers: none in any file under `AI`, `Docs`, `crates`, `tests` or `.agents`. PASS.
- Both sides pass alone and fail together. The contracts #903 added read section 2o of
  `Docs/REMOTE_COMPANION.md`, the ADR of 2026-12-11 on the Android app and the rows PPF1–PPF12; this branch
  changes section 2d, the ADRs of 2026-11-20 and 2026-12-19 and adds the PTN rows. The family scans of
  `android_twa_contract.rs` forbid tokens (`get_login_creds`, `apk-key-hash` and six others) that no companion
  source contains (checked with a search). In the other direction, the contracts of this branch read no file that #903 changed
  apart from the three shared documents, whose pinned passages are intact. No overlap found. PASS.

Unchanged logic (byte-identical sections), conclusions of the earlier reviews kept:

- Dispatcher handler (`crates/daemon/src/dispatcher.rs:2658`): never `Allow`; only the own UID's record; no
  unlock, no board write; with tap unlock off only the fixed `Deny`/`PolicyRefused` before any state is read.
- Driver (`crates/daemon/src/proximity/tap_unlock.rs:460`): one `board.record(` site, after the bounded
  `UnlockSession` call returned with success or a timeout; one `std` mutex, no await; `TapStep` values unchanged.
- Wire: three varints after the 33 fixed bytes where a `Response` has four; no frame decodes as both under the
  strict codec.
- Companion: bounded client, root peer checked before any write, answers bound to the request id, an error is a
  failed poll and never a notice, minimum delay 5 s; `send` = `exchange` + `bound_fresh_reply`.
- Size-bound fallback `render_with_tap` (`crates/push-core/src/tap_notice.rs:224-248`): only
  `PlaintextTooLarge` falls through, a fitting payload is returned unchanged, every exit passes the 1024-byte
  check.
- Pending tuple of `PushRuntime`: merged and taken under one lock.

All PASS.

### PAM Concurrency & Deadlines

- No file of `crates/pam` in the diff; PTN12 asserts that no PAM source names the kind. PASS.

### Panic Safety & Fail-Closed

- No production line changed since the third review; no `unwrap()`, `expect(`, `panic!`, indexing or `unsafe`
  in the new code; no path from an error to `Allow` or to an unlock. PASS.

### Test Integrity & Anti-Weakening

- See section 2: nothing weakened, and no test file of this branch changed since the third review. The new
  tests still fail against the wrong implementations listed in the earlier reviews (a record before the unlock
  call or on a refusal, a record served with tap unlock off or to another UID, no quota, a notice per poll,
  changed bytes without a tap part, an unbound answer, a pending part erased by another).

### Memory, Bounds & Secrets

- No bound, field or log line changed. The record, the wire and the payload carry a count, a time and four bytes
  of the random device id only. PASS.

### Supply Chain & Automation

- This branch changes no `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/`, `scripts/` or hook. #903 changed
  `scripts/android_build.sh` and the Android Gradle files on `main`; they are outside this diff. PASS.

### English-Only Policy

- The two added sentences of the walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

Status of the earlier findings (unchanged since the third review):

| Review | Finding | Status |
|---|---|---|
| 1 | Findings 1, 2, 3 (a wrong comment, a wrong sentence in `Docs/IPC_PROTOCOL.md`, a stale module comment) | Resolved |
| 1 | Finding 4 (no test of the three-part pending tuple) | Resolved for `note_tap_unlock` and `note_activity`; `note_alarm` remains (suggestion 1) |
| 1 | Finding 5 (a tap part could make the whole notice undeliverable) | Resolved |
| 1 | Finding 6 (only per-crate runs recorded) | Resolved in part (finding below) |
| 2 | Suggestion: say what the two size fallbacks mean for the owner | Done (`Docs/PROXIMITY_TAP_UNLOCK.md:179-181`) |
| 2 | Suggestions: `note_alarm` test, fuzz target | Not done |

Open items:

- **[MINOR]** `AI/walkthroughs/470_tap_unlock_activity_notice.md:176` — the workspace-wide gate of `AGENTS.md`
  ("Fast Build and Test Loop": `cargo clippy --workspace`, `cargo test --workspace`, `cargo deny`) has not run
  anywhere. The walkthrough records the whole `soos-invariants` suite after the merge (1552 passed; 124
  shell-harness contracts that cannot run on this host) and the reasons. The CI quality jobs are therefore the
  only full gate: the pull request must be merged only with all of them green, and a clippy-only failure from
  the newer CI toolchain (1.98.1 against 1.95 locally) is possible.

Suggestions:

1. **[SUGGESTION]** `crates/remote/src/push.rs:512-524` — `note_alarm` keeping a held tap part (and
   `note_tap_unlock` keeping a held `AlarmNotice`) has no test; the code is correct.
2. **[SUGGESTION]** `crates/protocol/fuzz` — a fuzz target for `TapUnlockNoticeResponse` when the nightly
   toolchain is available (walkthrough section 9).

## 5. Final Verdict

**VERDICT: APPROVED**
