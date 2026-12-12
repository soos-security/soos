//! The intruder alarm switch of `soos-gui` (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.9, finding F11).
//!
//! - [`probe_intruder`] reads `remote.toml` through the bounded user-file read (the
//!   `intruder_alarm` key and the threshold) and the armed-state file next to it through
//!   `soos_intruder::read_state`.
//! - [`set_intruder_alarm`] (the body of `FeatureAction::SetIntruderAlarm`, run off the UI
//!   thread by `FeatureRunner`) writes only the state file (`by: pc`, mode 0600). It never
//!   opens `remote.toml` for writing; no GUI path turns `intruder_alarm` on or off. As root it
//!   refuses with [`ROOT_REFUSAL`] and writes nothing.
//!
//! `RemoteKeys`, `FeatureSnapshot`, `REMOTE_KEY_NAMES` and `RemoteSwitch` are unchanged.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use soos_intruder::{read_state, state_path_next_to, write_state, ArmSource, Threshold};

use crate::feature_control::{FeaturePaths, MAX_REMOTE_CONFIG_BYTES};
use crate::onboarding::read_user_file_bounded;

/// Row title.
pub const ROW_TITLE: &str = "Intruder alarm";
/// The refusal when `soos-gui` runs as root (the row is shown disabled with it).
pub const ROOT_REFUSAL: &str = "Run soos-gui as your own user to arm the intruder alarm.";
/// Subtitle while armed.
pub const SUBTITLE_ARMED: &str = "Armed. Disarm it here or from your phone.";
/// Subtitle when the state file cannot be read.
pub const SUBTITLE_UNREADABLE: &str = "The saved setting could not be read; it is treated as off.";
/// Subtitle while armed under the kill switch.
pub const SUBTITLE_KILL_SWITCH: &str =
    "Armed, but soos is turned off on this PC (/etc/soos/disabled).";
/// Subtitle while armed and the lock screen flashes (spec §2b.5).
pub const SUBTITLE_FLASHING: &str = "The alarm went off: the lock screen flashes until you disarm it here or from your phone, or unlock the PC. Disarming never unlocks the PC.";
/// The message of a failed write.
pub const WRITE_FAILED: &str = "Could not save the setting.";

/// What the GUI shows of the intruder alarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntruderSnapshot {
    /// The `intruder_alarm` key of `remote.toml` is true.
    pub feature_on: bool,
    /// `intruder_alarm_threshold`, 3 when absent or invalid.
    pub threshold: u8,
    /// The state file: `None` when unreadable (treated as off), `Some(false)` when missing.
    pub armed: Option<bool>,
    /// A live v2 alarm signal file says the lights should flash (spec §2b.5); `false` without
    /// a runtime directory.
    pub flashing: bool,
}

/// The subtitle while disarmed: `Rings at full volume after {n} wrong passwords on the lock
/// screen.`
#[must_use]
pub fn subtitle_off(threshold: u8) -> String {
    format!("Rings at full volume after {threshold} wrong passwords on the lock screen.")
}

/// Reads the switch state; `None` when `remote.toml` is missing or invalid. Never reads a
/// runtime directory: equals `probe_intruder_in(remote_toml, uid, None, 0)`.
#[must_use]
pub fn probe_intruder(remote_toml: &Path, uid: u32) -> Option<IntruderSnapshot> {
    probe_intruder_in(remote_toml, uid, None, 0)
}

/// [`probe_intruder`], plus `flashing` from `runtime_dir/soos-intruder-alarm.json` (bounded
/// read, no symlink following, `parse_alarm_signal` and `is_live(now_unix_ms)`; spec §2b.5,
/// Revision 8). `runtime_dir: None` gives `flashing: false`.
///
/// Part 2b TDD stub (GitHub #743): the runtime directory is not read yet.
#[must_use]
pub fn probe_intruder_in(
    remote_toml: &Path,
    uid: u32,
    runtime_dir: Option<&Path>,
    now_unix_ms: u64,
) -> Option<IntruderSnapshot> {
    let _ = (runtime_dir, now_unix_ms);
    let bytes = read_user_file_bounded(remote_toml, MAX_REMOTE_CONFIG_BYTES).ok()??;
    let text = String::from_utf8(bytes).ok()?;
    let table = text.parse::<toml::Table>().ok()?;
    let feature_on = matches!(
        table.get("intruder_alarm"),
        Some(toml::Value::Boolean(true))
    );
    let threshold = match table.get("intruder_alarm_threshold") {
        Some(toml::Value::Integer(raw)) => u64::try_from(*raw)
            .ok()
            .and_then(|value| Threshold::new(value).ok())
            .unwrap_or_default(),
        _ => Threshold::default_threshold(),
    }
    .get();
    let armed = match state_path_next_to(remote_toml) {
        Some(path) => match read_state(&path, uid) {
            Ok(Some((state, _))) => Some(state.armed),
            Ok(None) => Some(false),
            Err(_) => None,
        },
        None => None,
    };
    Some(IntruderSnapshot {
        feature_on,
        threshold,
        armed,
        flashing: false,
    })
}

/// Arms or disarms by writing the state file next to `paths.remote_config`.
///
/// # Errors
/// [`ROOT_REFUSAL`] as root, [`WRITE_FAILED`] on any write error or without a configuration
/// directory.
pub fn set_intruder_alarm(paths: &FeaturePaths, armed: bool) -> Result<(), String> {
    if paths.running_as_root {
        return Err(ROOT_REFUSAL.to_string());
    }
    let path = paths
        .remote_config
        .as_deref()
        .and_then(state_path_next_to)
        .ok_or_else(|| WRITE_FAILED.to_string())?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    write_state(&path, paths.uid, armed, ArmSource::Pc, now_ms)
        .map_err(|_| WRITE_FAILED.to_string())
}

/// The subtitle of the row (§1b.9): the root refusal, the unreadable state, armed under the
/// kill switch, armed, or the disarmed description with the threshold.
#[must_use]
pub fn row_subtitle(
    snapshot: &IntruderSnapshot,
    running_as_root: bool,
    kill_switch: bool,
) -> String {
    if running_as_root {
        return ROOT_REFUSAL.to_string();
    }
    match snapshot.armed {
        None => SUBTITLE_UNREADABLE.to_string(),
        Some(true) if kill_switch => SUBTITLE_KILL_SWITCH.to_string(),
        Some(true) => SUBTITLE_ARMED.to_string(),
        Some(false) => subtitle_off(snapshot.threshold),
    }
}
