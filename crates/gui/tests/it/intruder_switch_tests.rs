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
    probe_intruder, probe_intruder_in, IntruderSnapshot, ROOT_REFUSAL, SUBTITLE_FLASHING,
    WRITE_FAILED,
};
use soos_gui::onboarding::{FeatureSnapshot, RemoteConfigState, UnitState};
use soos_gui::settings_state::{read, Acts, Reading, Says};
use soos_settings::Value;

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
    match executor.execute(action.clone()) {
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

/// What the page Settings knows of this PC, with face unlock on or off.
fn page(paths: &FeaturePaths, face_unlock: bool) -> Reading {
    let mut features = FeatureSnapshot::unknown();
    features.running_as_root = paths.running_as_root;
    features.global_disabled = Some(!face_unlock);
    features.daemon_running = Some(true);
    features.remote_unit = UnitState::Active;
    features.remote_config = RemoteConfigState::Keys(Default::default());
    let system = paths.etc_dir.parent().unwrap();
    read(paths, system, features, &NoPrograms::default())
}

/// The row of the alarm: what it says and whether its switch is on (`None`: no switch).
fn alarm_row(reading: &Reading) -> (Says, Option<bool>) {
    let row = reading.row(soos_settings::entry("alarm.armed").unwrap());
    let on = match row.acts {
        Acts::Switch { on, .. } => Some(on),
        _ => None,
    };
    (row.says, on)
}

fn note(text: &str) -> Says {
    Says::Note(text.to_owned())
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
            flashing: false,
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
        "Run soos as your own user to arm the intruder alarm."
    );
}

/// ITA17: the fixed texts of the row (§1b.9), on the page Settings since GitHub #920: off, armed,
/// not readable (shown as off), armed under the kill switch, and as root.
#[test]
fn test_ita17_row_texts() {
    let entry = soos_settings::entry("alarm.armed").unwrap();
    assert_eq!(entry.title, "Arm the alarm");
    assert_eq!(
        entry.sentence,
        "After several wrong passwords on the lock screen, this PC rings at full volume for 30 \
         seconds. Some lock screens also flash red until you unlock this PC or turn the alarm \
         off. It never unlocks this PC."
    );
    let (d, toml) = config_dir("intruder_alarm = true\n");
    let state = d.path().join(STATE_FILE);
    let user = paths(&toml, false);
    let off = page(&user, true);
    assert_eq!(alarm_row(&off), (Says::Nothing, Some(false)));
    assert_eq!(
        off.known.value("alarm.threshold"),
        Some(Value::Number(3)),
        "the row under it says after how many"
    );

    write_state(
        &state,
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
    );
    assert_eq!(alarm_row(&page(&user, true)), (Says::Nothing, Some(true)));
    assert_eq!(
        alarm_row(&page(&user, false)),
        (note("Armed, but soos is turned off on this PC"), Some(true))
    );
    assert_eq!(alarm_row(&page(&paths(&toml, true), true)).1, None);

    write_state(&state, "{not json");
    assert_eq!(
        alarm_row(&page(&user, true)),
        (
            note("The saved setting could not be read; it is treated as off"),
            Some(false)
        )
    );
}

// ---------------------------------------------------------------------------------------
// Part 2b test 18 — the flashing state from the runtime signal file (ITA34)
// ---------------------------------------------------------------------------------------

const SIGNAL_FILE: &str = "soos-intruder-alarm.json";
const SINCE: u64 = 1_765_450_000_000;
const REFRESHED: u64 = SINCE + 20_000;

/// The v2 signal of a flash refreshed at `refreshed`.
fn v2_signal(refreshed: u64) -> String {
    format!(
        "{{\"v\":2,\"flash\":true,\"since_unix_ms\":{SINCE},\"refreshed_unix_ms\":{refreshed},\"until_unix_ms\":{}}}",
        refreshed + 35_000
    )
}

/// A 0700 runtime directory holding `body` (mode 0600) as the signal file.
fn runtime_dir(body: &str) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    write_state(&d.path().join(SIGNAL_FILE), body);
    d
}

/// ITA34 (Part 2b test 18): a live v2 signal file in the given runtime directory gives
/// `flashing: true`. The notice says that disarming never unlocks the PC; that it is shown exactly
/// while the alarm is armed and flashes is GitHub #920 `app::tests`.
#[test]
fn test_ita34_probe_in_live_signal_gives_flashing_and_subtitle() {
    assert_eq!(
        SUBTITLE_FLASHING,
        "The alarm went off. The lock screen flashes until you disarm it here or from your phone, or unlock this PC. Disarming never unlocks this PC."
    );
    let (d, toml) = config_dir("intruder_alarm = true\n");
    write_state(
        &d.path().join(STATE_FILE),
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
    );
    let run = runtime_dir(&v2_signal(REFRESHED));
    for now in [REFRESHED - 1000, REFRESHED, REFRESHED + 34_999] {
        let snap = probe_intruder_in(&toml, uid(), Some(run.path()), now).unwrap();
        assert!(snap.flashing, "live at {now}");
        assert_eq!(snap.armed, Some(true));
    }
    let quiet = probe_intruder_in(&toml, uid(), Some(run.path()), REFRESHED + 35_000).unwrap();
    assert!(!quiet.flashing, "expired");
    assert_eq!(quiet.armed, Some(true));
}

