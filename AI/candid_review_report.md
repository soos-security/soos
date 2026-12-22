# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/tap-unlock-activity-notice`
- **Base (merge-base)**: `c0a90f74`
- **Reviewed-Diff-Fingerprint**: `9bba8c1febfd9b5515d90ac985be207a39b43358871e5529c02e44860f35066b`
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

This is the third review of the branch. The first (fingerprint `cdcf00c3…2f430`) and the second
(`7cbc543c…e39b3`) both approved the change. Since the second one `main` moved (#902, the Android follow-ups
of the phone side), the branch was rebased onto `c0a90f74`, and the earlier fingerprint no longer bound anything.

The change is the activity notice of a proximity tap unlock (GitHub #684): the root daemon keeps one record
(count, time, 32-bit fingerprint of the phone's random device id), written by the tap driver after its single
`UnlockSession` call returned; the read-only request kind `RequestKind::TapUnlockNotice` (wire index 7) answers it
with `TapUnlockNoticeResponse`; `soos-remote` polls it and adds a tap part to the Web Push activity notice. Off by
default (`[proximity] tap_unlock = false`).

How the delta was established: I kept the patch of the second review (5,652 lines) and compared it with the new
frozen patch (5,659 lines) section by section. Same 39 files. 19 sections are byte-identical, among them
`crates/push-core/src/push.rs`, `crates/remote/src/{push,server,daemon_request,lib,main}.rs`, the daemon's
`main.rs` and `proximity/mod.rs`, and the four existing test files that gained a `mod` line. 20 sections differ:

- **The 14 Rust sections that differ do so only by the ADR item number in comments, `(14)` to `(15)`**, plus the
  pin string and two assertion messages of `tests/invariants/src/tap_unlock_notice_contract.rs` (`:508`, `:511`,
  `:531`). No hunk header moved in any Rust file, so #902 touched none of them. No line of logic changed in
  production or test code.
- Six document sections differ: the renumbering, the rebased ADR line, one matrix paragraph, one added sentence
  in `Docs/PROXIMITY_TAP_UNLOCK.md`, and the walkthrough.

Result: the rebase is clean, nothing that belongs to #902 was renumbered or lost, and no new finding came out of
it. The one MINOR process point of the second review stands; one suggestion was applied, two remain. No
CRITICAL or MAJOR finding.

Limit of this review: I ran no build and no test (task constraint). The test results cited are the author's
(walkthrough section 8).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Against the new merge-base `c0a90f74` (the frozen patch):

- Existing test files edited: `crates/daemon/tests/it/main.rs`, `crates/proximity/tests/it/main.rs`,
  `crates/remote/tests/it/main.rs` (one added `mod` line each), `tests/invariants/src/lib.rs` (7 added lines: a doc
  comment, `#[cfg(test)]`, the `mod` line). No line removed from a test file: the 49 removed lines of the patch
  are in 13 production and document files (counted per file), none in a test file.
- New test files: `crates/daemon/tests/it/tap_unlock_notice_tests.rs`,
  `crates/protocol/tests/tap_unlock_notice_tests.rs`, `crates/proximity/tests/it/tap_notice_tests.rs`,
  `crates/remote/tests/it/tap_notice_tests.rs`, `tests/invariants/src/tap_unlock_notice_contract.rs`.
- Removed or changed checks: one hit, patch line 31, the prose of the ADR entry of 2026-11-20 in
  `AI/DECISIONS.md` (it contains "an existing-passkey assertion"). Not a test. **No existing assertion changed or
  was removed.**
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`): none. Inline test
  modules: none.
- The test file added by #902, `tests/invariants/src/android_tap_unlock_contract.rs`, is not in the diff: its
  pin `"(14) **Amendment 2026-12-22"` (PTA13, `:611`, `:615`) is untouched.

Inside the branch since the second review: in the five new test files only the item number in the header
comments changed, and in `tap_unlock_notice_contract.rs` the pin `"(15) **Amendment 2026-12-23: the activity
notice"` with its two messages. The pin had to follow the ADR text it reads; no check was added, removed or
loosened.

## 3. Deep Reasoning Audit

### Logic & Architecture

Rebase, tried to find a casualty:

- ADR 2026-12-19 (`AI/DECISIONS.md`). The upstream line, which ends with #902's item "(14) **Amendment
  2026-12-22", is a strict prefix of the new line (16,386 characters, compared character by character); what
  follows is " (15) **Amendment 2026-12-23: the activity notice …". The text of that item is identical to the
  item of the second review apart from its number (5,386 characters, compared). Its internal references are to
  items (10) and (11), which did not move. PASS.
- ADR 2026-11-20: the upstream line is a strict prefix; the appended amendment names "item (15) of the ADR of
  2026-12-19". PASS.
- Something of #902 renumbered by mistake: the only remaining "(14)" references are #902's own (the PTA13 pin and
  messages, the matrix row PTA13 "ADR amendment (14)") and the sentence of walkthrough 470 that explains the
  renumbering. Every "(15)" reference is in a file of this change. PASS.
- Upstream contracts reading the same texts: PTA13 takes the ADR from "(14) **Amendment 2026-12-22" to the end
  of the entry and only asserts that needles are present, so the appended item (15) cannot fail it; PTA10 needs
  "activity notice" and "Hardware validation" in section 6 of `Docs/PROXIMITY_TAP_UNLOCK.md`, both still there
  (`:327-330`); PTU23 only asserts presence. PASS.
- `AI/VERIFICATION_MATRIX.md`: against upstream, the "Still open on #684" paragraph of the Android section
  changes in its first clause only (the activity notice is no longer listed as open and points at rows
  PTN1–PTN14; word-level comparison); #902's rows PTA12 and PTA13 are context lines. The paragraph is not a table
  row, so the citation invariant does not read it. PASS.
- `Docs/PROXIMITY_TAP_UNLOCK.md`: the three hunks are those of the second review moved by #902's 35 added
  lines; no conflict marker in any changed document. PASS.

Unchanged logic (sections identical to the second review, or differing only by a comment), conclusions kept:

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

All PASS, as in the second review.

### PAM Concurrency & Deadlines

- No file of `crates/pam` in the diff; PTN12 asserts that no PAM source names the kind. PASS.

### Panic Safety & Fail-Closed

- No production line changed apart from comments; no `unwrap()`, `expect(`, `panic!`, indexing or `unsafe` in
  the new code; no path from an error to `Allow` or to an unlock. PASS.

### Test Integrity & Anti-Weakening

- See section 2. The new tests still fail against the wrong implementations listed in the earlier reviews (a
  record before the unlock call or on a refusal, a record served with tap unlock off or to another UID, no
  quota, a notice per poll, changed bytes without a tap part, an unbound answer, a pending part erased by
  another).
- The PTN14 pin was checked against the rebased ADR: the marker occurs once, item (15) is the last item of the
  entry, and every needle of the list is in it (the text is unchanged). The two needles added in the second
  review are still in `Docs/PROXIMITY_TAP_UNLOCK.md` (`:179` and the limits bullet above it). Not vacuous.

### Memory, Bounds & Secrets

- No bound, field or log line changed. The record, the wire and the payload carry a count, a time and four bytes
  of the random device id only. PASS.

### Supply Chain & Automation

- No `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy

- Every added line of the delta is English. PASS.

## 4. Detailed Findings & Action Items

Status of the earlier findings:

| Review | Finding | Status |
|---|---|---|
| 1 | Findings 1, 2, 3 (a wrong comment, a wrong sentence in `Docs/IPC_PROTOCOL.md`, a stale module comment) | Resolved in the second review, unchanged |
| 1 | Finding 4 (no test of the three-part pending tuple) | Resolved for `note_tap_unlock` and `note_activity`; `note_alarm` remains (suggestion 1) |
| 1 | Finding 5 (a tap part could make the whole notice undeliverable) | Resolved, unchanged |
| 1 | Finding 6 (only per-crate runs recorded) | Resolved in part (finding below) |
| 2 | Suggestion 2 (say what the two size fallbacks mean for the owner) | Done: `Docs/PROXIMITY_TAP_UNLOCK.md:179-181`; the sentence is accurate (no client shows the fields; the daemon's `info` line of the accepted tap remains) |
| 2 | Suggestion 1 (`note_alarm` test), suggestion 3 (fuzz target) | Not done |

Open items:

- **[MINOR]** `AI/walkthroughs/470_tap_unlock_activity_notice.md:175` — the workspace-wide gate of `AGENTS.md`
  ("Fast Build and Test Loop": `cargo clippy --workspace`, `cargo test --workspace`, `cargo deny`) has not run
  anywhere. The walkthrough records the whole `soos-invariants` suite after the rebase (1542 passed; 124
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
