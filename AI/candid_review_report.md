# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/gui-pause-and-remote-restart` (GitHub #550, review finding GUI-05; GitHub #549, review finding GUI-04)
- **Base (merge-base)**: `b710a0f0`
- **Reviewed-Diff-Fingerprint**: `71d4f594e03e95a4a27b832ade45fc969643e09906417b5902102b79a4bddf33`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/329_gui_daemon_pause_lifetime.md`,
  `AI/walkthroughs/330_gui_remote_pending_restart.md`, `Docs/GUI_APPLICATION.md`,
  `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/daemon_pause.rs`,
  `crates/gui/src/feature_control.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/onboarding.rs`,
  `crates/gui/src/onboarding_view.rs`, `crates/gui/tests/daemon_pause_lifetime_tests.rs`,
  `crates/gui/tests/onboarding_feature_tests.rs`, `crates/gui/tests/onboarding_view_tests.rs`,
  `crates/gui/tests/remote_pending_restart_tests.rs`

## 1. Executive Summary

The diff is confined to `soos-gui` and documentation. #550: a new pure state machine
`soos_gui::daemon_pause::DaemonPauseGuard` remembers a `PauseDaemon` submitted by this session and
holds a window close (`ViewportCommand::CancelClose`) behind a "Resume soos-daemon?" modal with
"Resume and close" (submits exactly `ResumeDaemon`, closes only after `DaemonResumed(Ok)`), "Keep
paused and close" and "Cancel"; `FeatureSnapshot::with_daemon_state` makes face unlock, presence
auto-unlock and the camera view show `Paused` instead of `On` while the monitor reports the daemon
stopped. #549: `SystemFeatureExecutor` keeps an in-memory `CLOCK_MONOTONIC` mark of a `remote.toml`
write whose restart is unconfirmed; while it holds, probes report `RemoteConfigState::Unconfirmed`
(remote rows show "Unknown"), and the mark is cleared by a stopped/failed/auto-restarting unit or a
main process started after the write (`ExecMainStartTimestampMonotonic`), or by a successful retry.
No PAM, daemon, IPC, protocol or dependency change. No CRITICAL or MAJOR finding. Re-review after commit `d8a8a9ad`, which renamed the
`remote-pending-restart` rows from `RPR1`–`RPR9` to `GRR1`–`GRR9` in the matrix, walkthrough 330
and the `remote_pending_restart_tests.rs` doc comments (comment-only in the test file; no code or
assertion change). The ID-collision MINOR is resolved; one MINOR, one suggestion and one
out-of-scope observation remain.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/gui/tests/daemon_pause_lifetime_tests.rs` (new),
  `crates/gui/tests/remote_pending_restart_tests.rs` (new),
  `crates/gui/tests/onboarding_feature_tests.rs`, `crates/gui/tests/onboarding_view_tests.rs`.
