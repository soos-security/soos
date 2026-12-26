# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/unlock-history`
- **Base (merge-base)**: `aadbf9dd`
- **Reviewed-Diff-Fingerprint**: `6cc63c71966957a2573a74d37cd41c7b23f493620c75b607d29426e8a0338766`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/494_unlock_history.md`, `Cargo.lock`, `Docs/ACTIVITY_CRATE.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/Cargo.toml`, `crates/remote/src/config.rs`, `crates/remote/src/daemon_request.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/src/routes.rs`, `crates/remote/src/server.rs`, `crates/remote/src/server/activity_handlers.rs`, `crates/remote/src/unlock_grant.rs`, `crates/remote/src/unlock_history.rs`, `crates/remote/tests/common/harness.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/owner_reachability_tests.rs`, `crates/remote/tests/it/routes_tests.rs`, `crates/remote/tests/it/self_origin_tests.rs`, `crates/remote/tests/it/tailnet_session_tests.rs`, `crates/remote/tests/it/unlock_history_tests.rs`, `scripts/install_remote.sh`, `scripts/setup.sh`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/phone_activity_contract.rs`, `tests/invariants/src/remote_battery_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`
- **Read only for how S3 uses them (steps S1 and S2, reviewed before)**: `crates/activity/src/lib.rs`, `crates/admission/src/unlock_grants.rs`, `crates/daemon/src/dispatcher.rs`, `crates/protocol/src/types.rs`. The other files of S1 and S2 in the diff were not audited again.

## 1. Executive Summary

The diff against `origin/main` stacks three steps of GitHub #921 P2. This report reviews step S3: the readings, the `unlock_history` switch, the client of the daemon's question and `GET /api/activity` in `soos-remote`, read at `9ef145e2`.

No BLOCKER, CRITICAL or MAJOR defect was found. The route needs a web session on both paths and never extends it, the switch really stops everything, the unlock flow only writes to the history after `UnlockSession` was sent, and no new code writes a log or a file.

The first pass, at `9ef145e2`, approved the change with four MINOR findings and six NIT. All ten were corrected in `3538ebe9`, and a second pass read that commit line by line. It changes documents and comments only: no line of code, test or script differs. Every correction is right. Two small NIT remain (section 4); neither blocks.

**Both passes were made by reading only.** The reviewer compiled nothing, ran no test and did not run Layer 1 (`scripts/candid_review.sh`). The statement that the tests were written first and the processor and memory figures of the walkthrough were not checked.

**Results given by the author, not checked here:**

- At `9ef145e2`: format and clippy clean on the whole workspace. Full test gate with 4 failures: `test_camera_device_path_uses_stable_by_id`, which depends on the cameras of that PC and is known on main, and three Ctrl+C tests of `setup_screen_contract`.
- The three Ctrl+C tests passed in a later full run of `soos-invariants` in the foreground, on the corrected text (1,756 passed). The author explains the failures by the gate having run as a background job, where SIGINT is ignored. This is not proven.
- 27 planted defects, all caught after two tests and one contract were strengthened.
- The full workspace gate was not run again after the corrections.

## 2. Test Changes (mechanical listing)

- New test file: `crates/remote/tests/it/unlock_history_tests.rs` (19 tests). New contracts: `test_act17_memory_only_and_silent`, `test_act18_information_only`, `test_act15_the_service_wires_it_behind_the_switch` in `phone_activity_contract.rs`, `test_act19_setup_keeps_the_choice` in `setup_deps_contract.rs`.
- Removed or changed assertions in the whole patch: none. The only match of the search is a doc comment of `routes.rs`.
- New `ignore`, `should_panic` or tolerance: none. Inline test modules: none.
- Lists that only grow, each by the new item: RMC-S4, `REMOTE_FAMILY_SRC_DIRS` (11 to 12), RBS-S6, SPL2 `REMOTE_SOOS_DEPS` (15 to 16), the route tables of `routes_tests.rs`, `self_origin_tests.rs` and `owner_reachability_tests.rs` (10 to 11). RTSR1 gains `Activity` and also the two locate routes that no list named: stronger than before.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Reading without a session.** Tailnet without a cookie or with a forged one, Funnel, `HEAD`, a query string (removed by the head parser before the route is found), another site, and no `rp_id`. The dispatcher refuses at `server.rs` in `handle_connection` through `requires_tailnet_session` and `is_funnel_public`; the handler refuses again (`activity_handlers.rs`), and answers `passkeys_not_configured` without `rp_id`. PASS.
- **Session extended by a request.** `Touch::Keep` on both paths; `WebSessions::validate` changes `last_used` for `Refresh` only. PASS.
- **Switch off or no `rp_id`.** `with_unlock_history` drops the wiring without `rp_id`; `Shared.history` is then `None`, so no task is spawned, no timer is made and no socket is opened. The constructors do no I/O. PASS.
- **Unlock flow.** Before the call it reads the clocks only; after it, one `std::sync::Mutex` that is never held over an await, on a current-thread runtime. The Tokio mutex of the readings is never taken by `unlock_flow`. A call that logind refused notes nothing; a timeout and the deadline do. PASS.
- **Starvation.** The Tokio mutex is fair and each request leaves the queue after 2.5 s at most, so the task waits less than the 20 s that break a watch. PASS.
- **Cut request.** The question is used up before it leaves; the clone of the connection and the locks are released on cancel. That unlock keeps no method, as written in the spec. PASS.
- **Probe.** One at the start, then after 10 minutes awake, from the task only. `Closed`, `Io` and `Protocol` on a probe leave the state "does not answer"; the answer of a probe is thrown away. A valid refusal counts as an answer. PASS.
- **True answers.** The clocks are sampled after the reading, in the same turn, so no answer mixes two readings. The daemon's yes is dated before the act and joined by the window of S1. An own yes is joined whether the reading comes before or after the end of the call. PASS.
- **Setup.** User file, managed file, second run, bad value and absent key were followed in `parse_user_remote_config`, `classify_remote_config` and `carried_value`. The key is kept as `true` or `false`, a bad value is dropped and only its key is named, a doubled key is dropped, and nothing adds it. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched by S3. The question uses one short connection, at most 750 ms, under the limits that exist. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, index or unchecked arithmetic in the new production code. A poisoned mutex or a failed clock gives `503` or no note. A panic in the task would end the service (`TaskPanicked`) and systemd would restart it, like the other supervised tasks; no reachable panic was found. PASS.

