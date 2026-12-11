# Walkthrough 321 — A daemon pause from soos-gui no longer outlives the window silently

- **Date**: 2026-12-10
- **Issue**: GitHub #550 (review finding GUI-05, tracking #477; no backlog id) — **Branch**: `fix/gui-daemon-pause-lifetime`
- **Matrix criteria**: GDP1–GDP7; ADR 2026-12-10 "A Daemon Pause From soos-gui Is Held at Window Close, and the Tour
  Shows Daemon Features as Paused"

## 1. Context

The header switch pauses the daemon with `pkexec systemctl stop soos-daemon.service`. The stop lasts until the next boot
or a manual start, but nothing resumed the daemon or warned when soos-gui closed. Face unlock (password fallback),
presence auto-unlock, failed-password evidence and the phone camera view stayed off. The Features tour still showed face
unlock and presence auto-unlock "On", because `FeatureSnapshot::state` read only the flag files and `daemon.toml`.

## 2. Change

- `crates/gui/src/daemon_pause.rs` (new): `DaemonPauseGuard`, a pure state machine on the UI thread. It remembers a
  pause made by this session from the submission of `PauseDaemon` (a pause may still be in the Polkit dialog) until
  `DaemonPaused(Err)` or `DaemonResumed(Ok)`. A close request while the pause is pending, or holds with the daemon not
  seen running, returns `CloseStep::Ask`. `CloseChoice::ResumeAndClose` returns exactly `PrivilegedAction::ResumeDaemon`
  and closes only after it succeeded; `KeepPausedAndClose` closes with no action; `Cancel` keeps the window.
- `crates/gui/src/app.rs`: `submit_task` notes a submitted pause, `handle_task_outcomes` records every outcome,
  `handle_close_request` cancels the close (`ViewportCommand::CancelClose`) and later sends `ViewportCommand::Close`,
  `render_close_prompt` shows the "Resume soos-daemon?" modal (Escape or a click outside counts as Cancel, except
  while the resume waits for authorization). The tour is rendered from `features.with_daemon_state(daemon_state())`.
- `crates/gui/src/onboarding.rs`: `FeatureSnapshot::daemon_running`, `with_daemon_state`, `FeatureState::Paused` and
  `FeatureState::configured_on`; face unlock, presence auto-unlock and the live camera view are `Paused` instead of
  `On` while the daemon is known to be stopped.
- `crates/gui/src/onboarding_view.rs`: "Paused" label and a note pointing to the header switch; the switch of a paused
  feature still shows on and turns the feature off.
- `crates/gui/src/feature_control.rs`: the probe leaves `daemon_running` unknown (the app owns that fact).
- `Docs/GUI_APPLICATION.md`: tour state paragraph and the §5.3 "Pause lifetime" table.

A transient timer or a daemon "release camera" request (the other options of the finding) were not taken: the pause is
a deliberate owner action and the owner may want the camera free after closing, so the GUI asks instead of deciding.

## 3. Tests

`crates/gui/tests/daemon_pause_lifetime_tests.rs` (new): the tour states (GDP1–GDP2, including a headless render of
every tour page with a paused snapshot), the guard (GDP3–GDP4, including a fake executor that records the single
`ResumeDaemon` submitted on close), and the `app.rs` wiring (GDP5). The new `daemon_running` field is added as
`None` to the existing fixtures of `onboarding_feature_tests.rs` and `onboarding_view_tests.rs` (setup only; no
assertion changed).

The first run of the new suite failed on `test_550_a_pause_still_awaiting_authorization_asks_on_close`: the guard let
the window close while the pause was still in the Polkit dialog and the daemon was seen running. The guard now tracks
the pending pause separately.

## 4. Verification

Full workspace gate on the shared target: `cargo fmt --all -- --check` clean, `cargo test --locked --workspace
--all-targets --all-features --no-fail-fast` green, `cargo deny --locked check` ok. The first `cargo clippy --locked
--workspace --all-targets --all-features -- -D warnings` stopped on stale `soos-vision` check artifacts of another
worktree in the shared target and on an unused shared test constant in the new suite (the suite now uses
`common::SETTLE_TIMEOUT`); after touching the `soos-vision` and `soos-gui` sources, workspace clippy is clean and the
18 tests of `daemon_pause_lifetime_tests` pass (all 387 `soos-gui` tests passed earlier in the iteration).

## 5. Review follow-up (rebased onto `main`, renumbered from 315 to 320, then to 321)

The branch was rebased onto `origin/main`; walkthroughs 315 to 319 were taken on `main` meanwhile, and 320 by an open pull request, so this walkthrough is now
321 (matrix component header, GDP6 and the ADR follow). The candid review approved the change with two minor findings
in `crates/gui/src/daemon_pause.rs`, both fixed with tests first (GDP7):

- **Question left open for a pause that no longer holds.** `record()` changed `paused_by_session` but not the phase:
  a `DaemonPaused(Err)` (the close was asked while the Polkit dialog was open) or a header `DaemonResumed(Ok)` while
  the question was shown left a modal asking to resume a daemon that was not paused by this session. `record()` now
  moves an `Asking` guard with neither a pending nor a held pause to `Closing { close_sent: false }`: the close the
  owner asked for goes ahead. A failed header resume keeps the question.
- **Stale `Active` right after the pause.** `DaemonPaused(Ok)` is recorded before the monitor's next probe, so the
  monitor still publishes the pre-pause `Active` for up to one poll interval; a close in that window was treated as
  "started again elsewhere" and was not held. The guard now keeps `stopped_seen_since_pause`, reset by
  `DaemonPaused(Ok)` and set by `observe_daemon` (fed every frame by `handle_close_request`, and by
  `close_requested` itself) when the daemon is reported not `Active`; `Active` releases the close only after that.
  The setup of `test_550_a_resume_by_this_session_or_a_running_daemon_releases_the_close` gains the
  `observe_daemon(DaemonState::Inactive)` the monitor reports before a restart outside the GUI; its assertions are
  unchanged.
- `CLOSE_PROMPT_TEXT` now also covers a pause still waiting for authorization.

The six new guard tests failed against the previous state machine (with an empty `observe_daemon` stub so the suite
compiles) and pass with the fix.

After the rebase, `cargo fmt --all -- --check`, `cargo clippy --locked -p soos-gui --all-targets --all-features -- -D
warnings`, every `soos-gui` test and the 1150 `soos-invariants` tests pass; the full workspace gate runs in CI.
