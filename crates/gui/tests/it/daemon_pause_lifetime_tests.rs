//! Contract (GitHub #550, security review finding GUI-05, matrix GDP1-GDP7): a daemon pause made
//! from the `soos-gui` window no longer outlives the window silently, and the Features tour no
//! longer shows a daemon-backed feature as "On" while `soos-daemon` is stopped.
//!
//! - `FeatureSnapshot` carries the daemon run state (`daemon_running`, fed from the
//!   `DaemonMonitor` state through `FeatureSnapshot::with_daemon_state`). Face unlock, presence
//!   auto-unlock and the live camera view, which need the daemon, show `FeatureState::Paused`
//!   instead of `On` while it is stopped; a feature turned off stays `Off`; an unknown run state
//!   changes nothing.
//! - A paused feature is still configured on: its switch turns it off (`configured_on`).
//! - `DaemonPauseGuard` remembers a pause made by this session. A window close request while
//!   that pause still holds is cancelled and the owner is asked; "Resume and close" submits
//!   exactly `PrivilegedAction::ResumeDaemon` and closes once it succeeded; "Keep paused" closes
//!   without any action; "Cancel" keeps the window. A close without a pause by this session, or
//!   with the daemon seen running again after the monitor reported it stopped since the pause,
//!   is never delayed. A pause that fails, or a resume that succeeds, while the question is
//!   shown lets the requested close go ahead (GDP7).
//! - `app.rs` wires the guard: every daemon outcome and submission is recorded, the close
//!   request is cancelled through `ViewportCommand::CancelClose`, and the tour is rendered from
//!   the snapshot with the daemon state.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;
use crate::common::page_bench::Bench;

use std::sync::{Arc, Mutex};

use soos_gui::daemon_control::DaemonState;
use soos_gui::daemon_pause::{CloseChoice, CloseStep, DaemonPauseGuard};
use soos_gui::feature_control::{FeatureAction, SystemFlag};
use soos_gui::interface::grid::Unit;
use soos_gui::interface::tour::{show_tour, TourView};
use soos_gui::motion::MotionPrefs;
use soos_gui::onboarding::{
    toggle_route, Feature, FeatureSnapshot, FeatureState, RemoteConfigState, RemoteKeys,
    ToggleRoute, Tour, UnitState, FEATURES, TOUR_PAGE_COUNT,
};
use soos_gui::privileged::{PrivilegedAction, PrivilegedExecutor, PrivilegedOutcome, TaskRunner};

fn all_on(daemon_running: Option<bool>) -> FeatureSnapshot {
    FeatureSnapshot {
        global_disabled: Some(false),
        presence_disabled: Some(false),
        network_lock_installed: Some(true),
        network_lock_rfkill_installed: Some(false),
        daemon_presence_enabled: Some(true),
        daemon_remote_view: Some(true),
        daemon_running,
        remote_unit: UnitState::Active,
        remote_config: RemoteConfigState::Keys(RemoteKeys {
            allow_unlock: true,
            allow_funnel: true,
            password_alerts: true,
            push_notifications: true,
            camera_view: true,
            camera_view_funnel: true,
            offline_alerts: true,
        }),
        running_as_root: false,
    }
}

/// What a row says when it is on and `soos-daemon` is stopped.
const PAUSED_NOTE: &str = "Paused: the service is paused";

/// The features `soos-daemon` provides.
const DAEMON_FEATURES: [Feature; 3] = [
    Feature::FaceUnlock,
    Feature::PresenceUnlock,
    Feature::CameraView,
];

// ---------------------------------------------------------------------------------------------
// Tour state (GDP1, GDP2)
// ---------------------------------------------------------------------------------------------

#[test]
fn test_550_face_unlock_is_not_on_while_the_daemon_is_stopped() {
    let snapshot = all_on(Some(false));
    assert_ne!(snapshot.state(Feature::FaceUnlock), FeatureState::On);
    for feature in DAEMON_FEATURES {
        assert_eq!(
            snapshot.state(feature),
            FeatureState::Paused,
            "{feature:?} must show Paused while soos-daemon is stopped"
        );
    }
}

