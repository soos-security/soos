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
//!
//! TDD red phase: the functions are deliberately incomplete.

#![forbid(unsafe_code)]

use std::path::Path;

use crate::feature_control::FeaturePaths;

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
/// The message of a failed write.
pub const WRITE_FAILED: &str = "Could not save the setting.";

/// What the GUI shows of the intruder alarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntruderSnapshot {
    /// `intruder_alarm = true` in `remote.toml`.
    pub feature_on: bool,
    /// `intruder_alarm_threshold`, 3 when absent or invalid.
    pub threshold: u8,
    /// The state file: `None` when unreadable (treated as off), `Some(false)` when missing.
    pub armed: Option<bool>,
}

/// The subtitle while disarmed: `Rings at full volume after {n} wrong passwords on the lock
/// screen.`
#[must_use]
pub fn subtitle_off(threshold: u8) -> String {
    format!("Rings at full volume after {threshold} wrong passwords on the lock screen.")
}

/// Reads the switch state; `None` when `remote.toml` is missing or invalid.
#[must_use]
pub fn probe_intruder(remote_toml: &Path, uid: u32) -> Option<IntruderSnapshot> {
    // TDD red stub (GitHub #743).
    let _ = (remote_toml, uid);
    None
}

/// Arms or disarms by writing the state file next to `paths.remote_config`.
///
/// # Errors
/// [`ROOT_REFUSAL`] as root, [`WRITE_FAILED`] on any write error or without a configuration
/// directory.
pub fn set_intruder_alarm(paths: &FeaturePaths, armed: bool) -> Result<(), String> {
    // TDD red stub (GitHub #743): nothing is written.
    let _ = (paths, armed);
    Err(WRITE_FAILED.to_string())
}
