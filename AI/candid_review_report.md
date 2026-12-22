# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/tap-unlock-activity-notice`
- **Base (merge-base)**: `5e4c09bd`
- **Reviewed-Diff-Fingerprint**: `7cbc543c92bfd551f00b738acca8bd9e1e1eda2c36f6c419997fa3e9588e39b3`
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

This is the second review of the branch. The first one (fingerprint `cdcf00c3…2f430`, 5,477 patch lines) approved
the change with six MINOR findings and three suggestions; the author then changed the tree, so that report no
longer bound anything.

The change itself is unchanged in purpose: the root daemon keeps one record of accepted proximity tap unlocks
(count, time, 32-bit fingerprint of the phone's random device id), written by the tap driver after its single
`UnlockSession` call returned; the read-only request kind `RequestKind::TapUnlockNotice` (wire index 7) answers it
with `TapUnlockNoticeResponse`; `soos-remote` polls it and adds a tap part to the Web Push activity notice. Off by
default (`[proximity] tap_unlock = false`).

How the delta was established: I kept the patch of the first review and compared it with the new frozen patch
(5,652 lines) section by section. The file list is the same (39 files). 26 sections are byte-identical, among them
`dispatcher.rs`, `main.rs` and `tap_unlock.rs` of the daemon, `soos-protocol`, `soos-proximity`,
`crates/remote/src/{push,server,tap_notice,lib,main}.rs` and every test file except the companion one. 13 sections
differ; I read every differing hunk. The claims of the author's message were each checked against the patch and
hold.

Result: findings 1, 2, 3 and 5 are resolved, finding 4 is resolved for the two paths that matter most, finding 6
is resolved in part. The size-bound fallback, the only production logic that changed, was attacked on the three
questions asked (hide an error, change fitting bytes, exceed the bound) and holds. No fix introduced a defect. No
CRITICAL or MAJOR finding; one MINOR process point and three suggestions remain.

Limit of this review: I ran no build and no test (task constraint). The test results cited are the author's
(walkthrough section 8); my statements about tests and invariants come from reading them against the code.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Against the merge-base (the frozen patch):

- Existing test files edited: `crates/daemon/tests/it/main.rs`, `crates/proximity/tests/it/main.rs`,
  `crates/remote/tests/it/main.rs` (one added `mod` line each) and `tests/invariants/src/lib.rs` (7 added lines: a
  doc comment, `#[cfg(test)]`, the `mod` line). No line removed from any of them. These four sections are
  byte-identical to the first review.
- New test files: `crates/daemon/tests/it/tap_unlock_notice_tests.rs`,
  `crates/protocol/tests/tap_unlock_notice_tests.rs`, `crates/proximity/tests/it/tap_notice_tests.rs`,
  `crates/remote/tests/it/tap_notice_tests.rs`, `tests/invariants/src/tap_unlock_notice_contract.rs`.
- Removed or changed checks: one hit, patch line 31, the prose of the ADR entry of 2026-11-20 in
  `AI/DECISIONS.md` (it contains "an existing-passkey assertion"; the old line is a strict prefix of the new one).
  Not a test. **No existing assertion changed or was removed.**
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`): none. Inline test
  modules: none.
- The 48 removed lines are production code and documents (3 more than in the first review: the old module
  comment of `daemon_request.rs`).

Inside the branch, since the first review (both files are new on this branch and exist on no other):

- `crates/remote/tests/it/tap_notice_tests.rs`: `test_ptn9_size_limit` was rewritten. The first version asserted
  that a saturated notice with the longest host is `PlaintextTooLarge`; that assertion pinned the behaviour my
  finding 5 asked to change. The new version asserts more, not less: the sentence is present where the payload
  fits, the fields-only form keeps the three fields and every other sentence, the last fallback equals the
  notice without a tap part byte for byte, and a payload that does not fit without a tap part is still refused.
  The spec (section 5.1), ADR item (14)(e), the matrix row PTN9 and the documents changed with it. I judge this a
  contract change with its documents, not a weakening. New test
  `test_ptn11_tap_part_merges_with_the_other_parts` (29 tests in the file, was 28).
- `tests/invariants/src/tap_unlock_notice_contract.rs`: one added check (the five daemon files that may name
  `TapNoticeBoard`) and two added document needles. Nothing removed.

## 3. Deep Reasoning Audit

### Logic & Architecture

Unchanged since the first review (sections byte-identical, conclusions kept):

- Dispatcher handler (`crates/daemon/src/dispatcher.rs:2658`): never `Allow`; only the own UID's record (step 6
  runs first, the ledger returns its slot only to its UID); no unlock, no board write; with tap unlock off only
  the fixed `Deny`/`PolicyRefused` before any state is read. PASS.
- Driver (`crates/daemon/src/proximity/tap_unlock.rs:460`): one `board.record(` site, after the bounded
  `UnlockSession` call returned with success or a timeout; one `std` mutex, no await; `TapStep` values unchanged.
  PASS.
- Wire: three varints after the 33 fixed bytes where a `Response` has four; under the strict postcard codec no
  frame decodes as both. PASS.
- Watch, companion client, `send` = `exchange` + `bound_fresh_reply`, pending tuple of `PushRuntime`: as in the
  first review. PASS.

Changed since the first review:

- Size-bound fallback, `render_with_tap` (`crates/push-core/src/tap_notice.rs:224-248`).
  - Tried: hide another error. Each of the two early returns passes on everything except
    `Err(WebPushError::PlaintextTooLarge)` (`other => return other`), so `WebPushError::Encode` is returned at the
    step where it happens; the last step returns its result unfiltered. PASS.
  - Tried: change the bytes when the full payload fits. The first attempt is the render of the first review
    (`sentence: Some(..)`, `parts.extend(tap.and_then(|tap| tap.sentence.clone()))` inserts the same sentence at
    the same place) and its `Ok` is returned at once. An empty tap part goes to `render_activity(.., None, ..)`
    directly, the bytes of before. PASS.
  - Tried: a body above the bound. All three attempts end in `render`, which refuses more than
    `MAX_PUSH_PLAINTEXT_BYTES`; there is no other exit. PASS.
  - Tried: an empty notification after the last fallback (tap unlock alone, tap part dropped). It needs the
    notice without counts plus the three fields to exceed 1024 bytes, which a valid host name (253 bytes at
    most) cannot produce. PASS.
  - Arithmetic of `test_ptn9_size_limit` checked by hand against the renderer: with the 253-byte host, counts of
    999 exceed the bound with the sentence and fit with the fields only; saturated counts exceed it with the
    fields and fit without the tap part. The test's three cases are the three branches. PASS.
  - Consequence to know (not a defect): in the two fallback cases the visible notification does not name the tap
    unlock, and nothing records the omission (suggestion 2). It needs a host name above 131 bytes and at least
    100 events of every kind in one notice; in the first review that case lost the whole notice.
- `ActivityTapPart.sentence: Option<String>` (`crates/push-core/src/push.rs`): still `pub(crate)`, so SPL20 is
  unaffected; the struct update `..full` moves the remaining fields after the borrow of `full` ended. PASS.
- Comments and documents: the comment of `TAP_NOTICE_MAX_TRACKED_UIDS` now matches the limiter (eviction of the
  least recently used UID); `Docs/IPC_PROTOCOL.md:611` now says "a failed poll" and the 60 s that follow, which
  is what the watch does for a daemon that never served; the module comment of `daemon_request.rs` describes
  three callers and the raw `exchange`. I searched the documents and sources for a remaining statement of the
  old refusal ("refused, never truncated", "is then not sent"): none. PASS.

### PAM Concurrency & Deadlines

- No file of `crates/pam` in the diff; PTN12 asserts that no PAM source names the kind. PASS.
- The residual of a poll on the auth-reserved connection is unchanged and is now documented together with the
  daemon line it causes (`Docs/PROXIMITY_TAP_UNLOCK.md`, limits; the quoted text equals the message at
  `crates/daemon/src/dispatcher.rs:1229`). PASS.

### Panic Safety & Fail-Closed

- The new production lines (`render_with_tap`, the `Option` field) contain no `unwrap()`, `expect(`, `panic!`,
  indexing or `unsafe`. PASS.
- The fallback only ever removes the tap part from a notification; it reaches no authorization path. PASS.
- Companion client and daemon paths are byte-identical to the first review (bounded, root peer checked before
  any write, answers bound to the request id, an error is a failed poll and never a notice). PASS.

### Test Integrity & Anti-Weakening

- See section 2: no existing test weakened; the within-branch rewrite of `test_ptn9_size_limit` pins the new
  contract more tightly than the old one pinned the old.
- `test_ptn11_tap_part_merges_with_the_other_parts` (`crates/remote/tests/it/tap_notice_tests.rs:1234`): a passkey
  change then a tap unlock (covers `note_tap_unlock` keeping a held `ActivityNotice`), and a tap unlock then a
  passkey change (covers `note_activity` keeping a held tap part), each asserting one merged payload with both
  parts and the sentence order. Either wrong implementation named in finding 4 would now fail. The timing was
  checked against the 60 s activity interval. The `note_alarm` path with a held tap part has no test
  (suggestion 1).
- New invariant check (`tap_unlock_notice_contract.rs:232-256`): the sorted list of daemon-family files whose
  code names `TapNoticeBoard` must equal five paths. I checked the list against the sources (exactly these five)
  and the order (it is the sorted one). Not vacuous: it fails on a sixth file and on a missing one.
- The two new document needles are matched on whitespace-collapsed text; both sentences are in
  `Docs/PROXIMITY_TAP_UNLOCK.md`. PASS.

### Memory, Bounds & Secrets

- Bounds unchanged (58-byte answer, one ledger slot, 16 tracked UIDs, one connection per poll, 1024-byte
  payload); the fallback makes at most three renders of at most 1024 bytes each. PASS.
- Secrets: the delta adds no field and no log line. The record, the wire and the payload still carry a count, a
  time and four bytes of the random device id only. PASS.

### Supply Chain & Automation

- No `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy

- Every added line of the delta is English. PASS.

## 4. Detailed Findings & Action Items

Status of the findings of the first review:

| # | First review | Status |
|---|---|---|
| 1 | Wrong comment of `TAP_NOTICE_MAX_TRACKED_UIDS` | Resolved (`crates/daemon/src/proximity/tap_notice.rs:23`) |
| 2 | `Docs/IPC_PROTOCOL.md`: older daemon "not served" | Resolved (`Docs/IPC_PROTOCOL.md:611`) |
| 3 | Stale module comment of `daemon_request.rs` | Resolved (`crates/remote/src/daemon_request.rs:1-11`) |
| 4 | No test of the three-part pending tuple | Resolved for `note_tap_unlock` and `note_activity`; `note_alarm` remains (suggestion 1) |
| 5 | A tap part could make the whole notice undeliverable | Resolved (`crates/push-core/src/tap_notice.rs:224-248`) |
| 6 | Only per-crate runs recorded | Resolved in part (finding below) |
| S | Pin the files naming the board | Done |
| S | Name the daemon `WARN` line of a poll on the auth-reserved connection | Done |
| S | Fuzz target | Not done (suggestion 3) |

Open items:

- **[MINOR]** `AI/walkthroughs/470_tap_unlock_activity_notice.md:172` — the workspace-wide gate of `AGENTS.md`
  ("Fast Build and Test Loop": `cargo clippy --workspace`, `cargo test --workspace`, `cargo deny`) has not run
  anywhere yet. The walkthrough now records the whole `soos-invariants` suite (1539 passed; 124 shell-harness
  contracts that cannot run on this host, the same count the report at the merge-base recorded) and gives the
  reasons (shared build machine, the daemon does not link here with `--all-features`, local clippy 1.95 against
  1.98.1 in CI). Accepted as a host limit, with this consequence: the CI quality jobs are the only full gate, so
  the pull request must not be merged on anything less than all of them green, and a clippy-only failure from
  the newer toolchain is possible.

Suggestions:

1. **[SUGGESTION]** `crates/remote/src/push.rs:512-524` — `note_alarm` keeping a held tap part (and
   `note_tap_unlock` keeping a held `AlarmNotice`) has no test; the code is correct. Add a case when the
   intruder alarm harness is next touched.
2. **[SUGGESTION]** `Docs/PROXIMITY_TAP_UNLOCK.md:176-179` — say plainly that in the two fallback cases the
   notification shown does not mention the tap unlock (no shipped client displays `tap_unlocks`,
   `tap_last_unix_ms` or `tap_phone`), and that nothing records the omission.
3. **[SUGGESTION]** `crates/protocol/fuzz` — a fuzz target for `TapUnlockNoticeResponse` when the nightly
   toolchain is available (walkthrough section 9).

## 5. Final Verdict

**VERDICT: APPROVED**