/// ITA34 (Part 2b test 18): a v1, expired, oversized, idle, malformed or symlinked file, a
/// missing file and `runtime_dir: None` all give `flashing: false`.
#[test]
fn test_ita34_probe_in_refuses_stale_or_foreign_signals() {
    let (_d, toml) = config_dir("intruder_alarm = true\n");
    let now = REFRESHED + 1000;
    let v1 = format!(
        "{{\"v\":1,\"ringing\":true,\"started_unix_ms\":{REFRESHED},\"until_unix_ms\":{}}}",
        REFRESHED + 35_000
    );
    let live = v2_signal(REFRESHED);
    let oversized = format!("{live:<257}");
    assert_eq!(oversized.len(), 257);
    let cases = [
        ("v1", v1),
        ("expired", v2_signal(now - 35_000)),
        ("oversized", oversized),
        (
            "idle",
            r#"{"v":2,"flash":false,"since_unix_ms":0,"refreshed_unix_ms":0,"until_unix_ms":0}"#
                .to_string(),
        ),
        ("malformed", "{not json".to_string()),
    ];
    for (name, body) in cases {
        let run = runtime_dir(&body);
        let snap = probe_intruder_in(&toml, uid(), Some(run.path()), now).unwrap();
        assert!(!snap.flashing, "{name}");
    }

    // The same live document is accepted at 256 bytes (the bound is the parser's).
    let at_limit = format!("{live:<256}");
    let run = runtime_dir(&at_limit);
    assert!(
        probe_intruder_in(&toml, uid(), Some(run.path()), now)
            .unwrap()
            .flashing,
        "256 bytes are read"
    );

    // A symlink to a live file is never followed.
    let target_dir = runtime_dir(&live);
    let run = tempfile::tempdir().unwrap();
    fs::set_permissions(run.path(), fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(
        target_dir.path().join(SIGNAL_FILE),
        run.path().join(SIGNAL_FILE),
    )
    .unwrap();
    assert!(
        !probe_intruder_in(&toml, uid(), Some(run.path()), now)
            .unwrap()
            .flashing,
        "symlink"
    );

    // Missing file; no runtime directory.
    let empty = tempfile::tempdir().unwrap();
    assert!(
        !probe_intruder_in(&toml, uid(), Some(empty.path()), now)
            .unwrap()
            .flashing,
        "missing file"
    );
    assert!(
        !probe_intruder_in(&toml, uid(), None, now).unwrap().flashing,
        "runtime_dir: None"
    );
}

/// ITA34 (Part 2b test 18): `probe_intruder` never reads a runtime directory: it equals
/// `probe_intruder_in(.., None, 0)` and stays `flashing: false` even when a signal live at
/// time 0 sits next to `remote.toml`.
#[test]
fn test_ita34_probe_intruder_never_reads_a_runtime_dir() {
    let (d, toml) = config_dir("intruder_alarm = true\n");
    write_state(&d.path().join(SIGNAL_FILE), &v2_signal(0));
    let snap = probe_intruder(&toml, uid()).unwrap();
    assert!(!snap.flashing);
    assert_eq!(Some(snap), probe_intruder_in(&toml, uid(), None, 0));
    // The same file is live at 0 when it is read as a runtime directory.
    assert!(
        probe_intruder_in(&toml, uid(), Some(d.path()), 0)
            .unwrap()
            .flashing,
        "the file next to remote.toml is live at time 0"
    );
}

// ---------------------------------------------------------------------------------------
// GitHub #839 — the effective threshold and its origin (architect spec
// `AI/architect_spec_intruder_threshold_phone.md` §6; test contract §10 tests 41 to 43;
// matrix ITA70)
// ---------------------------------------------------------------------------------------

use soos_gui::intruder_switch::{probe_intruder_threshold, ThresholdInfo, ThresholdOrigin};

/// The phone-set threshold file of the spec (literal on purpose).
const THRESHOLD_FILE: &str = "remote-intruder-threshold.json";

/// Writes the threshold file next to `remote.toml` as `soos-remote` would (0600).
fn write_threshold_file(dir: &Path, threshold: u64) {
    write_state(
        &dir.join(THRESHOLD_FILE),
        &format!(
            r#"{{"v":1,"threshold":{threshold},"changed_unix_ms":1765700000000,"by":"phone"}}"#
        ),
    );
}

/// ITA70 (test 41): no key and no file → 3 `Default`; key 5 → 5 `RemoteToml`; file 4 and key
/// 5 → 4 `Phone` with config 5; a corrupt file → 5 `RemoteToml`, `file_unreadable`; a missing
/// `remote.toml` → `None`.
#[test]
fn test_ita70_probe_threshold_origin() {
    let (_d, toml) = config_dir("intruder_alarm = true\n");
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 3,
            origin: ThresholdOrigin::Default,
            config: 3,
            file_unreadable: false,
        })
    );
    let (_d, toml) = config_dir("intruder_alarm = true\nintruder_alarm_threshold = 11\n");
    assert_eq!(
        probe_intruder_threshold(&toml, uid()).map(|i| (i.effective, i.origin)),
        Some((3, ThresholdOrigin::Default)),
        "an invalid key is the default"
    );

    let (d, toml) = config_dir("intruder_alarm = true\nintruder_alarm_threshold = 5\n");
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 5,
            origin: ThresholdOrigin::RemoteToml,
            config: 5,
            file_unreadable: false,
        })
    );
    write_threshold_file(d.path(), 4);
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 4,
            origin: ThresholdOrigin::Phone,
            config: 5,
            file_unreadable: false,
        })
    );
    write_state(&d.path().join(THRESHOLD_FILE), "{not json");
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 5,
            origin: ThresholdOrigin::RemoteToml,
            config: 5,
            file_unreadable: true,
        })
    );
    write_threshold_file(d.path(), 11);
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 5,
            origin: ThresholdOrigin::RemoteToml,
            config: 5,
            file_unreadable: true,
        }),
        "an out-of-range file is unreadable, never clamped"
    );

    let (d, toml) = config_dir("intruder_alarm = true\n");
    write_threshold_file(d.path(), 7);
    assert_eq!(
        probe_intruder_threshold(&toml, uid()),
        Some(ThresholdInfo {
            effective: 7,
            origin: ThresholdOrigin::Phone,
            config: 3,
            file_unreadable: false,
        }),
        "a phone value without the key"
    );
    let missing = d.path().join("absent.toml");
    assert_eq!(probe_intruder_threshold(&missing, uid()), None);
}