#[test]
fn test_550_features_without_the_daemon_keep_their_state_while_it_is_stopped() {
    let running = all_on(Some(true));
    let stopped = all_on(Some(false));
    for feature in FEATURES {
        if DAEMON_FEATURES.contains(&feature) {
            continue;
        }
        assert_eq!(
            stopped.state(feature),
            running.state(feature),
            "{feature:?} does not need the daemon"
        );
    }
}

#[test]
fn test_550_running_or_unknown_daemon_changes_nothing() {
    for daemon_running in [Some(true), None] {
        let snapshot = all_on(daemon_running);
        for feature in DAEMON_FEATURES {
            assert_eq!(snapshot.state(feature), FeatureState::On, "{feature:?}");
        }
    }
    assert_eq!(FeatureSnapshot::unknown().daemon_running, None);
}

#[test]
fn test_550_a_feature_turned_off_stays_off_while_the_daemon_is_stopped() {
    let face_off = FeatureSnapshot {
        global_disabled: Some(true),
        ..all_on(Some(false))
    };
    assert_eq!(face_off.state(Feature::FaceUnlock), FeatureState::Off);
    assert_eq!(face_off.state(Feature::PresenceUnlock), FeatureState::Off);

    let presence_off = FeatureSnapshot {
        presence_disabled: Some(true),
        ..all_on(Some(false))
    };
    assert_eq!(
        presence_off.state(Feature::PresenceUnlock),
        FeatureState::Off
    );

    let view_off = FeatureSnapshot {
        daemon_remote_view: Some(false),
        ..all_on(Some(false))
    };
    assert_eq!(view_off.state(Feature::CameraView), FeatureState::Off);

    let unknown = FeatureSnapshot {
        daemon_running: Some(false),
        ..FeatureSnapshot::unknown()
    };
    assert_eq!(unknown.state(Feature::FaceUnlock), FeatureState::Unknown);
}

#[test]
fn test_550_with_daemon_state_feeds_the_monitor_state() {
    let base = all_on(None);
    assert_eq!(
        base.with_daemon_state(DaemonState::Active).daemon_running,
        Some(true)
    );
    assert_eq!(
        base.with_daemon_state(DaemonState::Inactive).daemon_running,
        Some(false)
    );
    assert_eq!(
        base.with_daemon_state(DaemonState::Unknown).daemon_running,
        None
    );
    let fed = base.with_daemon_state(DaemonState::Inactive);
    assert_eq!(
        FeatureSnapshot {
            daemon_running: None,
            ..fed
        },
        base,
        "only the daemon run state changes"
    );
}

#[test]
fn test_550_a_paused_feature_is_still_configured_on_and_its_switch_turns_it_off() {
    assert_eq!(FeatureState::On.configured_on(), Some(true));
    assert_eq!(FeatureState::Paused.configured_on(), Some(true));
    assert_eq!(FeatureState::Off.configured_on(), Some(false));
    for state in [
        FeatureState::NotInstalled,
        FeatureState::NotAvailable,
        FeatureState::Unknown,
    ] {
        assert_eq!(state.configured_on(), None, "{state:?}");
    }
    let snapshot = all_on(Some(false));
    assert_eq!(
        toggle_route(&snapshot, Feature::FaceUnlock, false),
        ToggleRoute::Action(FeatureAction::SetSystemFlag {
            flag: SystemFlag::Global,
            present: true,
        })
    );
}

/// The tour says, for each feature that needs the daemon, that it is paused, and never that it is
/// off; the words are those of the Settings page, which has the way back ("Resume").
#[test]
fn test_550_every_tour_page_renders_a_paused_snapshot_headless_without_events() {
    let remote = "rp_id = \"x\"\nallow_unlock = true\npassword_alerts = true\n\
                  push_notifications = true\ncamera_view = true\noffline_alerts = true\n";
    let mut found = common::reading::reading(
        "[preview]\nenabled = true\nremote_view = true\nallowed_uids = [1000]\n",
        remote,
    );
    let features = found.features.with_daemon_state(DaemonState::Inactive);
    found.observe(features);
    let mut bench = Bench::new([1120.0, 780.0], MotionPrefs::REDUCED);
    let view = TourView {
        reading: Some(&found),
        busy: false,
        failure: None,
    };
    let mut tour = Tour::first_run();
    for index in 0..TOUR_PAGE_COUNT {
        // Two frames per page: the modal lays out on the first one.
        for _ in 0..2 {
            let mut events = Vec::new();
            bench.run(|ui| {
                let unit = Unit::new(ui.ctx().content_rect().size());
                events.extend(show_tour(ui.ctx(), unit, &tour, &view));
            });
            assert!(events.is_empty(), "no input, no event: {events:?}");
        }
        if index == 1 {
            let words = bench.words();
            for title in ["Face unlock", "Unlock from my phone", "Live camera view"] {
                let row = words.iter().position(|(text, _)| text == title).unwrap();
                assert_eq!(words[row + 1].0, PAUSED_NOTE, "{title}: {}", bench.said());
            }
            // Nothing is said to be on while it is not known.
            let arrival = words
                .iter()
                .position(|(text, _)| text == "Unlock when I arrive");
            assert_eq!(words[arrival.unwrap() + 1].0, "Not known for your account");
        }
        tour.next();
    }
    assert!(
        PAUSED_NOTE.contains("the service"),
        "the note names what Settings resumes"
    );
}