### Test Integrity & Anti-Weakening

- The tests can fail: a probe from a request, a second question after a cut, a refresh of the session, a note before the call, a reading with the switch off, and an ordinary sleep in place of the kernel timer each break a named test. PASS.
- Not proved by a test: a real sleep and waking. The tests wake the task by hand and measure the timer awake. The walkthrough leaves it to step S6. Accepted.

### Memory, Bounds & Secrets

- **Timer.** `timerfd_create` on `CLOCK_BOOTTIME`, non-blocking and close-on-exec. The pipe receiver of Tokio owns a duplicate, registers it with epoll and waits; nothing is read. The timer is one-shot and new at each pause, so it cannot spin. Both descriptors close at the end of the pause and on cancel. A timer that ends before the registration is reported at once by epoll. On any error an ordinary pause of the same length follows. `@system-service` contains `@timer`, so the filter of the unit allows it. PASS.
- **Journal and disk.** No log, audit line or file in the client, the runtime, the route and `note_own_unlock`. The start warning holds no time of a lock. PASS. The lines that the daemon itself can write are now named exactly (finding 2).
- Bounds: 64 events, 24 hours, one session id. PASS.

### Supply Chain & Automation

- One new edge, to the workspace crate `soos-activity`. No external dependency, unit or workflow change. PASS.

### English-Only Policy

- No non-English text, personal path, address or private link in the added lines. PASS.

## 4. Detailed Findings & Action Items

BLOCKER, CRITICAL and MAJOR: none.

**Findings of the first pass, all fixed in `3538ebe9`:**

| # | Severity | Place | Defect | Status |
|---|---|---|---|---|
| 1 | MINOR | `crates/remote/src/server.rs` | The doc comment of `with_battery` was cut in two by `with_unlock_history` | Fixed: both comments are whole |
| 2 | MINOR | `Docs/REMOTE_COMPANION.md` 2s, spec 2.4 and 5.3, ADR of S2 | Wrong journal line for a refused question, and a pause that does not always happen | Fixed. Checked against `crates/daemon/src/dispatcher.rs`: "Non-Auth message on the auth-reserved connection" (line 1290) with the reserve free, "Connection limit reached" (line 990) when it is taken too, and no pause in that case |
| 3 | MINOR | `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md` | `unlock_history` missing from the two lists of settings that setup keeps | Fixed |
| 4 | MINOR | `AI/ARCHITECTURE.md`, row Status | No word of the reading every 5 s nor of the read that needs a session | Fixed |
| 5 | NIT | `Docs/REMOTE_COMPANION.md`, stolen cookie | The cookie also reads the history | Fixed |
| 6 | NIT | `Docs/REMOTE_COMPANION.md`, tailnet reads | Ambiguous sentence | Fixed |
| 7 | NIT | `Docs/REMOTE_COMPANION.md` 2s, ADR of S3 | The daemon replaced by an older one was left out | Fixed |
| 8 | NIT | Spec, section 16 | "no `Debug` on what holds times" was not exact | Fixed |
| 9 | NIT | `crates/remote/src/daemon_request.rs` | The fourth user was not named | Fixed |
| 10 | NIT | `AGENTS.md` | Old size of `remote` | Fixed: 18,256 / 75,350 lines counted, ~18,260 / ~75,350 written, margin about 1,740 |

**Still open, optional:**

- **[NIT]** `AGENTS.md`, Crate Granularity — the new size of `remote` stands under "Today (2026-12-19 ...)", but it was counted on 2026-12-26. The one of the daemon carries its own date. Correction: add "on 2026-12-26".
- **[NIT]** `AI/walkthroughs/494_unlock_history.md:36` — "18,255 now" is 18,256 since the corrections added one comment line. Correction: "about 18,260", or nothing.

**Over-engineering.** Little to remove. `UnlockGrantError::Io` and `::Protocol` are never told apart by the service and could be one variant (about 4 lines); keeping them follows `tap_notice.rs`. The second session check of the handler is a deliberate second lock.

**Accepted remainder.** A question or a probe uses one of the two connections of the account for some milliseconds. If the camera view holds the other at that moment, an unlock from the phone can be answered `503` and must be repeated. The poll of the tap notice already has the same effect every 5 s, and a question leaves only when the PC was just seen open.

## 5. Final Verdict

**VERDICT: APPROVED**