/// ITA70 (test 42): the snapshot's threshold is the effective one: a valid file 4 with key 5
/// gives `threshold == 4` and a page that says 4; without the file every result is the
/// `remote.toml` one.
#[test]
fn test_ita70_snapshot_threshold_is_effective() {
    let (d, toml) = config_dir("intruder_alarm = true\nintruder_alarm_threshold = 5\n");
    assert_eq!(probe_intruder(&toml, uid()).unwrap().threshold, 5);
    write_threshold_file(d.path(), 4);
    let snap = probe_intruder(&toml, uid()).unwrap();
    assert_eq!(snap.threshold, 4, "the phone value wins");
    assert_eq!(snap.armed, Some(false), "the threshold file never arms");
    assert_eq!(
        page(&paths(&toml, false), true)
            .known
            .value("alarm.threshold"),
        Some(Value::Number(4))
    );
    assert_eq!(
        probe_intruder_in(&toml, uid(), None, 0).unwrap().threshold,
        4,
        "probe_intruder_in agrees"
    );
    write_state(&d.path().join(THRESHOLD_FILE), "{not json");
    assert_eq!(
        probe_intruder(&toml, uid()).unwrap().threshold,
        5,
        "a corrupt file falls back to remote.toml"
    );
}

/// ITA70 (test 43): the page says how many wrong passwords ring the alarm and who said so, for
/// each origin, and that a value saved from the phone could not be read.
#[test]
fn test_ita70_threshold_line_texts() {
    let phone = "Set from the phone";
    let file = "From the settings file";
    let broken = "The value saved from the phone could not be read";
    for (key, saved, effective, text) in [
        (Some(5), Some("4"), 4, phone),
        (None, Some("1"), 1, phone),
        (Some(5), None, 5, file),
        (Some(1), None, 1, file),
        (None, None, 3, "Default"),
        (Some(5), Some("broken"), 5, broken),
        (None, Some("broken"), 3, broken),
    ] {
        let line = key.map_or(String::new(), |n| {
            format!("intruder_alarm_threshold = {n}\n")
        });
        let (d, toml) = config_dir(&format!("intruder_alarm = true\n{line}"));
        match saved.map(str::parse) {
            Some(Ok(n)) => write_threshold_file(d.path(), n),
            Some(Err(_)) => write_state(&d.path().join(THRESHOLD_FILE), "{not json"),
            None => {}
        }
        let reading = page(&paths(&toml, false), true);
        let entry = soos_settings::entry("alarm.threshold").unwrap();
        assert_eq!(
            reading.row(entry).says,
            Says::Value(effective.to_string()),
            "{key:?} {saved:?}"
        );
        assert_eq!(reading.threshold_note(), Some(text), "{key:?} {saved:?}");
    }
}
