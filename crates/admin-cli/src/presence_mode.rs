//! The `Absence Lock:` line of `soos-admin status` (GitHub #811, ADR 2026-12-12 "Presence Absence
//! Lock (Maximum Security Mode)"): the `[presence] absence_lock*` keys of `daemon.toml`, read with
//! the shared bounded reader of `soos_camera_v4l::daemon_config` and validated with soos-daemon's
//! rules. These are not camera settings, so they are not part of the shared camera-settings
//! reader (`daemon_config`).

use std::path::Path;

use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};

/// `[presence] absence_lock_delay_s` bounds and default of soos-daemon (GitHub #811), mirrored
/// from `soos_presence_core::absence_lock` (only soos-daemon depends on that crate; the copy is
/// pinned equal by `soos-invariants::absence_lock_contract`).
pub(crate) const ABSENCE_LOCK_MIN_DELAY_S: u64 = 3;
/// Upper bound, see [`ABSENCE_LOCK_MIN_DELAY_S`].
pub(crate) const ABSENCE_LOCK_MAX_DELAY_S: u64 = 120;
/// Default, see [`ABSENCE_LOCK_MIN_DELAY_S`].
const ABSENCE_LOCK_DEFAULT_DELAY_S: u64 = 8;

/// Validated `[presence] absence_lock*` settings as `soos-admin status` reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsenceLockSettings {
    /// `absence_lock = "on"`.
    pub on: bool,
    /// `absence_lock_delay_s`.
    pub delay_s: u64,
}

/// The maximum security mode line of `soos-admin status` (GitHub #811): what
/// `[presence] absence_lock` and `absence_lock_delay_s` of `path` configure, read with the shared
/// bounded reader and validated with the daemon's rules. Only the mode, the delay and a fixed
/// reason are shown, never a raw value of the file.
#[must_use]
pub fn absence_lock_summary(path: &Path) -> String {
    match read_daemon_config_text(path) {
        Ok(text) => match parse_absence_lock(&text) {
            Some(AbsenceLockSettings { on: false, .. }) => "off".to_string(),
            Some(AbsenceLockSettings { on: true, delay_s }) => format!(
                "ON (locks after {delay_s} s without the owner in front of the camera; the \
                 camera stays on while the session is unlocked)"
            ),
            None => "unknown (invalid [presence] absence_lock settings: soos-daemon refuses to \
                     start)"
                .to_string(),
        },
        Err(DaemonConfigError::NotFound) => "off".to_string(),
        Err(DaemonConfigError::Unreadable(std::io::ErrorKind::PermissionDenied)) => {
            "unknown (permission denied; run as root)".to_string()
        }
        Err(_) => "unknown (daemon.toml unreadable)".to_string(),
    }
}

/// Whether `key` looks like an absence lock key: ASCII case-insensitive, starting with `abs` or
/// containing `absen` (the daemon's rule).
fn looks_like_absence_lock_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with("abs") || lower.contains("absen")
}

/// Whether any table holds a key that looks like an absence lock key other than exactly
/// `presence.absence_lock` and `presence.absence_lock_delay_s` (soos-daemon refuses it).
fn has_misplaced_absence_lock_key(prefix: &str, table: &toml::Table) -> bool {
    table.iter().any(|(key, value)| {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let allowed = path == "presence.absence_lock" || path == "presence.absence_lock_delay_s";
        (!allowed && looks_like_absence_lock_key(key))
            || value
                .as_table()
                .is_some_and(|child| has_misplaced_absence_lock_key(&path, child))
    })
}

/// The `[presence] absence_lock*` settings of a `daemon.toml` text, with the daemon's rules
/// (exactly `"off"` or `"on"`, an integer delay within range, no key that looks like an
/// absence lock key anywhere else); `None`
/// when soos-daemon would refuse them or the text is not TOML.
#[must_use]
pub fn parse_absence_lock(text: &str) -> Option<AbsenceLockSettings> {
    let root: toml::Table = text.parse().ok()?;
    let mut settings = AbsenceLockSettings {
        on: false,
        delay_s: ABSENCE_LOCK_DEFAULT_DELAY_S,
    };
    if has_misplaced_absence_lock_key("", &root) {
        return None;
    }
    let Some(presence) = root.get("presence") else {
        return Some(settings);
    };
    let presence = presence.as_table()?;
    if let Some(raw) = presence.get("absence_lock") {
        settings.on = match raw.as_str()? {
            "on" => true,
            "off" => false,
            _ => return None,
        };
    }
    if let Some(raw) = presence.get("absence_lock_delay_s") {
        let delay_s = u64::try_from(raw.as_integer()?).ok()?;
        if !(ABSENCE_LOCK_MIN_DELAY_S..=ABSENCE_LOCK_MAX_DELAY_S).contains(&delay_s) {
            return None;
        }
        settings.delay_s = delay_s;
    }
    Some(settings)
}
