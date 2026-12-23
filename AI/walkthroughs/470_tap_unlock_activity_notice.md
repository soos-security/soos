# Walkthrough 470 — Tap unlock: the activity notice

- **Date**: 2026-12-23
- **Issue**: GitHub #684 (no backlog id; the issue stays open) — **Branch**: `feat/tap-unlock-activity-notice`
- **Spec**: `AI/architect_spec_tap_unlock_activity_notice.md` — **Doc**: `Docs/PROXIMITY_TAP_UNLOCK.md` section 2, "Activity notice"
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", new item (15); ADR 2026-11-20
  "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines", amendment of item (3)
- **Matrix criteria**: PTN1–PTN14 (new)

## 1. Context & Objectives

The PC side (#887) and the phone side (#896) of the proximity tap unlock are merged. One design point of the issue was
still missing: "every unlock [...] sends an activity notice to the other paired devices (like Funnel unlock notices)".
The ADR listed it as open point (11)(a): the push path lives in the user service `soos-remote`, the unlock happens in
the root daemon, and the daemon had no channel to the companion.

Objective: when the daemon unlocks the owner's session after a verified tap, the devices subscribed to the Web Push of
`soos-remote` are told, with the time and a short fingerprint of the phone. Constraints: the daemon stays root and
`soos-remote` a user service; no new listening socket; bounded sizes and rates; nothing secret in the notice; nothing
new reachable with `tap_unlock = false` beyond one fixed refusal; a slow or missing `soos-remote` can never delay or
change an unlock. The feature stays off by default. The shared rate limit of open point (11)(e) is a separate change.

## 2. Architect Design

**Channel.** A new request kind on the daemon's existing socket, `RequestKind::TapUnlockNotice` (wire index 7), that
`soos-remote` polls (precedent #894: a new kind next to the existing ones). Two alternatives were rejected. The journal
line named in the ADR would need a second `journalctl` child for every user (the argument vector of the existing
follower is pinned to the `authpriv` facility), journal read access, and a parser tied to the text of a log line. A file
under `/run/soos` would be readable by every member of the socket group.

**Daemon.**

- `soos_proximity::notice` (new, `std` only): `TapNoticeLedger`, one slot `(uid, TapNoticeRecord { sequence,
  last_unix_ms, phone })`; `phone_fingerprint` is the first four bytes of the device id, the eight hex digits the daemon
  already logs.
- `crates/daemon/src/proximity/tap_notice.rs` (new): `TapNoticeBoard` (the ledger behind one `std` mutex, shared) and
  `TapNoticeDesk` (the board plus a quota of 2 answers per second per peer UID), after the pattern of the sonar board.
- `TapUnlockDriver::with_notice_board`: the driver records after its single `UnlockSession` call returned, on success
  and on a timeout (logind may have run the call; the rule of an unconfirmed remote unlock, #612). `from_settings` is
  unchanged and wires no board.
- Dispatcher: a step next to the permit step, before the local-session policy and the pipeline. No desk (tap unlock off)
  answers `Deny`/`PolicyRefused`; a clock failure `Unavailable`; beyond the quota `ProtocolError`/`RateLimited`;
  otherwise a `TapUnlockNoticeResponse` of the asking UID. Never `Allow`, read-only.
- `main.rs`: `proximity_settings.tap_unlock.then(TapNoticeBoard::new)`, handed to the dispatcher and the driver.

**Wire.** `TapUnlockNoticeResponse { version, request_id, sequence: u64, last_unix_ms: u64, phone: u32 }`, at most 58
bytes, bound to the request. Three varints follow the request id where a `Response` has four, so neither decodes as the
other; the payload is longer than every lock-state and status answer.

**Companion.**

- Pure part in `soos-push-core`, private module `tap_notice`, re-exported from the crate root: `TapNoticeWatch` (each
  accepted tap unlock once; the cadence), `TapUnlockNotice`, and the payload builders. `push.rs` gained only the
  crate-private hook `render_activity` / `ActivityTapPart` and three optional payload fields.
- `crates/remote/src/tap_notice.rs` (new): `TapNoticeSource` (seam), `DaemonTapNoticeClient` (one connection per poll,
  closed once the answer is read; root peer required; connect 250 ms, exchange 500 ms) and the poll task
  `run_tap_notice`, started only with a wired source and active Web Push, in the supervised task set.
- Cadence: 5 s while the daemon serves the kind, 60 s after a refusal or while it never answered; a poll that fails
  after a served one is retried at 5 s, at most 12 times in a row.
- Notice: one more sentence in the activity notice ("PC unlocked by a tap on the paired phone a1b2c3d4 at 2026-12-22
  14:05 UTC") and the `soos` fields `tap_unlocks`, `tap_last_unix_ms`, `tap_phone`. Without a tap unlock the bytes of
  the activity notice are unchanged.

**Placement under existing pins.** No existing test or pin was edited. SPL20 closes the top-level items of `push.rs` in
`soos-push-core` (45 names) and its two public modules; RMC-S4 closes the `soos-*` dependencies of `soos-remote`; PXY14
forbids `soos-remote` from depending on `soos-proximity`. Hence the private module re-exported from the crate root, and
plain integers between the wire answer and the watch. Moving the items into `push.rs` proper would need an
owner-approved change of the SPL20 allow-list.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: **APPROVED**, no CRITICAL or MAJOR finding, nine MINOR findings, all folded into
revision 2 of the spec:

| Finding | Resolution |
|---|---|
| F1: the tap part breaks "counts only" of ADR 2026-11-20 item (3) | That ADR is amended; `Docs/REMOTE_COMPANION.md` names the exception; pinned by PTN14 |
| F2: the two-connections-per-account budget of the daemon was not considered | One connection per poll, closed once the answer is read (test PTN10); failed polls after a served one are retried quickly, at most 12 times (`TapNoticePoll::Failed`, tests PTN8 and PTN11); the residual is documented |
| F3: residuals missing | Added to the spec, the doc and ADR item (15)(g): best effort, connection and quota contention, clock set back, time shown up to about 8 s early |
| F4: PTN7, PTN8 and PTN11 worded too loosely | The rows name `account_refused`, `session_changed`, the repeated reading and the single push |
| F5: private test doubles, edits of existing test files | Spec section 8: the doubles are copied; the only edits of existing test files are three `mod` lines and the invariants registration |
| F6: where the poll task runs | The supervised set, like the push dispatcher |
| F7: the payload bound is no longer unconditional | Measured and pinned (PTN9): the tap part adds at most 182 bytes; always fits with a host of at most 131 bytes; with the longest host (253) while every merged count is below 100; beyond, the tap sentence and then the tap part are left out (section 7) |
| F8: contracts to respect not listed | Spec section 5.3 |
| F9: tests and code existed before the verdict | The test files were uncommitted; they took the F2, F4 and F7 additions before the first commit |

## 4. Tester Contract

| Test | Criterion | Red evidence |
|---|---|---|
| `crates/protocol/tests/tap_unlock_notice_tests.rs` (11 tests, 4 of them property tests) | PTN1, PTN2 | `error[E0432]: unresolved imports soos_protocol::types::TapUnlockNoticeResponse, TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD`; `error[E0599]: no variant [...] TapUnlockNotice found for enum RequestKind` |
| `crates/proximity/tests/it/tap_notice_tests.rs` (6 tests) | PTN3 | the module `soos_proximity::notice` did not exist (unresolved imports) |
| `crates/daemon/tests/it/tap_unlock_notice_tests.rs` (11 tests) | PTN4–PTN7 | `TapNoticeBoard`, `with_tap_notice_board` and `with_notice_board` did not exist |
| `crates/remote/tests/it/tap_notice_tests.rs` (29 tests) | PTN8–PTN11 | the module `soos_remote::tap_notice` did not exist; after the first implementation two new tests failed on their assertions and showed real numbers: the tap part costs 182 bytes, not 181, and counts of 999 do not fit a 253-byte host (the documented limit became "below 100") |
| `tests/invariants/src/tap_unlock_notice_contract.rs` (5 tests) | PTN12–PTN14 | written against the final source text |

Migrated existing tests: **none**. Existing test files edited: one `mod` line in each of
`crates/daemon/tests/it/main.rs`, `crates/proximity/tests/it/main.rs`, `crates/remote/tests/it/main.rs`, and the module
registration in `tests/invariants/src/lib.rs`.

Flakiness: the service tests run on the paused tokio clock of the existing harness; the daemon quota tests use an
injected clock; the client tests use real sockets in a `TempDir` with bounds far above the measured times.

## 5. Auditor Constraints

| # | Constraint | Applies to | Verified by |
|---|---|---|---|
| 1 | No `unwrap`, `expect`, panic, `unsafe` or print in the new code | the four new modules, the diffs of `dispatcher.rs`, `tap_unlock.rs`, `push.rs`, `server.rs`, `daemon_request.rs` | grep (none found); PTN12; clippy `-D warnings` |
| 2 | The answer is never an authorization | `handle_tap_unlock_notice` | PTN12 (no `Verdict::Allow` in the handler); the daemon tests assert a non-`Allow` verdict on every refusal |
| 3 | The record is written only after the unlock call, never on a refusal | `TapUnlockDriver::unlock` | PTN7 (the logind double sees the neutral record during the call); PTN12 (one call site after `self.sessions.unlock(`) |
| 4 | Writing and reading never wait for a peer | `TapNoticeBoard` | one `std` mutex, no await; PTN12 |
| 5 | Off by default: no state, one refusal | `main.rs`, the dispatcher | PTN4; PTN12 (`tap_unlock.then(TapNoticeBoard::new)`, `tap_notice: None` in both constructors) |
| 6 | Only the own UID is served; bounded rate and size | the dispatcher step and desk | PTN5, PTN6; PTN1 (58 bytes) |
| 7 | Nothing secret in the record, the answer, the payload or a log | the four types and the payload | PTN13 (exact fields, no forbidden word); PTN9 (no forbidden key); the only new log lines are two `debug!` with the peer UID |
| 8 | The companion path cannot unlock and bounds every call | `crates/remote/src/tap_notice.rs` | PTN12 (no logind access, the two timeouts, root peer); PTN10 |
| 9 | Saturating arithmetic | ledger, watch, merge | `saturating_add` / `saturating_sub` / `try_from`; PTN8 |
| 10 | No new dependency | manifests | PTN13; SPL20, RMC-S4, PXY13, PXY14 unchanged and green |

Pre-existing violations found: none. **Clearance: CLEARED.**

## 6. Implementation

| File | Change |
|---|---|
| `crates/protocol/src/types.rs`, `lib.rs` | `RequestKind::TapUnlockNotice = 7`, `TapUnlockNoticeResponse`, `TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD` |
| `crates/proximity/src/notice.rs` (new), `lib.rs` | the ledger, the record, the fingerprint |
| `crates/daemon/src/proximity/tap_notice.rs` (new), `mod.rs` | the board, the desk and its quota |
| `crates/daemon/src/proximity/tap_unlock.rs` | `with_notice_board`; the record after the unlock call |
| `crates/daemon/src/dispatcher.rs` | `with_tap_notice_board`, the step and `handle_tap_unlock_notice` |
| `crates/daemon/src/main.rs` | the board behind `tap_unlock` |
| `crates/push-core/src/tap_notice.rs` (new), `lib.rs`, `push.rs` | the watch, the notice, the payload; the crate-private renderer hook; the cadence constants |
| `crates/remote/src/tap_notice.rs` (new), `daemon_request.rs`, `lib.rs`, `push.rs`, `server.rs`, `main.rs` | the client and the poll task; a raw exchange next to `send`; the tap part of the pending activity notice; the wiring |

Crate sizes after the change (`wc -l` of `src/`): `daemon` 18,762, `remote` about 17,660, both below the 20,000-line
threshold (BL7). No crate was created or split, so no `cargo build --timings` comparison applies.

## 7. Candid Review

Recorded in `AI/candid_review_report.md` (the report is bound to the fingerprint of the reviewed diff). The first
review approved the change with six minor findings and three suggestions; all but the fuzz target were applied before
the final review. The branch was then rebased onto #902 (the Android follow-ups), which had taken item (14) of the ADR:
this change's item became (15), and the rebased tree was reviewed again. Main then moved once more (#903, the phone
pairing): it was merged into the branch (conflicts only in the two review reports) and the tree reviewed a last time:

| Finding | Resolution |
|---|---|
| 1: the comment of `TAP_NOTICE_MAX_TRACKED_UIDS` said a further UID is refused | Corrected: the least recently used UID is evicted |
| 2: `Docs/IPC_PROTOCOL.md` called an older daemon "not served" | It is a failed poll; the text says so |
| 3: the module comment of `daemon_request.rs` described two rare callers and a `Response` reply | Rewritten for the three callers and the raw `exchange` |
| 4: no test covered the three-part pending tuple | `test_ptn11_tap_part_merges_with_the_other_parts`: a passkey change and a tap unlock in one interval, in both orders |
| 5: above the plaintext bound the whole merged notice was refused | The builder leaves the tap sentence out (fields kept), then the tap part: a tap unlock never costs the other parts (`test_ptn9_size_limit`) |
| 6: only per-crate runs were recorded | Section 8 records the whole `soos-invariants` suite and why the workspace gate is left to CI |
| Second review, suggestion: say what the two size fallbacks mean for the owner | `Docs/PROXIMITY_TAP_UNLOCK.md`, limits: the notification shown then does not mention the tap unlock |
| Second review, suggestion: a test of `note_alarm` keeping a held tap part | Not done: left for the next change of the intruder alarm harness (the passkey path is covered in both orders) |
| Suggestion: pin which daemon files name the board | PTN12 pins the five files |
| Suggestion: name the daemon line a poll causes on the auth-reserved connection | `Docs/PROXIMITY_TAP_UNLOCK.md`, limits |
| Suggestion: a fuzz target for the new answer | Not done (section 9) |

## 8. Verification Results

Local, per crate, under the shared build lock (the full workspace gate runs in CI). The daemon builds on this host
only with `--no-default-features --features system-onnxruntime`.

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked -p soos-protocol -p soos-proximity -p soos-push-core -p soos-remote -p soos-invariants
  --all-targets --all-features -- -D warnings` and the same for `soos-daemon` with its local features: clean.
- `cargo test --locked -p soos-protocol --all-features`: every suite green; `tap_unlock_notice_tests` 11 passed.
- `cargo test --locked -p soos-proximity --all-features`: 82 passed (6 new).
- `cargo test --locked -p soos-daemon [...] --test it`: 1031 passed, 1 ignored (11 new).
- `cargo test --locked -p soos-remote --all-features`: the `it` binary 787 passed (29 new).
- `cargo test --locked -p soos-invariants` (the whole suite, after the rebase onto #902 and the merge of #903): 1552 passed, 124 failed. The 124 are contracts that run
  a shell harness (`setup`, `install`, packaging and CI scripts) and fail on this NixOS host, which has no
  `/usr/bin/bash`; the list was the same before and after the last fixes and none of them names a file of this change.
  The 5 tests of `tap_unlock_notice_contract` pass; SPL4, SPL20, RMC-S4, PXY13, PXY14, PTU21–PTU23, PTA10, HWK45 and
  BL7 pass unchanged.
- Not run locally: `cargo clippy --workspace`, `cargo test --workspace` and `cargo deny` (the build machine is shared and
  the daemon does not link here with `--all-features`); local clippy is 1.95 and CI pins 1.98.1, so the CI jobs are the
  reference for the full gate.

## 9. Known Limitations / Follow-ups

- The notice is best effort: up to 5 s after the unlock, one attempt per device, no retry; nothing is stored on disk, so
  a tap unlock made while `soos-remote` is stopped is not notified later. The other limits are listed in
  `Docs/PROXIMITY_TAP_UNLOCK.md` section 2.
- Every subscribed device gets the notice, the paired phone included: nothing links a Bluetooth pairing to a push
  subscription.
- While both connections the daemon admits per account are in use, a poll is closed unanswered on the connection
  reserved for one face authentication of the account (the existing rule for every non-`Auth` message); the notice then
  waits for a free connection.
- The new answer has no libFuzzer target of its own (`crates/protocol/fuzz` builds only on the nightly toolchain, which
  this host lacks); its decoder is covered by the property tests of `tap_unlock_notice_tests.rs` (arbitrary bytes,
  round trip, exclusivity).
- Local test runs share one cargo target directory between worktrees: cargo can take another worktree's newer artifact
  for fresh. The runs recorded above were made after touching this worktree's crate roots inside the build lock, and
  their output was checked for this branch's own test names.
- SPL20: if the owner approves a change of its allow-list, the tap notice items can move into `push.rs` proper.
- Still open on #684: the rate limit shared with the remote unlock (ADR open point (11)(e)), hardware validation, and
  Wear OS.
