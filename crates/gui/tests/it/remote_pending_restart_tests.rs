//! Contract (GitHub #549, review finding GUI-04, matrix GRR1–GRR8): after the GUI wrote a
//! `remote.toml` edit, a `soos-remote` process that is not confirmed to have restarted since then
//! may still hold the old keys in memory. Until a later probe sees the unit restarted after the
//! write (its `ExecMainStartTimestampMonotonic` later than the write, on the same
//! `CLOCK_MONOTONIC`) or stopped, the five `remote.toml` rows show "Unknown", never the file
//! value ("Off"). The mark lives in the executor, so closing and reopening the tour keeps it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_gui::feature_control::{
    companion_restart_command, companion_start_command, companion_state_command,
    parse_main_start_monotonic, unit_show_command, FeatureAction, FeatureExecutor, FeatureOutcome,
    FeaturePaths, ProgramOutput, ProgramRunner, RemoteSwitch, RestartCheck, SystemFeatureExecutor,
    MAX_UNIT_SHOW_BYTES, REMOTE_UNIT, USER_SYSTEMCTL_TIMEOUT,
};
use soos_gui::onboarding::{
    toggle_route, Feature, FeatureSnapshot, FeatureState, RemoteConfigState, RemoteKeys,
    ToggleRoute, UnitState,
};
use soos_gui::privileged::SYSTEMCTL_PROGRAM;

const REMOTE_ROWS: [Feature; 5] = [
    Feature::RemoteUnlock,
    Feature::InternetAccess,
    Feature::PushAlerts,
    Feature::CameraView,
    Feature::OfflineAlerts,
];

/// `(program, args, deadline, max_stdout)`.
type Call = (String, Vec<String>, Option<Duration>, usize);

/// What the fake user manager answers, per command.
struct Answers {
    /// `try-restart` succeeds.
    restart_ok: bool,
    /// Output of the restart check state reads (`ActiveState`/`SubState`).
    state: String,
    /// Output of [`companion_start_command`]; `None` = the call fails.
    start: Option<String>,
}

struct KeyedRunner {
    calls: Mutex<Vec<Call>>,
    answers: Mutex<Answers>,
}

impl KeyedRunner {
    fn new(restart_ok: bool) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            answers: Mutex::new(Answers {
                restart_ok,
                state: "ActiveState=active\nSubState=running\n".to_string(),
                start: None,
            }),
        })
    }

    fn set_restart_ok(&self, ok: bool) {
        self.answers.lock().unwrap().restart_ok = ok;
    }

    fn set_state(&self, text: &str) {
        self.answers.lock().unwrap().state = text.to_string();
    }

    fn set_start(&self, text: Option<String>) {
        self.answers.lock().unwrap().start = text;
    }

    fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

fn success(stdout: &str) -> ProgramOutput {
    ProgramOutput {
        success: true,
        code: Some(0),
        stdout: stdout.as_bytes().to_vec(),
    }
}

fn failure() -> ProgramOutput {
    ProgramOutput {
        success: false,
        code: Some(1),
        stdout: Vec::new(),
    }
}

impl ProgramRunner for KeyedRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        deadline: Option<Duration>,
        max_stdout: usize,
    ) -> Result<ProgramOutput, String> {
        self.calls
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec(), deadline, max_stdout));
        let answers = self.answers.lock().unwrap();
        let args = args.to_vec();
        if (program, args.clone()) == unit_show_command() {
            return Ok(success("LoadState=loaded\nActiveState=active\n"));
        }
        if (program, args.clone()) == companion_restart_command() {
            return Ok(if answers.restart_ok {
                success("")
            } else {
                failure()
            });
        }
        if (program, args.clone()) == companion_state_command() {
            return Ok(success(&answers.state));
        }
        if (program, args) == companion_start_command() {
            return Ok(answers.start.as_deref().map_or_else(failure, success));
        }
        Ok(failure())
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    paths: FeaturePaths,
    config: PathBuf,
}

fn fixture(remote_toml: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let etc = dir.path().join("etc-soos");
    std::fs::create_dir(&etc).unwrap();
    let cfg_dir = dir.path().join("cfg");
    std::fs::create_dir(&cfg_dir).unwrap();
    let config = cfg_dir.join("remote.toml");
    std::fs::write(&config, remote_toml).unwrap();
    let paths = FeaturePaths {
        daemon_config: etc.join("daemon.toml"),
        etc_dir: etc,
        network_lock_rule: dir.path().join("49-soos-network-lock.rules"),
        network_lock_rfkill: dir.path().join("72-soos-network-lock-rfkill.rules"),
        remote_config: Some(config.clone()),
        running_as_root: false,
        uid: 1000,
    };
    Fixture {
        _dir: dir,
        paths,
        config,
    }
}

