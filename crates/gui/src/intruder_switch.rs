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
//! - [`probe_intruder_in`] adds the `flashing` state from the runtime alarm signal file (spec
//!   §2b.5): a bounded, owner-checked read; never a call to the service, never a write.
//! - The threshold is the effective one (GitHub #839): the phone value of
//!   `remote-intruder-threshold.json` while that file is valid, else `intruder_alarm_threshold`,
//!   else 3 (`soos_intruder::effective_threshold`). [`probe_intruder_threshold`] adds its
//!   origin for the [`threshold_line`]. The GUI only reads that file, and reads `remote.toml`
//!   live, while `soos-remote` uses the `remote.toml` value read at its start.
//!
//! `RemoteKeys`, `FeatureSnapshot`, `REMOTE_KEY_NAMES` and `RemoteSwitch` are unchanged.

#![forbid(unsafe_code)]

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use soos_intruder::alarm_signal::{
    parse_alarm_signal, ALARM_SIGNAL_FILE_NAME, MAX_ALARM_SIGNAL_BYTES,
};
use soos_intruder::{
    effective_threshold, read_state, read_threshold, state_path_next_to, threshold_path_next_to,
    write_state, ArmSource, EffectiveThreshold, Threshold, ThresholdSource,
};

use crate::feature_control::{FeaturePaths, MAX_REMOTE_CONFIG_BYTES};
use crate::onboarding::{read_user_file_bounded, read_user_file_bounded_if};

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
    /// The effective threshold: the phone value when its file is valid, else
    /// `intruder_alarm_threshold`, else 3.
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
#[must_use]
pub fn probe_intruder_in(
    remote_toml: &Path,
    uid: u32,
    runtime_dir: Option<&Path>,
    now_unix_ms: u64,
) -> Option<IntruderSnapshot> {
    let (table, key) = read_remote_toml(remote_toml)?;
    let feature_on = matches!(
        table.get("intruder_alarm"),
        Some(toml::Value::Boolean(true))
    );
    let threshold = effective_of(remote_toml, uid, key).threshold.get();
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
        flashing: runtime_dir.is_some_and(|dir| signal_live(dir, uid, now_unix_ms)),
    })
}

/// Where the threshold the GUI shows comes from (GitHub #839, spec §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdOrigin {
    /// `intruder_alarm_threshold` absent or invalid and no valid threshold file: 3.
    Default,
    /// `intruder_alarm_threshold` of `remote.toml`.
    RemoteToml,
    /// The threshold file saved from the phone.
    Phone,
}

/// The threshold line of the intruder row (GitHub #839, spec §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThresholdInfo {
    /// The threshold the alarm uses.
    pub effective: u8,
    /// Where it comes from.
    pub origin: ThresholdOrigin,
    /// The `remote.toml` value (3 when absent or invalid).
    pub config: u8,
    /// The threshold file exists but could not be used.
    pub file_unreadable: bool,
}

/// `remote.toml` as a table (bounded user-file read) and its valid `intruder_alarm_threshold`
/// (`None` when absent or invalid).
fn read_remote_toml(remote_toml: &Path) -> Option<(toml::Table, Option<Threshold>)> {
    let bytes = read_user_file_bounded(remote_toml, MAX_REMOTE_CONFIG_BYTES).ok()??;
    let text = String::from_utf8(bytes).ok()?;
    let table = text.parse::<toml::Table>().ok()?;
    let key = match table.get("intruder_alarm_threshold") {
        Some(toml::Value::Integer(raw)) => u64::try_from(*raw)
            .ok()
            .and_then(|value| Threshold::new(value).ok()),
        _ => None,
    };
    Some((table, key))
}

/// The precedence rule D-1 over the key (3 when `None`) and the threshold file next to
/// `remote_toml` (read only, owner-checked and bounded).
fn effective_of(remote_toml: &Path, uid: u32, key: Option<Threshold>) -> EffectiveThreshold {
    let file = match threshold_path_next_to(remote_toml) {
        Some(path) => read_threshold(&path, uid).map(|read| read.map(|(_, t)| t)),
        None => Ok(None),
    };
    effective_threshold(key.unwrap_or_default(), file)
}