// ---------------------------------------------------------------------------------------------
// Close guard (GDP3, GDP4)
// ---------------------------------------------------------------------------------------------

fn paused_guard() -> DaemonPauseGuard {
    let mut guard = DaemonPauseGuard::new();
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    guard.record(&PrivilegedOutcome::DaemonPaused(Ok(())));
    assert!(guard.paused_by_session());
    guard
}

#[test]
fn test_550_close_without_a_pause_by_this_session_is_immediate() {
    let mut guard = DaemonPauseGuard::new();
    for state in [
        DaemonState::Active,
        DaemonState::Inactive,
        DaemonState::Unknown,
    ] {
        assert_eq!(guard.close_requested(state), CloseStep::Close);
    }
    assert!(!guard.is_asking());
}

#[test]
fn test_550_a_failed_pause_does_not_hold_the_close() {
    let mut guard = DaemonPauseGuard::new();
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    guard.record(&PrivilegedOutcome::DaemonPaused(Err("denied".to_string())));
    assert!(!guard.paused_by_session());
    assert_eq!(
        guard.close_requested(DaemonState::Inactive),
        CloseStep::Close
    );
}

#[test]
fn test_550_a_pause_still_awaiting_authorization_asks_on_close() {
    let mut guard = DaemonPauseGuard::new();
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Ask);
    assert!(guard.is_asking());
}

#[test]
fn test_550_a_resume_by_this_session_or_a_running_daemon_releases_the_close() {
    let mut resumed = paused_guard();
    resumed.note_submitted(&PrivilegedAction::ResumeDaemon);
    resumed.record(&PrivilegedOutcome::DaemonResumed(Ok(())));
    assert!(!resumed.paused_by_session());
    assert_eq!(
        resumed.close_requested(DaemonState::Inactive),
        CloseStep::Close
    );

    // Started again outside the GUI (for example `systemctl start`): nothing to resume. The
    // monitor first reported the daemon stopped after the pause (GDP7), then running again.
    let mut started_elsewhere = paused_guard();
    started_elsewhere.observe_daemon(DaemonState::Inactive);
    assert_eq!(
        started_elsewhere.close_requested(DaemonState::Active),
        CloseStep::Close
    );
}

#[test]
fn test_550_close_after_a_pause_asks_and_keep_paused_closes_without_action() {
    let mut guard = paused_guard();
    for state in [DaemonState::Inactive, DaemonState::Unknown] {
        let mut guard = paused_guard();
        assert_eq!(guard.close_requested(state), CloseStep::Ask, "{state:?}");
    }
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    // A second close request while the question is open keeps asking.
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    assert!(guard.choose(CloseChoice::KeepPausedAndClose).is_none());
    assert!(guard.take_close(), "keep paused closes the window");
    assert!(!guard.take_close(), "the close command is sent once");
    assert_eq!(
        guard.close_requested(DaemonState::Inactive),
        CloseStep::Close
    );
}

#[test]
fn test_550_cancel_keeps_the_window_and_asks_again_next_time() {
    let mut guard = paused_guard();
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    assert!(guard.choose(CloseChoice::Cancel).is_none());
    assert!(!guard.is_asking());
    assert!(!guard.take_close());
    assert!(guard.paused_by_session());
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
}