- Removed or changed assertions / `#[test]` / `proptest!` / `should_panic` lines: **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` changes: **none**.
- `onboarding_feature_tests.rs` (1 line) and `onboarding_view_tests.rs` (2 lines) only add
  `daemon_running: None` to `FeatureSnapshot` struct literals: a setup-field addition required by
  the new public field, with the value that preserves the previous behavior (`None` = unknown,
  never `Paused`). No assertion touched. Allowed.
- The GRR8 row asserts that the pre-existing contracts OBT12, OBT24 and GAK5 stay unchanged; their
  test files are not in the diff, confirmed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Scenario: close with no pause by this session → `close_requested` in `Idle` returns `Close`
  without `CancelClose`. PASS (`test_550_close_without_a_pause_by_this_session_is_immediate`).
- Scenario: Polkit dialog for the pause still open when the window is closed → `pause_pending`
  holds the close and asks. PASS.
- Scenario: stale `Active` probe right after `DaemonPaused(Ok)` → `stopped_seen_since_pause` is
  reset on `DaemonPaused(Ok)` and only set by a non-`Active` state observed after it, so a stale
  `Active` cannot release the close; a daemon started elsewhere after a seen stop releases it.
  PASS (GDP7 tests).
- Scenario: "Resume and close" while the pause task is still in flight → `TaskRunner::submit`
  refuses (one in-flight task), `submit_failed` returns to `Asking` with the error; the window
  stays open. Safe (fail toward asking). PASS.
- Scenario: pause fails or header resume succeeds while the question is shown → `record` moves
  `Asking` to `Closing`, `take_close` fires exactly once. PASS.
- Scenario: Escape / backdrop click on the modal → mapped to `Cancel`, never to close. PASS.
- Scenario: every `PauseDaemon` path → the header is the only producer and all submissions go
  through `SoosApp::submit_task`, which calls `note_submitted` after the runner accepted it; every
  outcome passes through `pause_guard.record` before dispatch. PASS.
- Scenario: `Paused` must not change the switch semantics → `configured_on` maps `Paused` to
  `Some(true)`, so the switch shows on and turns the feature off; `Paused` only replaces `On` for
  the three daemon-backed features and only when `daemon_running == Some(false)`. PASS.
- Scenario (#549): clock read fails → mark `u64::MAX`, only a stopped unit clears it (fail toward
  "Unknown"). Start timestamp `0`, missing, negative, overflowing or unparsable → mark kept.
  `ActiveState` unknown or the read failing → mark kept. Main process started after the write →
  cleared. Both timestamps are host `CLOCK_MONOTONIC` microseconds. PASS.
- Scenario: already-off switch with a mark → `try-restart` retried without rewriting the file;
  without a mark → no command runs (unchanged). PASS.
- Scenario: `Unconfirmed` routing → off routes to `DisableRemote`, on stays a shown command; the
  camera-view "on" route treats `Unconfirmed { camera_view: true }` like confirmed keys. PASS.
- Traceability: the new component uses `GRR1`–`GRR9` (renamed in `d8a8a9ad`); no other component
  uses the `GRR` prefix and the matrix has no duplicated row ID. RESOLVED.
- MINOR (UX): an `Unconfirmed` remote row shows the generic text "The current state could not be
  read." under "Unknown", although the file was read and only the restart is unconfirmed. See §4.
- Note: the #549 mark lives in the executor, so it does not survive a `soos-gui` restart; a new
  session shows the file value again. Within the reviewed scope ("next probe and every later
  probe", reopened tour) this matches GRR2; recorded as a known limit, not a finding.

### PAM Concurrency & Deadlines

- Scenario: any change under `crates/pam` or the PAM IPC path → none in the diff. The new
  `systemctl --user show` read reuses `USER_SYSTEMCTL_TIMEOUT` and `MAX_UNIT_SHOW_BYTES` (3 s,
  1 KiB; `test_549_start_read_is_bounded`). PASS.

### Panic Safety & Fail-Closed

- Scenario: production `unwrap`/`expect`/indexing → none; the new `Mutex` uses
  `unwrap_or_else(PoisonError::into_inner)`; `monotonic_now_us` uses checked conversions and
  arithmetic. PASS.
- Scenario: any path to an authentication `Allow` → the diff only changes GUI display and the
  window lifetime; no authorization decision is touched. Every failure keeps the more cautious
  state (close held, row "Unknown"). PASS.

### Test Integrity & Anti-Weakening

- Scenario: a weakened or deleted existing assertion → none (§2). PASS.
- Scenario: new tests pass against a plausible wrong implementation → the guard tests cover the
  stale-`Active` and earlier-stop cases that a naive "daemon is Active ⇒ close" would fail; the
  #549 tests use a fake runner that returns old, equal, `0` and later start timestamps and check
  both the mark and the exact call sequence. GDP5 is a source-text check of `app.rs` wiring
  (weaker by nature, but complementary to the pure state-machine tests). PASS.

### Memory, Bounds & Secrets

- Scenario: unbounded read or new file write → the only new external read is bounded (above); no
  new file is written (`remote.toml` keeps the existing atomic user-file write). No frame,
  embedding, credential or key value is logged or shown; the modal shows only the runner's error
  string. PASS.

### Supply Chain & Automation

- Scenario: new dependency or feature → none in the diff; `nix` with the `time` feature is already
  enabled for `soos-gui` on the base. No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or
  `.githooks/` change. PASS.

### English-Only Policy

- Scenario: non-English text in code, comments, UI strings, docs or commit subjects → none
  found. PASS.

### Documentation Duplicates

- `AI/DECISIONS.md`: the diff adds exactly one entry (#550); no duplicate introduced. Out of scope:
  `origin/main` already holds two identical "[2026-12-03] Escalating Face Back-off and Removal of
  the PAD Oracles" entries (lines 188 and 190), not introduced by this diff.
- `AI/VERIFICATION_MATRIX.md`: the GDP1–GDP7 and GRR1–GRR9 components each appear once; walkthrough
  numbers 329 and 330 are free on `origin/main`; no row ID is duplicated.

## 4. Detailed Findings & Action Items

- **[MINOR — RESOLVED in `d8a8a9ad`]** `AI/VERIFICATION_MATRIX.md:3863` — the
  `remote-pending-restart` rows reused the `RPR1`–`RPR9` IDs of `remote-passkey-reach`; they are
  now `GRR1`–`GRR9` in the matrix, walkthrough 330 and the test doc comments.
- **[MINOR]** `crates/gui/src/onboarding_view.rs` (`(FeatureState::Unknown, _)` arm) — for
  `RemoteConfigState::Unconfirmed` the row says "The current state could not be read."; a
  dedicated line such as "soos-remote has not restarted since the last change; turn it off again
  to retry the restart." would tell the owner what to do.
- **[SUGGESTION]** The matrix component headers and the ADR still name the pre-grouping branches
  `fix/gui-daemon-pause-lifetime` and `fix/gui-remote-pending-restart`; harmless, but the grouped
  branch is `fix/gui-pause-and-remote-restart`.

## 5. Final Verdict

No CRITICAL or MAJOR finding. Test integrity holds (setup-field additions and doc-comment ID
renames only).

**VERDICT: APPROVED**