const ALL_ON: &str = "allow_unlock = true\nallow_funnel = true\npush_notifications = true\n\
                      camera_view = true\noffline_alerts = true\n";

fn applied(outcome: FeatureOutcome) -> Result<(), String> {
    let FeatureOutcome::Applied { result, .. } = outcome else {
        return Err("expected an applied outcome, got a refresh".to_string());
    };
    result
}

fn refresh(executor: &SystemFeatureExecutor) -> FeatureSnapshot {
    match executor.execute(FeatureAction::Refresh) {
        FeatureOutcome::Refreshed(snapshot) => snapshot,
        FeatureOutcome::Applied { .. } => panic!("expected a refresh"),
    }
}

/// `CLOCK_MONOTONIC` now, in microseconds (the clock of systemd's `…Monotonic` timestamps).
fn monotonic_now_us() -> u64 {
    let now = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(now.tv_sec()).unwrap() * 1_000_000 + u64::try_from(now.tv_nsec()).unwrap() / 1_000
}

fn start_output(active: &str, sub: &str, start_us: u64) -> String {
    format!("ActiveState={active}\nSubState={sub}\nExecMainStartTimestampMonotonic={start_us}\n")
}

fn assert_rows(snapshot: &FeatureSnapshot, expected: FeatureState) {
    for feature in REMOTE_ROWS {
        assert_eq!(snapshot.state(feature), expected, "{feature:?}");
    }
}

/// An executor whose `DisableRemote(Unlock)` wrote `allow_unlock = false` but whose
/// `try-restart` failed: the restart is not confirmed.
fn marked_executor() -> (Fixture, Arc<KeyedRunner>, SystemFeatureExecutor) {
    let fx = fixture(ALL_ON);
    let runner = KeyedRunner::new(false);
    let executor = SystemFeatureExecutor::new(fx.paths.clone(), runner.clone());
    let error =
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))).unwrap_err();
    assert!(error.starts_with("Saved, but"), "{error}");
    assert!(std::fs::read_to_string(&fx.config)
        .unwrap()
        .contains("allow_unlock = false"));
    runner.take_calls();
    (fx, runner, executor)
}

// ---------------------------------------------------------------------------------------------
// GRR1: command and parser
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_start_command_is_a_fixed_user_vector() {
    let (program, args) = companion_start_command();
    assert_eq!(program, SYSTEMCTL_PROGRAM);
    assert_eq!(
        args,
        vec![
            "--user",
            "show",
            "--property=ActiveState",
            "--property=SubState",
            "--property=ExecMainStartTimestampMonotonic",
            REMOTE_UNIT,
        ]
    );
}

#[test]
fn test_549_parse_main_start_monotonic() {
    assert_eq!(
        parse_main_start_monotonic("ActiveState=active\nExecMainStartTimestampMonotonic=4545304\n"),
        Some(4_545_304)
    );
    assert_eq!(
        parse_main_start_monotonic("ExecMainStartTimestampMonotonic= 12 \r\n"),
        Some(12)
    );
    // Never started, empty, missing, not a number, negative or overflowing: unknown.
    for text in [
        "ExecMainStartTimestampMonotonic=0\n",
        "ExecMainStartTimestampMonotonic=\n",
        "ActiveState=active\n",
        "",
        "ExecMainStartTimestampMonotonic=n/a\n",
        "ExecMainStartTimestampMonotonic=-5\n",
        "ExecMainStartTimestampMonotonic=99999999999999999999999\n",
    ] {
        assert_eq!(parse_main_start_monotonic(text), None, "{text:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// GRR2–GRR3: an unconfirmed restart marks the rows Unknown
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_failed_restart_marks_remote_rows_unknown() {
    let (_fx, runner, executor) = marked_executor();
    // The running process started before the edit.
    runner.set_start(Some(start_output("active", "running", 1)));
    let snapshot = refresh(&executor);
    assert_eq!(
        snapshot.remote_config,
        RemoteConfigState::Unconfirmed(RemoteKeys {
            allow_unlock: false,
            allow_funnel: true,
            push_notifications: true,
            camera_view: true,
            offline_alerts: true,
            ..RemoteKeys::default()
        })
    );
    // Today: "Off" for remote unlock (the file value).
    assert_rows(&snapshot, FeatureState::Unknown);
    assert_eq!(snapshot.state(Feature::PhoneCompanion), FeatureState::On);
    // Closing and reopening the tour probes again: the mark stays.
    assert_rows(&refresh(&executor), FeatureState::Unknown);
}

#[test]
fn test_549_unconfirmed_restart_check_marks_remote_rows_unknown() {
    let fx = fixture(ALL_ON);
    let runner = KeyedRunner::new(true);
    // Never `active` again after the restart: "not confirmed running".
    runner.set_state("ActiveState=activating\nSubState=start\n");
    let executor = SystemFeatureExecutor::new(fx.paths.clone(), runner.clone()).with_restart_check(
        RestartCheck {
            polls: 1,
            interval: Duration::ZERO,
            call_timeout: Duration::from_millis(400),
        },
    );
    let error =
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))).unwrap_err();
    assert!(error.starts_with("Saved, but"), "{error}");
    runner.set_start(Some(start_output("activating", "start", 1)));
    assert_rows(&refresh(&executor), FeatureState::Unknown);
}

