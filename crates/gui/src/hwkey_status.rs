//! Physical security key rows of the Live Inspection telemetry card (GitHub #817, last code
//! piece; ADR 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups",
//! amendment of the GUI row).
//!
//! Two rows, enums only: the key unlock mode (`[hwkey] mode` of `daemon.toml`) and the lock on
//! removal (`[hwkey] lock_on_removal`, and the daemon's live view in `/run/soos/hwkey-status`).
//! The GUI depends on neither `soos-hwkey` nor `soos-admin-cli`: this module only maps the
//! configuration names and the one-line status record to display enums. It never validates a
//! setting (soos-daemon does, and refuses to start on a bad one): anything it does not recognise,
//! or cannot read, is "unknown". No row ever shows a key id, a credential, a filesystem UUID, a
//! device path or a raw value of either file.

#![forbid(unsafe_code)]

use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::proximity_status::{RowTone, StatusRow, NOTE_INVALID, NOTE_NO_ACCESS};

/// Status file name inside the daemon's runtime directory; equals
/// `soos_daemon::hwkey::HWKEY_STATUS_FILE`.
pub const HWKEY_STATUS_FILE: &str = "hwkey-status";
/// Largest status file read (the record is one short line; `soos-admin status` uses the same
/// bound).
pub const MAX_HWKEY_STATUS_LEN: usize = 64;
/// Shortest delay between two reads of `daemon.toml` and the status file.
pub const HWKEY_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The key unlock mode named by `[hwkey] mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUnlockView {
    /// `off`, no `mode` key, no `[hwkey]` table or no `daemon.toml` (the daemon default).
    Off,
    /// `key_only`: the FIDO2 key alone, the face is not used.
    KeyOnly,
    /// `key_and_face`: the key and the face together.
    KeyAndFace,
    /// `fallback`: the face; the key only when the camera is unavailable.
    Fallback,
    /// Unreadable `daemon.toml`, invalid TOML or a value this version does not name.
    Unknown,
}

/// `[hwkey] lock_on_removal` of `daemon.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalSetting {
    /// `false`, absent, or no `daemon.toml`.
    Off,
    /// `true`.
    On,
    /// Unreadable `daemon.toml`, invalid TOML or a value that is not a boolean.
    Unknown,
}

/// The daemon's live view in `<runtime dir>/hwkey-status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalStatusView {
    /// No file: the lock on removal is off, or soos-daemon is stopped.
    Missing,
    /// Permission denied (on the file or on `/run/soos`).
    Denied,
    /// Not a record this version understands, not a regular file, or too large.
    Invalid,
    /// `disarmed`: no enrolled key verified since the daemon started.
    Disarmed,
    /// `present`: armed, the verified key is plugged in.
    Present,
    /// `absent`: armed, the key was removed (the session locks on confirmation).
    Absent,
    /// `unknown`: sysfs unreadable; the key counts as present and nothing locks.
    KeyStateUnknown,
}

/// Everything the two rows need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HwkeyView {
    /// The unlock mode.
    pub mode: KeyUnlockView,
    /// The lock on removal setting.
    pub removal: RemovalSetting,
    /// The daemon's live removal state.
    pub status: RemovalStatusView,
}

impl HwkeyView {
    /// Everything off (no `daemon.toml`, no status file).
    pub const OFF: Self = Self {
        mode: KeyUnlockView::Off,
        removal: RemovalSetting::Off,
        status: RemovalStatusView::Missing,
    };
}

