# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/remote-view-indicator-unlocked`
- **Base (merge-base)**: `c037ec4c` (rebased onto origin/main after #784, #786 and #788; the daemon change remains the single `dispatcher.rs` comment; the `Docs/REMOTE_COMPANION.md` hunk applies cleanly next to the #786 text; code, test and Docs hunks verified identical to the pre-rebase diff; ADR item (9), RVI8-RVI11 and walkthrough 382 each present once)
- **Reviewed-Diff-Fingerprint**: `d6e63d798c6139971e55f5d7f35850f82d2fee8a66bcbb6def656f02887516a5`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/378_remote_view_indicator.md, AI/walkthroughs/382_remote_view_indicator_unlocked.md, Cargo.lock, Docs/GUI_APPLICATION.md, Docs/LOCKSCREEN_WIDGET.md, Docs/REMOTE_COMPANION.md, crates/daemon/src/dispatcher.rs, crates/gui/Cargo.toml, crates/gui/src/app.rs, crates/gui/src/app/capture.rs, crates/gui/src/lib.rs, crates/gui/src/remote_view.rs, crates/gui/tests/remote_view_indicator_tests.rs, crates/lockstatus/src/args.rs, crates/lockstatus/src/format.rs, crates/lockstatus/src/lib.rs, crates/lockstatus/src/main.rs, crates/lockstatus/src/poll.rs, crates/lockstatus/tests/lockstatus_cli_tests.rs, crates/lockstatus/tests/lockstatus_poll_tests.rs, crates/lockstatus/tests/lockstatus_view_format_tests.rs, tests/invariants/src/lock_state_contract.rs

## 1. Executive Summary

Second slice of GitHub #763. `soos-lockstatus --watch --remote-view` adds an opt-in fourth JSON key
`remote_view`; plain `--watch` is byte-for-byte unchanged (the `Base` key tuple carries
`with_flag && view.remote_view`, which is constantly `false`, so a flag change alone writes no line).
`soos-gui` gains `RemoteViewMonitor`, a named background thread polling through the coordinated
`soos_lockstatus::poll::Poller` every 1 s and publishing an `AtomicBool`; `render_notices` draws an
amber Warning banner first while it is set. No CRITICAL or MAJOR defect found. Two MINOR record
inconsistencies and one SUGGESTION were raised on the first pass (fingerprint `e8d66a4c…`) and are
resolved by commit `a24f45f6` (rebased `4ebb5818`) (re-reviewed: word-level changes in the ADR and walkthrough 382, one
added "Coverage" bullet in `Docs/GUI_APPLICATION.md` §1f; no invariant pins the changed text).

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- Test files touched: `crates/gui/tests/remote_view_indicator_tests.rs` (new),
  `crates/lockstatus/tests/{lockstatus_cli_tests,lockstatus_poll_tests,lockstatus_view_format_tests}.rs`
  (additions only; import lists reflowed), `tests/invariants/src/lock_state_contract.rs` (one new test).
- `test_lkg5_*` / `test_lkg7_*` and `test_rvi_json_line_is_unchanged_until_the_gnome_extension_accepts_the_key`
  are untouched; the GNOME Shell extension is not in the change set, so LKG7 still holds.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Backward compatibility of `--watch`: `watch` delegates to `watch_with_keys(.., WatchKeys::Base)`;
  with `Base` the line is `json(&view)` and the change key ignores the flag. Test
  `test_rvi_plain_watch_ignores_remote_view_changes` would fail against an implementation that
  leaked the flag into the change key or the line. PASS.
- `json_with_remote_view`: `strip_suffix('}')` with a non-panicking fallback; worst case
  (`not_recognized`, `u64::MAX`) is about 95 bytes, under 128 with newline; test covers all states,
  sequences 0/1/MAX and both flags. PASS.
- `--remote-view` `requires = "watch"`; with `--once` it is a silent usage error, consistent with
  existing `--once` behaviour. PASS.
- Dependency direction gui -> lockstatus: lockstatus depends only on protocol, nix, getrandom,
  thiserror, clap (no Tokio/egui/ort); lockstatus does not depend on gui; no cycle. Acceptable under
  the crate granularity rules. PASS.
- "Always on, cannot be turned off": no configuration key hides the GUI banner, and the lock-screen
  adapters keep theirs. The unlocked-session indicator exists only while `soos-gui` is open (and not
  when the GUI runs as root, since UID 0 has no local seat session). This is disclosed: ADR item
  (9)(b) "while the GUI runs", `Docs/GUI_APPLICATION.md` §1f (root and failure cases),
  `Docs/REMOTE_COMPANION.md` "while it runs", plus the status-bar recipe. Consistent with Q2 a
  ("on by default") read as: no off switch where it is shown. See SUGGESTION below. PASS.
- Wording fix ("never lags" -> within one poll interval) applied to the ADR, dispatcher comment and
  walkthrough 378, guarded by RVI11 (`!decisions.contains("so the indicator never lags the view")`). PASS.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. The daemon change is a comment only. PASS.

### Panic Safety & Fail-Closed
- `remote_view.rs`: no `unwrap/expect/indexing`; `Instant::checked_add` handles overflow (a `None`
  deadline skips the sleep instead of panicking; the poller delay is bounded by the back-off table
  anyway). Thread spawn failure maps to `None` with an error log: no notice (fail quiet, documented).
- Every poll failure reads `false`; `LockBusy` keeps the last view only until the next real answer. PASS.

### Thread Lifecycle
- Thread spawned once in `SoosApp::new`; owned by `SoosApp`; `Drop` clears `running` and joins.
  The sleep loop checks `running` every 50 ms; one poll is bounded by `EXCHANGE_BUDGET_MS` in
  `shared_fetch`, so exit is bounded. `test_rvi_monitor_drop_is_prompt_during_a_long_delay` checks a
  30 s delay is interrupted. UI thread only reads an atomic; repaint is requested from the monitor
  thread through `egui::Context::request_repaint` (thread-safe). The capture app uses `None` (no
  thread). PASS.

### Test Integrity & Anti-Weakening
- No existing assertion changed. New tests can fail against plausible wrong implementations (flag
  leaked into Base lines, no line on flag-only change, repaint on stable flag, drop blocking on
  delay, notice naming sensitive data). PASS.

### Memory, Bounds & Secrets
- Bounded line (128), no allocation driven by daemon input beyond the fixed-size view. The notice
  names no UID, passkey, path class or frame (tested). The `tracing::info!` logs only the boolean. PASS.

### Supply Chain & Automation
- `Cargo.lock` gains one workspace-internal edge; no new external crate. No scripts/CI changes. PASS.

### English-Only Policy
- All code, docs and records are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — RESOLVED in a24f45f6]** `AI/DECISIONS.md:258` item (9) and
  `AI/walkthroughs/382_remote_view_indicator_unlocked.md:4` now name the real branch
  `feat/remote-view-indicator-unlocked`.
- **[MINOR — RESOLVED in a24f45f6]** `AI/DECISIONS.md:258` item (9)(b) recipe is now
  `soos-lockstatus --once --format text`, aligned with `Docs/LOCKSCREEN_WIDGET.md` §2.1.
- **[SUGGESTION — RESOLVED in a24f45f6]** `Docs/GUI_APPLICATION.md` §1f gains a "Coverage" bullet
  stating that an unlocked session with neither `soos-gui` nor a status-bar module open shows no
  indicator by default.

No open findings.

## 5. Final Verdict

**VERDICT: APPROVED**