/// The threshold and its origin; `None` when `remote.toml` is missing or invalid (same as
/// [`probe_intruder`]).
#[must_use]
pub fn probe_intruder_threshold(remote_toml: &Path, uid: u32) -> Option<ThresholdInfo> {
    let (_, key) = read_remote_toml(remote_toml)?;
    let effective = effective_of(remote_toml, uid, key);
    let origin = match (effective.source, key) {
        (ThresholdSource::Phone, _) => ThresholdOrigin::Phone,
        (ThresholdSource::RemoteToml, Some(_)) => ThresholdOrigin::RemoteToml,
        (ThresholdSource::RemoteToml, None) => ThresholdOrigin::Default,
    };
    Some(ThresholdInfo {
        effective: effective.threshold.get(),
        origin,
        config: key.unwrap_or_default().get(),
        file_unreadable: effective.file_unreadable,
    })
}

/// The text of the threshold line (spec §6; "1 wrong password" for 1).
#[must_use]
pub fn threshold_line(info: &ThresholdInfo) -> String {
    let n = info.effective;
    if info.file_unreadable {
        return format!(
            "The threshold saved from the phone could not be read; remote.toml applies ({n})."
        );
    }
    let count = if n == 1 {
        "1 wrong password".to_owned()
    } else {
        format!("{n} wrong passwords")
    };
    match info.origin {
        ThresholdOrigin::Phone => format!(
            "Threshold: {count}, set from the phone (remote.toml: {}).",
            info.config
        ),
        ThresholdOrigin::RemoteToml => format!("Threshold: {count}, from remote.toml."),
        ThresholdOrigin::Default => format!("Threshold: {count} (default)."),
    }
}

/// Whether `dir/ALARM_SIGNAL_FILE_NAME` is a live signal: a bounded read that never follows a
/// symbolic link, of a regular file owned by `uid` and not group- or other-writable (checked
/// on the opened descriptor), then the v2 reader rule. Any error or refusal gives `false`.
fn signal_live(dir: &Path, uid: u32, now_unix_ms: u64) -> bool {
    let Ok(max) = u64::try_from(MAX_ALARM_SIGNAL_BYTES) else {
        return false;
    };
    let accept = |meta: &std::fs::Metadata| meta.uid() == uid && meta.mode() & 0o022 == 0;
    match read_user_file_bounded_if(&dir.join(ALARM_SIGNAL_FILE_NAME), max, accept) {
        Ok(Some(bytes)) => parse_alarm_signal(&bytes).is_some_and(|s| s.is_live(now_unix_ms)),
        Ok(None) | Err(_) => false,
    }
}

/// The runtime directory the app reads the signal file from (auditor constraint C11 of part
/// 2b): `XDG_RUNTIME_DIR` only when it is absolute, a real directory (not a symbolic link)
/// owned by `uid` with no group or other access, and the GUI does not run as root.
#[must_use]
pub fn validated_runtime_dir(running_as_root: bool, uid: u32) -> Option<PathBuf> {
    if running_as_root {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !dir.is_absolute() {
        return None;
    }
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    (meta.file_type().is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0).then_some(dir)
}

/// The wall clock in unix ms; `None` before the epoch.
#[must_use]
pub fn wall_clock_unix_ms() -> Option<u64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(elapsed.as_millis()).ok()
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

/// The subtitle of the row (§1b.9, §2b.5): the root refusal, the unreadable state, armed under
/// the kill switch, armed and flashing, armed, or the disarmed description with the threshold.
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
        Some(true) if snapshot.flashing => SUBTITLE_FLASHING.to_string(),
        Some(true) => SUBTITLE_ARMED.to_string(),
        Some(false) => subtitle_off(snapshot.threshold),
    }
}