/// Maps the `[hwkey]` keys of a `daemon.toml` text to display enums. A missing table or key is
/// the daemon default (off); invalid TOML, a non-table `[hwkey]` or a value of the wrong type or
/// an unknown name is unknown.
#[must_use]
pub fn parse_hwkey_keys(text: &str) -> (KeyUnlockView, RemovalSetting) {
    let Ok(root) = text.parse::<toml::Table>() else {
        return (KeyUnlockView::Unknown, RemovalSetting::Unknown);
    };
    let table = match root.get("hwkey") {
        None => return (KeyUnlockView::Off, RemovalSetting::Off),
        Some(toml::Value::Table(table)) => table,
        Some(_) => return (KeyUnlockView::Unknown, RemovalSetting::Unknown),
    };
    let mode = match table.get("mode") {
        None => KeyUnlockView::Off,
        Some(toml::Value::String(name)) => match name.as_str() {
            "off" => KeyUnlockView::Off,
            "key_only" => KeyUnlockView::KeyOnly,
            "key_and_face" => KeyUnlockView::KeyAndFace,
            "fallback" => KeyUnlockView::Fallback,
            _ => KeyUnlockView::Unknown,
        },
        Some(_) => KeyUnlockView::Unknown,
    };
    let removal = match table.get("lock_on_removal") {
        None | Some(toml::Value::Boolean(false)) => RemovalSetting::Off,
        Some(toml::Value::Boolean(true)) => RemovalSetting::On,
        Some(_) => RemovalSetting::Unknown,
    };
    (mode, removal)
}

/// Reads the `[hwkey]` keys of the daemon configuration at `path` through the bounded reader the
/// GUI already uses for `daemon.toml`. A missing file is the daemon default (off); any other
/// error is unknown.
#[must_use]
pub fn read_hwkey_keys(path: &Path) -> (KeyUnlockView, RemovalSetting) {
    use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
    match read_daemon_config_text(path) {
        Ok(text) => parse_hwkey_keys(&text),
        Err(DaemonConfigError::NotFound) => (KeyUnlockView::Off, RemovalSetting::Off),
        Err(_) => (KeyUnlockView::Unknown, RemovalSetting::Unknown),
    }
}

/// Maps the status file content to a display enum: exactly `lock_on_removal=<state>\n`.
#[must_use]
pub fn decode_removal_status(bytes: &[u8]) -> RemovalStatusView {
    if bytes.len() > MAX_HWKEY_STATUS_LEN {
        return RemovalStatusView::Invalid;
    }
    let state = std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.strip_prefix("lock_on_removal="))
        .and_then(|rest| rest.strip_suffix('\n'));
    match state {
        Some("disarmed") => RemovalStatusView::Disarmed,
        Some("present") => RemovalStatusView::Present,
        Some("absent") => RemovalStatusView::Absent,
        Some("unknown") => RemovalStatusView::KeyStateUnknown,
        _ => RemovalStatusView::Invalid,
    }
}

/// Reads `<dir>/hwkey-status`: `O_NOFOLLOW`, `O_NONBLOCK`, regular file only, at most
/// [`MAX_HWKEY_STATUS_LEN`] + 1 bytes.
#[must_use]
pub fn read_removal_status(dir: &Path) -> RemovalStatusView {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_CLOEXEC | nix::libc::O_NONBLOCK)
        .open(dir.join(HWKEY_STATUS_FILE))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return RemovalStatusView::Missing,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            return RemovalStatusView::Denied
        }
        Err(_) => return RemovalStatusView::Invalid,
    };
    if !file.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return RemovalStatusView::Invalid;
    }
    let limit = u64::try_from(MAX_HWKEY_STATUS_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(MAX_HWKEY_STATUS_LEN);
    if file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
    {
        return RemovalStatusView::Invalid;
    }
    decode_removal_status(&bytes)
}

