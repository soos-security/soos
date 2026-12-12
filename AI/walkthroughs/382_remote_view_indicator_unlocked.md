# Walkthrough 382 — Remote camera view indicator: unlocked session and `--watch` key (second slice)

- **Date**: 2026-12-12
- **Issue**: GitHub #763 (follow-up of #591 `RCAM-01` and #595 `RCAMC-01`) — **Branch**: `feat/remote-view-indicator-unlocked-slice`
- **Owner decisions**: 2026-12-10, #591 Q2 a (indicator on by default), Q3 a (no Web Push at view start)
- **ADR**: 2026-12-12 "On-Screen Remote View Indicator", item (9) (new)
- **Matrix criteria**: RVI8–RVI11 (new); RVI4 annotated
- **Previous slice**: walkthrough 378 (daemon flag, swaylock-plugin widget, hyprlock labels; PR #782)

## 1. Context

The first slice carried the device-wide remote view flag from the daemon to the two lock-screen adapters. Two parts
remained: the `soos-lockstatus --watch` key, and an indicator while the session is unlocked, where a view can run with
`camera_view_unlocked = true`. The reviewer of #782 also flagged the claim that the indicator "never lags the view": the
daemon raises the flag before the first frame, but an adapter only sees it at its next poll.

## 2. What changed

- **`soos-lockstatus`**: `format::json_with_remote_view` (the three-key line plus `"remote_view":true|false`, always
  present, `false` on an unavailable answer); `MAX_REMOTE_VIEW_JSON_LINE_BYTES` = 128; `poll::WatchKeys` and
  `poll::watch_with_keys` (with the key, a change of the flag alone writes a line; `watch` is the `Base` key set); the
  `--remote-view` flag, which requires `--watch`.
- **`soos-gui`**: new module `remote_view` with `RemoteViewMonitor` (thread `soos-gui-remote-view`, polls every
  `REMOTE_VIEW_POLL_INTERVAL_MS` = 1000 ms through the coordinated `soos_lockstatus::poll::Poller`, publishes the flag in an
  atomic, requests a repaint on a change, 50 ms stop ticks) and the notice text `REMOTE_VIEW_NOTICE`. `SoosApp::new` starts
  it; `render_notices` draws an amber Warning banner first while the flag is set. The README capture never polls
  (`remote_view: None`). New dependency: `soos-lockstatus` (workspace crate; `Cargo.lock` gains one line).
- **Wording**: ADR item (3), the dispatcher comment and walkthrough 378 now say the flag is set before the first frame and
  an adapter shows it within one of its poll intervals.
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §2.1 (timing, unlocked rows, status-bar recipe), §6 (`--watch --remote-view`),
  §7 (the GUI is one more coordinated client); `Docs/GUI_APPLICATION.md` §1 (thread table) and new §1f;
  `Docs/REMOTE_COMPANION.md` section 2f "Awareness".

## 3. Decisions taken under the owner's standing instruction

1. **The `--watch` key is opt-in per consumer** (`--remote-view`). The GNOME Shell extension refuses any line whose key
   set is not exactly its three keys, and `test_lkg7_extension_change_set_leaves_pam_daemon_protocol_and_bridge_alone`
   forbids changing the extension in a change set that touches `crates/lockstatus/`. Adding the key to every line would
   have broken the GNOME lock screen during a view until the extension update ships. With the flag, the extension keeps
   working, and its own update (argv `--remote-view` plus the fourth key) stays an extension-only change set.
2. **Unlocked session: a `soos-gui` notice, no desktop notification.** A notification needs a session-bus client in a
   process that lives for the whole session (the sandboxed companion, owned by a parallel workstream, or a new user
   unit): a new interface the smallest-change rule avoids. The GUI already runs background monitors; polling through the
   `soos-lockstatus` poller adds no socket code and stays inside the per-user lock-state budget. For a desktop without
   the GUI open, the documented status-bar recipe (`soos-lockstatus --once --format text`) already works, because the
   daemon answers the flag to any UID with a local seat session, locked or not.
3. **Poll every second** in the GUI: the notice appears within about 1 s, and the GUI adds at most one request per
   second to the lock-state cache that the lock-screen clients share.

## 4. Test changes to existing tests

None. New tests were only added to existing files (`lockstatus_view_format_tests`, `lockstatus_poll_tests`,
`lockstatus_cli_tests`, `tests/invariants/src/lock_state_contract.rs`) and in the new
`crates/gui/tests/remote_view_indicator_tests.rs`.

## 5. Remaining work on #763

- GNOME Shell extension: run `soos-lockstatus --watch --remote-view`, accept the fourth key and draw the line on its card
  (extension-only change set; `test_lkg5_three_states_three_fields_bounded_lines` pins the current three-key contract and
  changes with it, as the issue requires the lock-screen indicator).

## 6. Verification

`cargo fmt --all -- --check`; `cargo clippy --all-targets --all-features -- -D warnings` for `soos-lockstatus`,
`soos-gui`, `soos-daemon` and `soos-invariants` (speed mode: CI runs the full workspace gate); `cargo test --locked
--all-features` for `soos-lockstatus`, `soos-gui` and `soos-invariants`.
