# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/daemon-admission-limits`
- **Base (merge-base)**: `168cc20`
- **Reviewed-Diff-Fingerprint**: `f195eeaa3c8ff13bb59004416fbb24e1e942110c35319adc42b3d13355443471`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_daemon_admission_limits.md, AI/auditor_constraints_daemon_admission_limits.md, AI/tester_contract_daemon_admission_limits.md, AI/walkthroughs/266_daemon_admission_limits.md, Docs/DAEMON.md, Docs/EVIDENCE_STORE_CRATE.md, Docs/IPC_PROTOCOL.md, Docs/PAM_MODULE.md, Docs/REMOTE_COMPANION.md, crates/daemon/src/{dispatcher,event_gate,lib,limits,log_throttle,session_policy,shutdown,subordinate_ids}.rs, crates/daemon/src/presence/logind.rs, crates/daemon/tests/{admission_limits,event_camera_order,event_gate,log_flood,log_throttle,session_scope,subordinate_ids}_tests.rs, crates/evidence-store/src/{lib,store}.rs, crates/evidence-store/tests/cap_headroom_tests.rs, crates/pam/src/{ipc,lib}.rs, crates/pam/tests/request_before_conversation_tests.rs

## 1. Executive Summary

Rebind after rebasing onto `origin/main` `168cc20`, which adds only #662 (batch 5: `crates/remote`
owner reachability and docs; no daemon, PAM or evidence-store code). The previously approved diff
(`git diff 488bcf1 a7c36b2`, fingerprint `8d680d1e…`) and the rebased diff (`git diff 168cc20 HEAD`),
both excluding the two report files and context, hunk, index, header and blank-only lines, are
identical (3817 changed lines each, `diff` empty). `AI/DECISIONS.md` carries the batch 12 ADR once,
in its latest form (matrix DAL1–DAL16), the batch 5 ADR once, and no blank line between entries;
`AI/VERIFICATION_MATRIX.md` gains only the `daemon-admission-limits` section, once, after a blank
line. `cargo fmt --all --check` passes. The findings below are carried over unchanged from the
approved review.

Re-review after commit `8562d20`, which addresses the previous CHANGES_REQUESTED (MAJOR #521
journal flood; MINOR blocking I/O on async workers; MINOR seat scan under the `event_gate`
mutex). The full diff against `488bcf1` was re-read. Every `info!`/`warn!`/`error!` on the
dispatcher request path was enumerated: each line a peer can cause without a reserved attempt
of an enrolled account now goes through the dispatcher-wide `LogThrottle`, the per-response
line is `debug`, and the security outcome lines (Allow consensus, spoof veto, no-consensus,
aborted, evidence capture) are unthrottled and bounded by the attempt or event quota. The
`/etc/subuid` examination and the event seat scan run on the blocking pool with bounded waits,
and a late or failed seat scan denies. No CRITICAL or MAJOR finding remains.

## 2. Test Changes

- Test files touched (all new, `git diff --diff-filter=M` lists no modified test file):
  `crates/daemon/tests/{admission_limits,event_camera_order,event_gate,log_flood,log_throttle,session_scope,subordinate_ids}_tests.rs`,
  `crates/evidence-store/tests/cap_headroom_tests.rs`,
  `crates/pam/tests/request_before_conversation_tests.rs`.
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): none.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none. `tests/invariants` (RSH-S3) is not in the diff.
- DAL16 (`log_flood_tests.rs`) floods wrong-version, stale-deadline, UID-mismatch and
  rate-limited `Auth` requests (480 one-shot connections) at `INFO` and counts every level; it
  would fail against the previous commit (unthrottled "Rendered authentication response"),
  and asserts the Allow and spoof outcome lines survive a spent budget. Ran locally: pass.
  The other new daemon test targets also pass (35 tests).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Grep of every tracing macro in `dispatcher.rs`: unthrottled `info`/`warn` lines remaining on
  the request path are (a) after the attempt reservation of an enrolled template (camera not
  ready, aborted, no consensus, Allow, preemption, spoof evidence), bounded by the per-UID
  attempt quota (subordinate UIDs cannot be enrolled); (b) event processing and evidence store
  lines, after `EventGate::admit` (5 per 10 s per account, one key for all subordinate UIDs);
  (c) clock-failure lines, not client-triggerable; (d) the remote-companion first-preview-frame
  `info`, once per connection, behind `remote_view`, local seat, placement and the per-UID
  preview limiter. Status and LockState paths log at `debug` only. `session.rs` warnings
  concern a missing or unreadable sessions directory (system state). PASS.
- `serve_connection` replaces the accept loop's unthrottled "Connection handler finished with
  error". PASS.
- Subordinate account classification, bucket key `u32::MAX`, reserve refusal and permit release
  by key: unchanged since the previous review. PASS.
- Event seat check: the gate closure only records the UID and returns `true`; the dispatcher
  then overrides the result to `NoLocalSeatSession` unless the blocking scan returns
  `Ok(Ok(true))` within 250 ms. A late scan's result is discarded. Root peers never set
  `seat_check` (the privileged path skips the predicate), matching the gate. The quota is
  consumed before the seat result, as before (only the reporting account's own quota). PASS.

### PAM Concurrency & Deadlines
- `on_connected()` now runs after `write_all_before_deadline`; still inside the cumulative
  deadline, no Tokio, no threads, no new blocking call, no password on IPC. DAL6 tests the
  order and the absent-daemon case. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing added in production code (grep of added lines outside
  tests); poisoned mutexes recovered with `PoisonError::into_inner`. No new path to `Allow` or
  `PAM_SUCCESS`; a failed `spawn_blocking` or a timeout denies (seat) or keeps the last
  published ranges (subuid). PASS.

### Test Integrity & Anti-Weakening
- Only additions; no existing assertion changed; RSH-S3 untouched. PASS.

### Memory, Bounds & Secrets
- `LogThrottle` state is three scalars; `suppressed` saturates. Subuid read bounded (64 KiB,
  1024 ranges); user record bounded (16 KiB, 1024 IDs). Lines carry UIDs, counts, reason codes
  and error kinds only; no frame, embedding or credential. PASS.

### Supply Chain & Automation
- No `Cargo.*`, workflow, hook or script change. PASS.

### English-Only Policy
- No non-English text in the added lines; code, docs and commit messages are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dispatcher.rs` (`subordinate_ranges`) — the cache is not primed
  at start-up and, while it is stale, every concurrent connection spawns its own examination
  (serialized on the source mutex, one `stat` each). Before the first successful examination,
  or if it exceeds 250 ms, subordinate UIDs are counted as separate accounts (admission only,
  never authentication). Low impact (root-owned local file); consider priming the source at
  daemon start and single-flighting the refresh.
- **[MINOR]** `crates/daemon/src/dispatcher.rs` (`handle_preview_request`) — the preview
  `has_local_seat_session` directory scan still runs inline on a Tokio worker (not under a
  mutex, behind the authorization policy). Pre-existing pattern; bounded.
- **[MINOR]** (carried over) `crates/daemon/src/session_policy.rs` (`sessions_of_user`) — the
  user-manager rule trusts `/run/systemd/users/<uid>` `SESSIONS=`; a short window where a new
  remote session file exists before the user record is rewritten is not seen.
- **[SUGGESTION]** The rejection throttle is dispatcher-wide, so a flood also hides other peers'
  rejection lines (counted in `suppressed`); this residual is recorded in the ADR.
- Commit messages: `git log 488bcf1..HEAD --format=%B | grep -c 'Closes #558'` = 0.

## 5. Final Verdict

**VERDICT: APPROVED**