#[test]
fn test_550_a_failed_pause_while_asking_closes_the_window() {
    // The close was asked while the Polkit dialog of the pause was still open.
    let mut guard = DaemonPauseGuard::new();
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Ask);
    guard.record(&PrivilegedOutcome::DaemonPaused(Err("denied".to_string())));
    assert!(!guard.paused_by_session());
    assert!(!guard.is_asking(), "nothing is left to resume");
    assert!(
        guard.take_close(),
        "the close the owner asked for goes ahead"
    );
    assert!(!guard.take_close(), "the close command is sent once");
}

#[test]
fn test_550_a_header_resume_while_asking_closes_the_window() {
    let mut guard = paused_guard();
    guard.observe_daemon(DaemonState::Inactive);
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    // The header Resume (submitted before the close) succeeds while the question is shown.
    guard.record(&PrivilegedOutcome::DaemonResumed(Ok(())));
    assert!(!guard.paused_by_session());
    assert!(!guard.is_asking(), "nothing is left to resume");
    assert!(guard.error().is_none());
    assert!(
        guard.take_close(),
        "the close the owner asked for goes ahead"
    );
    assert!(!guard.take_close(), "the close command is sent once");
}

#[test]
fn test_550_a_failed_header_resume_while_asking_keeps_asking() {
    let mut guard = paused_guard();
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    guard.record(&PrivilegedOutcome::DaemonResumed(Err("denied".to_string())));
    assert!(guard.paused_by_session());
    assert!(guard.is_asking());
    assert!(!guard.take_close());
}

/// DUI37: Resume was asked for before the window was closed and fails while the question is shown: the
/// question says why, as for a Resume of its own.
#[test]
fn test_dui37_the_question_tells_why_an_earlier_resume_failed() {
    let mut guard = paused_guard();
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    assert!(guard.error().is_none());
    guard.record(&PrivilegedOutcome::DaemonResumed(Err("denied".to_string())));
    assert_eq!(guard.error(), Some("denied"));
    assert!(guard.choose(CloseChoice::Cancel).is_none());
    assert!(guard.error().is_none());
}

#[test]
fn test_550_a_stale_running_state_right_after_the_pause_still_holds_the_close() {
    // `DaemonPaused(Ok)` arrives before the monitor's next probe: it still publishes `Active`.
    let mut guard = paused_guard();
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Ask);
    assert!(guard.choose(CloseChoice::Cancel).is_none());

    // Once the monitor reported the daemon stopped since the pause, `Active` means it was
    // started again outside the GUI and the close is immediate.
    guard.observe_daemon(DaemonState::Inactive);
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Close);
}

#[test]
fn test_550_a_stopped_state_seen_before_the_pause_succeeded_does_not_count() {
    let mut guard = DaemonPauseGuard::new();
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    guard.observe_daemon(DaemonState::Inactive);
    guard.record(&PrivilegedOutcome::DaemonPaused(Ok(())));
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Ask);
}

#[test]
fn test_550_a_new_pause_needs_a_new_stopped_state() {
    let mut guard = paused_guard();
    guard.observe_daemon(DaemonState::Inactive);
    guard.record(&PrivilegedOutcome::DaemonResumed(Ok(())));
    guard.note_submitted(&PrivilegedAction::PauseDaemon);
    guard.record(&PrivilegedOutcome::DaemonPaused(Ok(())));
    assert_eq!(guard.close_requested(DaemonState::Active), CloseStep::Ask);
}

/// Fake executor recording every action it receives.
struct RecordingExecutor {
    actions: Mutex<Vec<String>>,
    resume: Result<(), String>,
}

impl PrivilegedExecutor for RecordingExecutor {
    fn execute(&self, action: PrivilegedAction) -> PrivilegedOutcome {
        self.actions.lock().unwrap().push(format!("{action:?}"));
        match action {
            PrivilegedAction::PauseDaemon => PrivilegedOutcome::DaemonPaused(Ok(())),
            PrivilegedAction::ResumeDaemon => PrivilegedOutcome::DaemonResumed(self.resume.clone()),
            _ => panic!("unexpected privileged action"),
        }
    }
}