#[test]
fn test_549_unreadable_or_old_start_keeps_the_mark() {
    let (_fx, runner, executor) = marked_executor();
    let before_refresh = monotonic_now_us();
    for start in [
        None,
        Some("garbage".to_string()),
        Some(start_output("active", "running", 0)),
        Some(
            "ActiveState=active\nSubState=running\nExecMainStartTimestampMonotonic=\n".to_string(),
        ),
        Some(start_output("weird", "x", before_refresh + 60_000_000)),
        Some(start_output("active", "running", 1)),
    ] {
        runner.set_start(start.clone());
        let snapshot = refresh(&executor);
        assert!(
            matches!(snapshot.remote_config, RemoteConfigState::Unconfirmed(_)),
            "{start:?}"
        );
        assert_rows(&snapshot, FeatureState::Unknown);
    }
}

// ---------------------------------------------------------------------------------------------
// GRR4: a restart after the write, or a stopped unit, clears the mark
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_restart_after_the_edit_clears_the_mark() {
    let (_fx, runner, executor) = marked_executor();
    runner.set_start(Some(start_output(
        "active",
        "running",
        monotonic_now_us() + 1,
    )));
    let snapshot = refresh(&executor);
    assert!(matches!(
        snapshot.remote_config,
        RemoteConfigState::Keys(RemoteKeys {
            allow_unlock: false,
            ..
        })
    ));
    assert_eq!(snapshot.state(Feature::RemoteUnlock), FeatureState::Off);
    assert_eq!(snapshot.state(Feature::InternetAccess), FeatureState::On);
    // Cleared: the next probe is the plain probe (one unit read, no start read).
    runner.take_calls();
    runner.set_start(Some(start_output("active", "running", 1)));
    assert_eq!(
        refresh(&executor).state(Feature::RemoteUnlock),
        FeatureState::Off
    );
    let calls = runner.take_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].1, unit_show_command().1);
}

#[test]
fn test_549_stopped_unit_clears_the_mark() {
    for (active, sub) in [
        ("inactive", "dead"),
        ("failed", "failed"),
        ("activating", "auto-restart"),
    ] {
        let (_fx, runner, executor) = marked_executor();
        runner.set_start(Some(start_output(active, sub, 1)));
        let snapshot = refresh(&executor);
        assert_eq!(
            snapshot.state(Feature::RemoteUnlock),
            FeatureState::Off,
            "{active}/{sub}"
        );
    }
}

#[test]
fn test_549_start_read_is_bounded() {
    let (_fx, runner, executor) = marked_executor();
    runner.set_start(Some(start_output("active", "running", 1)));
    refresh(&executor);
    let calls = runner.take_calls();
    let (program, args) = companion_start_command();
    let start_calls: Vec<&Call> = calls.iter().filter(|c| c.1 == args).collect();
    assert_eq!(start_calls.len(), 1, "{calls:?}");
    assert_eq!(start_calls[0].0, program);
    assert_eq!(start_calls[0].2, Some(USER_SYSTEMCTL_TIMEOUT));
    assert_eq!(start_calls[0].3, MAX_UNIT_SHOW_BYTES);
}

// ---------------------------------------------------------------------------------------------
// GRR5: retrying the switch while marked restarts even though the file is already off
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_retry_while_marked_restarts_without_an_edit() {
    let (fx, runner, executor) = marked_executor();
    let written = std::fs::read_to_string(&fx.config).unwrap();
    runner.set_restart_ok(true);
    assert_eq!(
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))),
        Ok(())
    );
    let calls = runner.take_calls();
    assert!(
        calls.iter().any(|c| c.1 == companion_restart_command().1),
        "the retry runs try-restart: {calls:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&fx.config).unwrap(),
        written,
        "nothing rewritten"
    );
    // The confirmed restart cleared the mark.
    runner.set_start(Some(start_output("active", "running", 1)));
    assert_eq!(
        refresh(&executor).state(Feature::RemoteUnlock),
        FeatureState::Off
    );
}