/// The two rows of `view`: when the key is asked for, and the lock when it is unplugged. The second
/// row shows the daemon's live state when it publishes one, else the configured setting.
#[must_use]
pub fn hwkey_rows(view: HwkeyView) -> [StatusRow; 2] {
    let (mode, mode_note, mode_tone) = match view.mode {
        KeyUnlockView::Off => ("Off", "", RowTone::Muted),
        KeyUnlockView::KeyOnly => (
            "Key only",
            "Your face is not used to unlock. Nothing unlocks when you arrive.",
            RowTone::Good,
        ),
        KeyUnlockView::KeyAndFace => (
            "Key and face",
            "Both are needed. Nothing unlocks when you arrive.",
            RowTone::Good,
        ),
        KeyUnlockView::Fallback => (
            "Backup",
            "The key takes over when the camera is not available.",
            RowTone::Good,
        ),
        KeyUnlockView::Unknown => (
            "Not known",
            "The settings of the service could not be read.",
            RowTone::Muted,
        ),
    };
    let (removal, removal_note, removal_tone) = match (view.status, view.removal) {
        (RemovalStatusView::Present, _) => (
            "On, key present",
            "This PC locks when you unplug the key.",
            RowTone::Good,
        ),
        (RemovalStatusView::Absent, _) => (
            "On, no key",
            "The key was unplugged: this PC locks.",
            RowTone::Bad,
        ),
        (RemovalStatusView::Disarmed, _) => (
            "On, no key used yet",
            "It starts once a registered key has been used.",
            RowTone::Warning,
        ),
        (RemovalStatusView::KeyStateUnknown, _) => (
            "On, key not readable",
            "Nothing locks while the key cannot be read.",
            RowTone::Warning,
        ),
        (_, RemovalSetting::Off) => ("Off", "", RowTone::Muted),
        (_, RemovalSetting::Unknown) => (
            "Not known",
            "The settings of the service could not be read.",
            RowTone::Muted,
        ),
        (RemovalStatusView::Missing, RemovalSetting::On) => (
            "Not known",
            "The service does not report it. It may be stopped.",
            RowTone::Muted,
        ),
        (RemovalStatusView::Denied, RemovalSetting::On) => {
            ("Not known", NOTE_NO_ACCESS, RowTone::Muted)
        }
        (RemovalStatusView::Invalid, RemovalSetting::On) => {
            ("Not known", NOTE_INVALID, RowTone::Muted)
        }
    };
    [
        StatusRow {
            label: "Security key",
            value: mode,
            note: mode_note,
            tone: mode_tone,
        },
        StatusRow {
            label: "Lock when the key is unplugged",
            value: removal,
            note: removal_note,
            tone: removal_tone,
        },
    ]
}

/// The rows the card shows: none while both features are off and the daemon publishes nothing,
/// so a PC without a security key shows no key row at all.
#[must_use]
pub fn shown_hwkey_rows(view: HwkeyView) -> Option<[StatusRow; 2]> {
    let off = view.mode == KeyUnlockView::Off
        && view.removal == RemovalSetting::Off
        && matches!(
            view.status,
            RemovalStatusView::Missing | RemovalStatusView::Denied
        );
    (!off).then(|| hwkey_rows(view))
}

/// Rereads `daemon.toml` and the status file at most every [`HWKEY_POLL_INTERVAL`] (two bounded
/// reads).
#[derive(Debug)]
pub struct HwkeyPoll {
    /// `(daemon.toml, runtime dir)`; `None`: never reads (README capture).
    paths: Option<(PathBuf, PathBuf)>,
    last: Option<Instant>,
    view: HwkeyView,
}

impl HwkeyPoll {
    /// A poll of `daemon_config` and `runtime_dir`; performs no I/O.
    #[must_use]
    pub fn new(daemon_config: PathBuf, runtime_dir: PathBuf) -> Self {
        Self {
            paths: Some((daemon_config, runtime_dir)),
            last: None,
            view: HwkeyView::OFF,
        }
    }

    /// A poll that never reads and always answers [`HwkeyView::OFF`] (synthetic captures).
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            paths: None,
            last: None,
            view: HwkeyView::OFF,
        }
    }

    /// The view at `now`, read again when the last read is older than the interval.
    pub fn view_at(&mut self, now: Instant) -> HwkeyView {
        let Some((config, dir)) = self.paths.as_ref() else {
            return HwkeyView::OFF;
        };
        let due = self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= HWKEY_POLL_INTERVAL);
        if due {
            let (mode, removal) = read_hwkey_keys(config);
            self.view = HwkeyView {
                mode,
                removal,
                status: read_removal_status(dir),
            };
            self.last = Some(now);
        }
        self.view
    }
}
