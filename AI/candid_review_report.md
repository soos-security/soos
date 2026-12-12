# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/remote-view-indicator`
- **Base (merge-base)**: `89be36d9` (re-review after the rebase onto #780, which moved the daemon
  integration tests into `crates/daemon/tests/it/`; the previous review of the same change at
  merge-base `b0f0e433`, fingerprint `155af2b6...`, was APPROVED and its report commit dropped by
  the rebase)
- **Reviewed-Diff-Fingerprint**: `b6fd588b5d51e33be38dc2a556978aba810d00c2320c2c1c88810ab1c846ad07`
- **Audited Files**: `crates/protocol/src/types.rs`, `crates/protocol/tests/lock_state_tests.rs`,
  `crates/protocol/fuzz/fuzz_targets/decode_lock_state.rs`, `crates/protocol/fuzz/README.md`,
  `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/lock_state.rs`,
  `crates/daemon/tests/it/lock_state_board_tests.rs`, `crates/daemon/tests/it/lock_state_dispatcher_tests.rs`,
  `crates/daemon/tests/it/preview_remote_view_tests.rs`, `crates/lockstatus/src/{format,shared,view}.rs`,
  `crates/lockstatus/tests/{common/mod,lockstatus_client_tests,lockstatus_poll_tests,lockstatus_shared_tests,lockstatus_view_format_tests}.rs`,
  `crates/lock-widget/src/{font,layout,palette,render,scene}.rs`,
  `crates/lock-widget/tests/{lock_widget_render_tests,lock_widget_scene_tests}.rs`,
  `tests/invariants/src/lock_state_contract.rs`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/378_remote_view_indicator.md`, `Docs/{DAEMON,IPC_PROTOCOL,LOCKSCREEN_WIDGET,REMOTE_COMPANION}.md`

## 1. Executive Summary

The change adds a device-wide "remote view" flag to the read-only lock-state channel (GitHub #763,
first slice). The protocol change is a strict trailing bool byte (bounded, 12 -> 13 bytes), the PAM
module does not use `LockStateResponse` and is unaffected, the flag is raised at exactly one call
site after every admission check and before any frame is read, it is answered only beside the
seat-checked snapshot (neutral answers carry `false`), and the widget/lockstatus consumers are
panic-free and bounded. No CRITICAL or MAJOR finding. Three MINOR items (an overstated "never lags"
claim in the docs, a stale branch name in the ADR/walkthrough, a garbled commit body line) and two
suggestions.

Rebase check (after #780): the diff is the same 32 files and +980/-76 lines as before, the three
daemon suites are edited in their moved files under `crates/daemon/tests/it/` (registered as
modules in `tests/it/main.rs`), nothing is re-created at the old `crates/daemon/tests/*.rs` paths,
the added hunks introduce no `mod common;`, `include_str!` or `#[path]` that would break the
one-binary layout, the matrix citations use the `soos-daemon::<file stem>::<test>` form that the
existing rows keep after #780, and the AI records hold one ADR and one row per RVI/LKS ID (no
duplicates).

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Removed/changed assertions: exactly one, `assert_eq!(LOCK_STATE_RESPONSE_MAX_PAYLOAD, 12)` ->
  `13` in `crates/protocol/tests/lock_state_tests.rs` (`test_lks_response_payload_is_bounded`, LKS2).
  Justified contract migration: ADR 2026-12-12 "On-Screen Remote View Indicator" item (2) and
  matrix RVI1 add one byte. The bound stays tight: the same test now encodes the maximum frame with
  `remote_view: true` and `u64::MAX` and asserts it equals the constant; the loop also encodes with
  `remote_view: true`, so the worst case is still exercised.
- `tests/invariants/src/lock_state_contract.rs` (LKS14): the pinned field list grows from
  `version, state, sequence` to add `remote_view`. Justified by the same ADR item (2); the
  forbidden-word scan over field names is untouched, so a score/frame/session field still fails.
- Other edits to existing tests only add `remote_view: false` to struct literals
  (`tests/it/lock_state_dispatcher_tests.rs`, `lockstatus_poll_tests.rs`, protocol tests):
  compile-only, no assertion changed.
- No new `#[ignore]`, `should_panic`, tolerance or epsilon. No inline test module touched.
- New tests (RVI1-RVI7) can fail against plausible wrong implementations: bytes 2..=255 must not
  decode, the former 3-field payload must be refused (not read as `false`), local/refused/no-pipeline
  previews must not set the flag, an unavailable cache record with the marker is a miss, and the
  invariant pins the single guarded call site and the neutral `false`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: decode a 13-byte answer with an old client -> strict codec rejects the trailing byte ->
  client shows Unavailable, which renders Idle. Fail-closed, documented in the ADR (same package).
  PASS.
- Tried: decode an old 12-byte answer with a new client -> truncation error, not `false`
  (asserted by RVI1). PASS.
- Tried: out-of-order stamps (`now_ns` taken before the limiter `await`) -> `mark_remote_view`
  keeps the max, `remote_view_active` uses `saturating_sub`, so a reader earlier than the stamp
  reads `true`. PASS.
- Tried: a request refused by `[preview] remote_view = false`, seat check, placement, quota, or with
  no pipeline -> all return before `dispatcher.rs:2389`. PASS.
- Tried: the remote viewer suppressing the indicator -> the stamp is set by the daemon on every
  admitted `RemoteCompanion` request, independent of anything the viewer controls; origin comes
  from the peer's cgroup, not from the request. Hold 5 s covers 5 frame intervals at the 1 fps
  minimum (`MIN_CAMERA_FPS = 1`) and stays below the 10 s idle timeout. PASS.
- Tried: "cannot lag the first frame" -> the daemon flag is raised before `latest_frame()`, but the
  on-screen indicator follows the poll loop (default 500 ms, up to 2000 ms, plus the 250 ms shared
  cache), so a first frame can reach the viewer up to about 2.25 s before the line appears. Inherent
  to a polled channel; the docs overstate it. FINDING (MINOR 1).
- Scope: the unlocked-session indicator (`soos-gui`/notification) requested by #763 is explicitly
  deferred as slice (c) in the ADR. Acceptable as a first slice provided #763 stays open
  (SUGGESTION 2).

### PAM Concurrency & Deadlines
- `crates/pam` does not reference `LockStateResponse` or the lock-state request; no PAM code changed.
  PASS.

### Panic Safety & Fail-Closed
- Daemon: no `unwrap`/`expect`/indexing added; `send_if_modified`/`borrow` on the watch channel
  cannot panic. Neutral paths (clock error, no seat, session-check timeout) carry `false`. PASS.
- Widget: `Canvas::text` checks finite inputs, skips unknown glyphs, clips to `clip` intersected
  with the canvas bounds; `remote_top` derives from saturating integer math. Every character of
  "Remote camera view" has a glyph except the space, which is skipped as before. Scene repaint is
  triggered: the poller de-duplicates on full `LockView` equality (includes `remote_view`) and
  every received view sets `draw_requested`. PASS.
- Lockstatus: `decode_record` slice-pattern match, no indexing. PASS.

### Test Integrity & Anti-Weakening
- See section 2. PASS.

### Memory, Bounds & Secrets
- Payload bound 13 bytes, far under `MAX_MESSAGE_SIZE`; fuzz target and README updated to 13.
- Cache: longest record 91 bytes < `MAX_CACHE_BYTES` (128); an extra/wrong field or a marker on an
  unavailable record is a miss; an old record without the marker still decodes. PASS.
- Widget area grows (`bottom = remote_top + line_h + margin`), clamped with `.min(width/height)`;
  SHM buffers are sized by the surface, not the widget rect, so no buffer size change is needed. PASS.
- No leak to non-seat users: the flag is computed only in the seat-checked branch
  (`dispatcher.rs:2153-2160`). It carries no UID, path, passkey or timestamp. Device-wide scope for
  other seat users is an explicit ADR decision (item 4). PASS.
- `--watch` JSON unchanged (GNOME extension key set). PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` change. N/A.

### English-Only Policy
- All code, comments and docs in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/DECISIONS.md` (ADR "On-Screen Remote View Indicator", item 3),
  `AI/walkthroughs/378_remote_view_indicator.md:37`, `crates/daemon/src/dispatcher.rs:2386-2388`:
  "the indicator never lags the view" is only true of the daemon snapshot. The rendered indicator
  lags by one poll interval (500 ms default, 2000 ms max) plus up to `CACHE_FRESH_MS` (250 ms), so
  the first frame can be seen remotely before the line is drawn. Reword to "the snapshot flag is
  raised before any pixel is read; the screen shows it within one poll interval".
- **[MINOR]** `AI/DECISIONS.md` (same ADR), `AI/walkthroughs/378_remote_view_indicator.md:4`: branch
  named `feat/remote-view-indicator-slice`, the actual branch is `feat/remote-view-indicator`.
- **[MINOR]** HEAD commit body (`1b76f4eb`): the first paragraph is missing a line (unclosed
  parenthesis after "Q3 a;" runs into "lock-state snapshot for every admitted ..."). Fix the PR
  description used for the squash merge.
- **[SUGGESTION]** Upgrade skew: a long-running old `soos-lockstatus --watch`/`soos-lock-widget`
  reads Unavailable (Idle) after the daemon upgrade until restarted. Fail-closed and documented;
  consider mentioning the restart in the packaging notes.
- **[SUGGESTION]** Do not let the PR auto-close #763: the unlocked-session indicator and the
  `--watch` key remain open.

## 5. Final Verdict

**VERDICT: APPROVED**
