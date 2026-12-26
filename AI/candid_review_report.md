# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/unlock-history`
- **Base (merge-base)**: `5a0da3db`
- **Reviewed-Diff-Fingerprint**: `661d0b5cf812ffe7d09913718738dece2f2502d51759b6e4484d5b8b671a6eaf`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/497_unlock_history.md`, `Cargo.lock`, `Docs/ACTIVITY_CRATE.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/Cargo.toml`, `crates/remote/src/config.rs`, `crates/remote/src/daemon_request.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/src/routes.rs`, `crates/remote/src/server.rs`, `crates/remote/src/server/activity_handlers.rs`, `crates/remote/src/unlock_grant.rs`, `crates/remote/src/unlock_history.rs`, `crates/remote/tests/common/harness.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/owner_reachability_tests.rs`, `crates/remote/tests/it/routes_tests.rs`, `crates/remote/tests/it/self_origin_tests.rs`, `crates/remote/tests/it/tailnet_session_tests.rs`, `crates/remote/tests/it/unlock_history_tests.rs`, `scripts/install_remote.sh`, `scripts/setup.sh`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/lost_mode_persistence_contract.rs`, `tests/invariants/src/phone_activity_contract.rs`, `tests/invariants/src/remote_battery_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`
- **Read for how this step uses them (already on `main`)**: `crates/activity/src/lib.rs`, `crates/admission/src/unlock_grants.rs`, the `LastUnlock` handler of `crates/daemon/src/dispatcher.rs`, `crates/remote/tests/it/lost_mode_other_routes_tests.rs`, ADR 2026-12-23 on lost mode

## 1. Executive Summary

Step S3 of GitHub #921 P2, read at `959df055`: the readings, the `unlock_history` switch, the client of the daemon's question and `GET|HEAD /api/activity`.

The code has no open defect. The route needs a web session on both paths and never extends it, the switch stops everything, the unlock flow only writes to the history after `UnlockSession` was sent, and no new code writes a log or a file.

The first pass, at `959df055`, asked for changes: one MINOR in a document and five suggestions. All six are corrected in `8d92bb51`. A second pass read that commit line by line: six files, documents and comments, plus three file names added to the contract LMV16. No line of production code differs. Nothing is open.

**This review was made by reading only.** The reviewer compiled nothing and ran no test, no clippy, no `cargo deny` and not Layer 1 (`scripts/candid_review.sh`). Only `candid_subagent.sh --prepare` and `--fingerprint` were run. Not checked: that the tests were written first, and the processor and memory figures of the walkthrough.

**Given by the author, not checked here:** a lost-mode word planted in `unlock_history.rs` made LMV16 fail, and it passed again with the file restored. A full test run was in progress during the second pass; its result was not known to the reviewer.

**Merge.** The tree of `4ae7201a` equals the tree of `origin/main` (`5a0da3db`), the tree of the merge `959df055` equals its first parent, and the merge-base is `5a0da3db`. The diff against `main` holds this step only: 38 files with this report, 37 without it.

## 2. Test Changes (mechanical listing)

- New: `unlock_history_tests.rs` (19 tests); contracts `test_act17_memory_only_and_silent`, `test_act18_information_only`, `test_act15_the_service_wires_it_behind_the_switch`, `test_act19_setup_keeps_the_choice`.
- Removed or changed assertions: none. The two matches of the search are the text of the S2 ADR and a doc comment of `routes.rs`.
- New `ignore`, `should_panic` or tolerance: none. Inline test modules: none.
- Lists that only grow, each by the new item: the files of LMV16 (4 to 7), `REMOTE_FAMILY_SRC_DIRS` (11 to 12), `REMOTE_SOOS_DEPS` (15 to 16), RMC-S4, RBS-S6, `READ_PATHS` (10 to 11), the route tables of `routes_tests.rs` and `self_origin_tests.rs`. RTSR1 also gains the two locate routes that it did not name: stronger than before.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **No session.** Tailnet without a cookie, with a forged one, Funnel, `HEAD`, cross-site, another method. All refused before logind is read. The answer without a session is the same with the switch on or off, so a visitor does not learn whether the history is kept. The handler checks the session again. PASS.
- **Session extended.** `Touch::Keep` on both paths. PASS.
- **Answers.** `Cache-Control: no-store` like every answer, fixed error bodies, `503` after 2.5 s in all, never an old answer. Each request costs one logind read, as `/api/status` does, one at a time. PASS.
- **Unlock flow.** Before the call it reads a clock; after it, one short `std` mutex. It never takes the Tokio mutex of the readings. A failed clock gives 0 and no note. A refused call notes nothing; a timeout and the deadline do. No verdict reads the history. PASS.
- **Task.** Started only with the switch and `rp_id`. It is supervised and ends with the server like the other tasks. A poisoned mutex gives no note or `503`. A failed timer gives an ordinary pause of the same length, so no error can spin. Both descriptors close at the end of the pause and on cancel. PASS.
- **Daemon.** One short connection, 750 ms at most. An older daemon gets one probe at the start and one every 10 minutes from the task only. A cut request does not ask again. PASS.
- **Setup.** Kept as `true` or `false`, never added, never turned on, a bad value is dropped and named. PASS.