/// Submits `action` like `SoosApp::submit_task` and records it, then waits for its outcome.
fn run(
    runner: &mut TaskRunner,
    guard: &mut DaemonPauseGuard,
    action: PrivilegedAction,
) -> PrivilegedOutcome {
    guard.note_submitted(&action);
    runner.submit(action).unwrap();
    let mut outcomes = Vec::new();
    assert!(common::wait_until(common::SETTLE_TIMEOUT, || {
        outcomes.extend(runner.poll());
        !outcomes.is_empty()
    }));
    let outcome = outcomes.pop().unwrap();
    guard.record(&outcome);
    outcome
}

fn session(resume: Result<(), String>) -> (Arc<RecordingExecutor>, TaskRunner) {
    let executor = Arc::new(RecordingExecutor {
        actions: Mutex::new(Vec::new()),
        resume,
    });
    let runner = TaskRunner::new(executor.clone(), Arc::new(|| {}));
    (executor, runner)
}

#[test]
fn test_550_resume_and_close_submits_resume_daemon_then_closes() {
    let (executor, mut runner) = session(Ok(()));
    let mut guard = DaemonPauseGuard::new();
    run(&mut runner, &mut guard, PrivilegedAction::PauseDaemon);
    assert!(guard.paused_by_session());

    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    let action = guard
        .choose(CloseChoice::ResumeAndClose)
        .expect("resume and close submits an action");
    assert!(matches!(action, PrivilegedAction::ResumeDaemon));
    assert!(guard.is_resuming());
    assert!(!guard.take_close(), "no close before the resume finished");
    // A close request while the resume waits for authorization is still held.
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);

    let outcome = run(&mut runner, &mut guard, action);
    assert!(matches!(outcome, PrivilegedOutcome::DaemonResumed(Ok(()))));
    assert_eq!(
        *executor.actions.lock().unwrap(),
        vec!["PauseDaemon".to_string(), "ResumeDaemon".to_string()],
        "closing after a pause by this session submits exactly ResumeDaemon"
    );
    assert!(!guard.paused_by_session());
    assert!(
        guard.take_close(),
        "the window closes once the daemon resumed"
    );
    assert_eq!(
        guard.close_requested(DaemonState::Inactive),
        CloseStep::Close
    );
}

#[test]
fn test_550_a_failed_resume_keeps_the_window_open_with_the_error() {
    let (executor, mut runner) = session(Err("Authorization was dismissed".to_string()));
    let mut guard = DaemonPauseGuard::new();
    run(&mut runner, &mut guard, PrivilegedAction::PauseDaemon);
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    let action = guard.choose(CloseChoice::ResumeAndClose).unwrap();
    run(&mut runner, &mut guard, action);
    assert_eq!(executor.actions.lock().unwrap().len(), 2);
    assert!(
        !guard.take_close(),
        "a failed resume never closes the window"
    );
    assert!(guard.is_asking(), "the question is shown again");
    assert_eq!(guard.error(), Some("Authorization was dismissed"));
    assert!(guard.paused_by_session());
}

#[test]
fn test_550_a_refused_resume_submission_asks_again_with_the_error() {
    let mut guard = paused_guard();
    assert_eq!(guard.close_requested(DaemonState::Inactive), CloseStep::Ask);
    let _ = guard.choose(CloseChoice::ResumeAndClose).unwrap();
    guard.submit_failed("another privileged operation is already in progress".to_string());
    assert!(guard.is_asking());
    assert!(!guard.take_close());
    assert_eq!(
        guard.error(),
        Some("another privileged operation is already in progress")
    );
}

// ---------------------------------------------------------------------------------------------
// Application wiring (GDP5)
// ---------------------------------------------------------------------------------------------

fn app_source() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.rs");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn test_550_app_holds_the_close_while_this_session_paused_the_daemon() {
    let src = app_source();
    for needle in [
        "DaemonPauseGuard",
        "close_requested()",
        "ViewportCommand::CancelClose",
        "ViewportCommand::Close",
        ".note_submitted(",
        ".record(&outcome)",
        ".take_close()",
        ".submit_failed(",
        ".observe_daemon(self.daemon_state())",
    ] {
        assert!(src.contains(needle), "app.rs must contain `{needle}`");
    }
}

#[test]
fn test_550_app_renders_the_tour_with_the_daemon_state() {
    let src = app_source();
    assert!(
        src.contains(".with_daemon_state(self.daemon_state())"),
        "the tour snapshot must carry the live daemon state"
    );
}
