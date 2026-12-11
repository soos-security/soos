//! Contract of the `soos-gui` intruder alarm switch (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.9, finding F11; test contract §1b.11 tests 31 to
//! 33; matrix ITA17): the GUI reads `remote.toml` and the state file, writes only the state
//! file (`by: pc`, mode 0600), never `remote.toml`, and refuses as root.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_gui::feature_control::{
    FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput, ProgramRunner,
    SystemFeatureExecutor,
};
use soos_gui::intruder_switch::{
    probe_intruder, subtitle_off, IntruderSnapshot, ROOT_REFUSAL, ROW_TITLE, SUBTITLE_ARMED,
    SUBTITLE_KILL_SWITCH, SUBTITLE_UNREADABLE, WRITE_FAILED,
};

const STATE_FILE: &str = "remote-intruder-alarm.json";
const BASE: &str = "allowed_logins = [\"owner@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\npassword_alerts = true\nring = true\n";

fn uid() -> u32 {
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap()
}

/// A program runner that records every call (none is expected).
#[derive(Default)]
struct NoPrograms(Mutex<Vec<String>>);

impl ProgramRunner for NoPrograms {
    fn run(
        &self,
        program: &str,
        _args: &[String],
        _deadline: Option<Duration>,
        _max_stdout: usize,
    ) -> Result<ProgramOutput, String> {
        self.0.lock().unwrap().push(program.to_string());
        Err("no program may run".to_string())
    }
}

/// A 0700 config directory with `remote.toml` (mode 0600) holding `extra`.
fn config_dir(extra: &str) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let toml = d.path().join("remote.toml");
    fs::write(&toml, format!("{BASE}{extra}")).unwrap();
    fs::set_permissions(&toml, fs::Permissions::from_mode(0o600)).unwrap();
    (d, toml)
}

fn paths(remote_toml: &Path, running_as_root: bool) -> FeaturePaths {
    let dir = remote_toml.parent().unwrap();
    FeaturePaths {
        etc_dir: dir.join("etc"),
        network_lock_rule: dir.join("rule"),
        network_lock_rfkill: dir.join("rfkill"),
        daemon_config: dir.join("daemon.toml"),
        remote_config: Some(remote_toml.to_path_buf()),
        running_as_root,
        uid: uid(),
    }
}

fn apply(paths: FeaturePaths, armed: bool) -> (Result<(), String>, Arc<NoPrograms>) {
    let runner = Arc::new(NoPrograms::default());
    let executor = SystemFeatureExecutor::new(paths, runner.clone());
    let action = FeatureAction::SetIntruderAlarm(armed);
    match executor.execute(action) {
        FeatureOutcome::Applied { action: a, result } => {
            assert_eq!(a, action);
            (result, runner)
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

fn write_state(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

// ---------------------------------------------------------------------------------------
// Test 31 — probe
// ---------------------------------------------------------------------------------------

/// ITA17 (test 31): the feature key on and off; the state file armed, disarmed or missing.
#[test]
fn test_ita17_probe_feature_key_and_state() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    assert_eq!(
        probe_intruder(&toml, uid()),
        Some(IntruderSnapshot {
            feature_on: true,
            threshold: 3,
            armed: Some(false),
        }),
        "no state file: disarmed"
    );
    write_state(
        &d.path().join(STATE_FILE),
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"phone"}"#,
    );
    assert_eq!(probe_intruder(&toml, uid()).unwrap().armed, Some(true));

    let (_d2, off) = config_dir("");
    let snap = probe_intruder(&off, uid()).unwrap();
    assert!(!snap.feature_on);
    let (_d3, explicit_off) = config_dir("intruder_alarm = false\n");
    assert!(!probe_intruder(&explicit_off, uid()).unwrap().feature_on);
}

/// ITA17 (test 31): threshold read; absent or invalid → 3.
#[test]
fn test_ita17_probe_threshold_default_and_invalid() {
    for (extra, expected) in [
        ("intruder_alarm = true\nintruder_alarm_threshold = 5\n", 5),
        ("intruder_alarm = true\nintruder_alarm_threshold = 10\n", 10),
        ("intruder_alarm = true\n", 3),
        ("intruder_alarm = true\nintruder_alarm_threshold = 0\n", 3),
        ("intruder_alarm = true\nintruder_alarm_threshold = 11\n", 3),
        ("intruder_alarm = true\nintruder_alarm_threshold = -1\n", 3),
        (
            "intruder_alarm = true\nintruder_alarm_threshold = \"4\"\n",
            3,
        ),
    ] {
        let (_d, toml) = config_dir(extra);
        let snap = probe_intruder(&toml, uid()).unwrap_or_else(|| panic!("{extra}"));
        assert_eq!(snap.threshold, expected, "{extra}");
    }
}

/// ITA17 (test 31): a malformed or insecure state file → `armed: None`.
#[test]
fn test_ita17_probe_malformed_state_file_is_unreadable() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    let state = d.path().join(STATE_FILE);
    for (body, mode) in [
        ("{not json", 0o600),
        (
            r#"{"v":2,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
            0o600,
        ),
        (
            r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
            0o644,
        ),
    ] {
        fs::write(&state, body).unwrap();
        fs::set_permissions(&state, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            probe_intruder(&toml, uid()).unwrap().armed,
            None,
            "{body} {mode:o}"
        );
    }
}

/// ITA17 (test 31): a missing or invalid `remote.toml` → `None`.
#[test]
fn test_ita17_probe_missing_or_invalid_remote_toml() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(probe_intruder(&d.path().join("remote.toml"), uid()), None);
    let (_d, toml) = config_dir("");
    fs::write(&toml, "this is = = not toml").unwrap();
    assert_eq!(probe_intruder(&toml, uid()), None);
}