### Lost mode

- **A signed-in phone.** The daemon refuses faces, taps, keys, arrivals and the remote unlock, so openings after the arming have no method. The holder of a session can suspect lost mode. It is no proof: a password gives the same line. The other way round, an opening with a method practically excludes lost mode at that moment. The lock made by the arming is an event like any other, without a reason.
- **What is new compared with `main`.** A **session alone** now gives this sign, for up to 24 hours back. On `main` a phone needed a fresh passkey check: `POST /api/unlock` answers `403 unlock_disabled` while `unlock_enabled` is `true`, which points to lost mode or the kill switch. This concerns an unattended phone inside the 15 minutes, or a copied cookie.
- **A visitor without a session**: nothing new. An allowed tailnet login already sees the lock change live in `/api/status`.
- **A program of the account**: nothing new. It can already ask the daemon for the remote unlock permit, whose refusal names lost mode, or for the last way of opening.
- **A thief who holds the locked PC**: nothing. A thief who holds the phone: the case of the signed-in phone, no more.
- **Rules.** LMV14 to LMV16 and ADR 2026-12-23 hold: no new code reads the latch or the permit, the permit is still asked at one place, and the daemon answers the same bytes in every state. PASS.
- **Documents.** `Docs/REMOTE_COMPANION.md` section 2s and spec 2.4 state the limit truthfully. Since `8d92bb51` section 16 states it too, with the opposite sign and the fact that a session is enough.

### PAM Concurrency & Deadlines

- `crates/pam` and the daemon are not touched. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, index or unchecked arithmetic in the new production code. PASS.

### Test Integrity & Anti-Weakening

- The tests can fail: a refreshed session, a probe from a request, a second question after a cut, a note before the call, a reading with the switch off and an ordinary sleep in place of the kernel timer each break a named test. Rows ACT12 to ACT19, ACT24 and ACT25 name real tests and say what they test. Row RTSR1 does too since `8d92bb51`.
- Not proved by a test: a real sleep and waking. The walkthrough leaves it to step S6. Accepted.

### Memory, Bounds & Secrets

- No log, audit line, file, push, status, stream or `auth/state` field names an opening. No `Debug` on the runtime, the history or its view. The request line at `debug` names the route only, as for every route. 64 events, 24 hours, one session id. PASS.

### Supply Chain & Automation

- One new edge, to the workspace crate `soos-activity`. No external dependency, unit or workflow change. PASS.

### English-Only Policy

- No non-English text, personal path, address or private link in the added lines. One physical line per ADR. Walkthrough 497 is unique and no reference of this step still says 494. Sizes counted: `remote` 18,256 / 75,388 lines, `daemon` 19,862. PASS.

## 4. Detailed Findings & Action Items

BLOCKER, CRITICAL and MAJOR: none. **Open: none.** The findings of the first pass, all fixed in `8d92bb51` (line numbers of `959df055`):

1. **[MINOR, fixed]** `AI/VERIFICATION_MATRIX.md:3281` (RTSR1): the row says that `requires_tailnet_session` is true "exactly" for eight state-changing routes and "false for every read". This change makes it true for `Activity`, a read, and changes the test that the row names. The acceptance contract now contradicts its own evidence: somebody who follows the row would remove the protection of the history. Correction: add the two locate routes and the one read, `Activity` (GitHub #921, ACT12), and write "false for every other read".
2. **[SUGGESTION, fixed]** `AI/architect_spec_phone_activity.md:753` (section 16): the audit of the step that makes the sign visible to a phone has no line on lost mode. Correction: one row that refers to 2.4 and says that a session alone is enough, without a fresh passkey check, and that an opening with a method practically excludes lost mode at that time. The owner needs both for decision D.
3. **[SUGGESTION, fixed]** `tests/invariants/src/lost_mode_persistence_contract.rs:238` (LMV16): the list of files that must not read lost mode does not hold `activity_handlers.rs`, `unlock_history.rs` and `unlock_grant.rs`. The code is right today; adding them keeps it so.
4. **[SUGGESTION, fixed]** `crates/remote/src/server.rs:14` and `:1787`: both comments still say that the tailnet session is read on the "state-changing" routes only. Correction: "and the history".
5. **[SUGGESTION, fixed]** `Docs/REMOTE_COMPANION.md:3030`: "refreshed by each request" is no longer true for `GET /api/activity`.
6. **[SUGGESTION, fixed]** `Docs/IPC_PROTOCOL.md:688`: "once per unlock" leaves out the probe at the start and every 10 minutes while the daemon does not answer.

**Accepted remainder.** A question or a probe uses one of the two connections of the account for some milliseconds. If the camera view holds the other at that moment, an unlock from the phone can be answered `503` and must be repeated. The poll of the tap notice already has this effect.

## 5. Final Verdict

**VERDICT: APPROVED**