#[test]
fn test_549_failed_retry_keeps_the_mark() {
    let (_fx, runner, executor) = marked_executor();
    let error =
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))).unwrap_err();
    assert!(error.starts_with("Saved, but"), "{error}");
    runner.set_start(Some(start_output("active", "running", 1)));
    assert_rows(&refresh(&executor), FeatureState::Unknown);
}

// ---------------------------------------------------------------------------------------------
// GRR6: no mark without a write, nor after a confirmed restart
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_no_mark_without_a_write_or_after_a_confirmed_restart() {
    // Refused before any write (not valid TOML).
    let fx = fixture("allow_unlock = \n");
    let runner = KeyedRunner::new(false);
    let executor = SystemFeatureExecutor::new(fx.paths.clone(), runner.clone());
    assert!(applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))).is_err());
    runner.take_calls();
    refresh(&executor);
    assert_eq!(runner.take_calls().len(), 1, "plain probe only");

    // Already off, nothing pending: still a no-op that runs nothing.
    let fx = fixture("allow_unlock = false\n");
    let runner = KeyedRunner::new(false);
    let executor = SystemFeatureExecutor::new(fx.paths.clone(), runner.clone());
    assert_eq!(
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))),
        Ok(())
    );
    assert!(runner.take_calls().is_empty());

    // A confirmed restart leaves no mark.
    let fx = fixture(ALL_ON);
    let runner = KeyedRunner::new(true);
    let executor = SystemFeatureExecutor::new(fx.paths.clone(), runner.clone());
    assert_eq!(
        applied(executor.execute(FeatureAction::DisableRemote(RemoteSwitch::Unlock))),
        Ok(())
    );
    runner.take_calls();
    runner.set_start(Some(start_output("active", "running", 1)));
    let snapshot = refresh(&executor);
    assert_eq!(snapshot.state(Feature::RemoteUnlock), FeatureState::Off);
    assert_eq!(runner.take_calls().len(), 1, "plain probe only");
}

// ---------------------------------------------------------------------------------------------
// GRR7: state and routing of unconfirmed keys
// ---------------------------------------------------------------------------------------------

#[test]
fn test_549_unconfirmed_keys_show_unknown_and_route_off_to_the_executor() {
    let keys = RemoteKeys {
        allow_unlock: false,
        allow_funnel: true,
        camera_view: true,
        ..RemoteKeys::default()
    };
    let snapshot = FeatureSnapshot {
        remote_unit: UnitState::Active,
        remote_config: RemoteConfigState::Unconfirmed(keys),
        daemon_remote_view: Some(true),
        ..FeatureSnapshot::unknown()
    };
    assert_rows(&snapshot, FeatureState::Unknown);
    assert_eq!(snapshot.state(Feature::PhoneCompanion), FeatureState::On);
    for feature in REMOTE_ROWS {
        let switch = soos_gui::onboarding::remote_switch(feature).unwrap();
        assert_eq!(
            toggle_route(&snapshot, feature, false),
            ToggleRoute::Action(FeatureAction::DisableRemote(switch)),
            "{feature:?}"
        );
        // Turning on stays a shown command.
        assert!(matches!(
            toggle_route(&snapshot, feature, true),
            ToggleRoute::Command(_)
        ));
    }
    // Not installed still wins.
    let snapshot = FeatureSnapshot {
        remote_unit: UnitState::NotInstalled,
        ..snapshot
    };
    assert_rows(&snapshot, FeatureState::NotInstalled);
}

/// GRR9: turning the camera view on with unconfirmed keys whose file value already enables
/// `camera_view` routes like confirmed keys: only the daemon side is shown, not the
/// `remote.toml` key command.
#[test]
fn test_549_unconfirmed_camera_view_key_routes_on_to_the_daemon_command() {
    let keys = RemoteKeys {
        camera_view: true,
        ..RemoteKeys::default()
    };
    let confirmed = FeatureSnapshot {
        remote_unit: UnitState::Active,
        remote_config: RemoteConfigState::Keys(keys),
        daemon_remote_view: Some(false),
        ..FeatureSnapshot::unknown()
    };
    let unconfirmed = FeatureSnapshot {
        remote_config: RemoteConfigState::Unconfirmed(keys),
        ..confirmed
    };
    let expected = toggle_route(&confirmed, Feature::CameraView, true);
    let ToggleRoute::Command(text) = &expected else {
        panic!("confirmed keys must show a command: {expected:?}");
    };
    assert!(text.contains("[preview]"), "{text}");
    assert_eq!(
        toggle_route(&unconfirmed, Feature::CameraView, true),
        expected
    );
}