// ---------------------------------------------------------------------------------------
// Test 32 — the write
// ---------------------------------------------------------------------------------------

/// ITA17 (test 32): `SetIntruderAlarm(true/false)` writes `by: pc` with mode 0600; the bytes
/// of `remote.toml` are unchanged; no program runs.
#[test]
fn test_ita17_set_intruder_alarm_writes_only_the_state_file() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    let before = fs::read(&toml).unwrap();
    let state = d.path().join(STATE_FILE);
    for armed in [true, false, true] {
        let (result, runner) = apply(paths(&toml, false), armed);
        assert_eq!(result, Ok(()), "armed = {armed}");
        assert!(runner.0.lock().unwrap().is_empty(), "no program runs");
        let meta = fs::symlink_metadata(&state).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.mode() & 0o777, 0o600);
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert_eq!(v["v"], 1);
        assert_eq!(v["armed"], armed);
        assert_eq!(v["by"], "pc");
        assert_eq!(fs::read(&toml).unwrap(), before, "remote.toml untouched");
        assert_eq!(probe_intruder(&toml, uid()).unwrap().armed, Some(armed));
    }
}

/// ITA17 (test 32): the action is not privileged (no Polkit dialog).
#[test]
fn test_ita17_set_intruder_alarm_is_not_privileged() {
    assert!(!FeatureAction::SetIntruderAlarm(true).is_privileged());
    assert!(!FeatureAction::SetIntruderAlarm(false).is_privileged());
}

/// ITA17 (test 32): a write failure (group-writable directory) reports the fixed message.
#[test]
fn test_ita17_set_intruder_alarm_write_failure_message() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o770)).unwrap();
    let (result, _) = apply(paths(&toml, false), true);
    assert_eq!(result, Err(WRITE_FAILED.to_string()));
    assert_eq!(WRITE_FAILED, "Could not save the setting.");
    assert!(!d.path().join(STATE_FILE).exists());
}

// ---------------------------------------------------------------------------------------
// Test 33 — root
// ---------------------------------------------------------------------------------------

/// ITA17 (test 33, F11): as root no write occurs and the action reports the fixed refusal.
#[test]
fn test_ita17_set_intruder_alarm_refused_as_root() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    let before = fs::read(&toml).unwrap();
    for armed in [true, false] {
        let (result, runner) = apply(paths(&toml, true), armed);
        assert_eq!(result, Err(ROOT_REFUSAL.to_string()));
        assert!(runner.0.lock().unwrap().is_empty());
    }
    assert!(
        !d.path().join(STATE_FILE).exists(),
        "root's state file is never created"
    );
    assert_eq!(fs::read(&toml).unwrap(), before);
    assert_eq!(
        ROOT_REFUSAL,
        "Run soos-gui as your own user to arm the intruder alarm."
    );
}

/// ITA17: the fixed texts of the row (§1b.9).
#[test]
fn test_ita17_row_texts() {
    assert_eq!(ROW_TITLE, "Intruder alarm");
    assert_eq!(
        subtitle_off(3),
        "Rings at full volume after 3 wrong passwords on the lock screen."
    );
    assert_eq!(SUBTITLE_ARMED, "Armed. Disarm it here or from your phone.");
    assert_eq!(
        SUBTITLE_UNREADABLE,
        "The saved setting could not be read; it is treated as off."
    );
    assert_eq!(
        SUBTITLE_KILL_SWITCH,
        "Armed, but soos is turned off on this PC (/etc/soos/disabled)."
    );
}
