//! Reading and changing the state of each soos feature for the onboarding tour (GitHub #379).
//!
//! Every change is an explicit user click carried out off the UI thread by [`FeatureRunner`]:
//!
//! - root-owned state only through `pkexec` with fixed argument vectors and programs named by
//!   absolute path: the two documented flag files ([`SystemFlag`], a closed set) through
//!   `soos-admin face|presence enable|disable` (GitHub #758), and the existing `soos-admin
//!   network-lock install|uninstall` (never `--rfkill`, never `--root`); every one is a
//!   `soos-admin` call, so the Polkit dialog is the dedicated `org.soos.admin` action;
//! - the user companion through the user's own systemd manager (`systemctl --user`), never as
//!   root;
//! - `soos-remote` keys are only ever turned off, by an exact line edit verified by a TOML parse
//!   and written atomically (mode 0600, never through a symbolic link).
//!
//! The GUI process itself never writes a root-owned file. Probes only read.

#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::onboarding::{
    read_user_file_bounded, soos_config_file, FeatureSnapshot, RemoteConfigState, RemoteKeys,
    UnitState, UserFileError,
};
use crate::privileged::{
    read_bounded, refusal, Notify, PKEXEC_PROGRAM, SOOS_ADMIN_PROGRAM, SYSTEMCTL_PROGRAM,
};

/// Directory of the soos flag files.
pub const SOOS_ETC_DIR: &str = "/etc/soos";
/// Global flag: stops face unlock and presence auto-unlock (same name as `soos-daemon`).
pub const GLOBAL_DISABLE_FLAG: &str = "disabled";
/// Presence flag: stops presence auto-unlock only (same name as `soos-daemon`).
pub const PRESENCE_DISABLE_FLAG: &str = "presence.disable";
/// The Wi-Fi lock polkit rule installed by `soos-admin network-lock install`.
pub const NETWORK_LOCK_RULE_PATH: &str = "/etc/polkit-1/rules.d/49-soos-network-lock.rules";
/// The optional rfkill udev rule of the Wi-Fi lock (`network-lock install --rfkill`).
pub const NETWORK_LOCK_RFKILL_PATH: &str = "/etc/udev/rules.d/72-soos-network-lock-rfkill.rules";
/// The daemon configuration read for `[presence]` and `[preview]` (never written by the GUI).
pub const DAEMON_CONFIG_PATH: &str = "/etc/soos/daemon.toml";
/// The phone companion user unit.
pub const REMOTE_UNIT: &str = "soos-remote.service";
/// Largest `remote.toml` read (the `soos-remote` limit).
pub const MAX_REMOTE_CONFIG_BYTES: u64 = 16_384;
/// Largest `systemctl --user show` output read.
pub const MAX_UNIT_SHOW_BYTES: usize = 1024;
/// Deadline of every `systemctl --user` call (the child is killed and reaped after it).
pub const USER_SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(3);
/// Poll interval while waiting for a child under a deadline.
const CHILD_POLL: Duration = Duration::from_millis(10);

// ---------------------------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------------------------

/// A root-owned flag file. This is the complete set of root paths the GUI ever asks to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemFlag {
    /// `/etc/soos/disabled`.
    Global,
    /// `/etc/soos/presence.disable`.
    Presence,
}

impl SystemFlag {
    /// Absolute path of the flag.
    pub fn path(self) -> PathBuf {
        Path::new(SOOS_ETC_DIR).join(self.file_name())
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Global => GLOBAL_DISABLE_FLAG,
            Self::Presence => PRESENCE_DISABLE_FLAG,
        }
    }

    /// The `soos-admin` subcommand that owns the flag (GitHub #758).
    fn admin_subcommand(self) -> &'static str {
        match self {
            Self::Global => "face",
            Self::Presence => "presence",
        }
    }
}

/// A `soos-remote` feature the GUI can turn off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteSwitch {
    /// `allow_unlock`.
    Unlock,
    /// `allow_funnel`.
    Funnel,
    /// `push_notifications`.
    Push,
    /// `camera_view`.
    CameraView,
    /// `offline_alerts`.
    OfflineAlerts,
}

impl RemoteSwitch {
    /// The key of the feature.
    pub fn key(self) -> &'static str {
        match self {
            Self::Unlock => "allow_unlock",
            Self::Funnel => "allow_funnel",
            Self::Push => "push_notifications",
            Self::CameraView => "camera_view",
            Self::OfflineAlerts => "offline_alerts",
        }
    }

    /// Keys set to `false` when the feature is turned off: the key itself, then the keys
    /// `soos-remote` refuses without it (`camera_view_funnel` needs `camera_view` and
    /// `allow_funnel`; `offline_alerts` needs `push_notifications`, exit 78 otherwise).
    pub fn keys_to_clear(self) -> &'static [&'static str] {
        match self {
            Self::Unlock => &["allow_unlock"],
            Self::Funnel => &["allow_funnel", "camera_view_funnel"],
            Self::Push => &["push_notifications", "offline_alerts"],
            Self::CameraView => &["camera_view", "camera_view_funnel"],
            Self::OfflineAlerts => &["offline_alerts"],
        }
    }
}

/// A request carried out by [`FeatureRunner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureAction {
    /// Probe every feature (never writes).
    Refresh,
    /// Create (`present`) or remove a root flag through `pkexec`.
    SetSystemFlag {
        /// The flag.
        flag: SystemFlag,
        /// `true` creates the flag (feature off), `false` removes it.
        present: bool,
    },
    /// Enable and start, or disable and stop, the companion user unit.
    SetCompanion {
        /// Target state.
        enabled: bool,
    },
    /// Turn a `soos-remote` feature off in `remote.toml`, then restart the companion.
    DisableRemote(RemoteSwitch),
    /// Install or remove the Wi-Fi lock through `pkexec soos-admin network-lock`.
    SetNetworkLock {
        /// Target state.
        installed: bool,
    },
    /// Arm (`true`) or disarm the intruder alarm by writing its state file next to
    /// `remote.toml` (GitHub #743); never touches `remote.toml`, refused as root.
    SetIntruderAlarm(bool),
    /// Turn the lock-screen eyes on (`true`) or off by writing `lock-eyes.toml` next to
    /// `remote.toml` (GitHub #840); refused as root.
    SetLockEyes(bool),
    /// Choose the design of the lock screen by writing `lock-screen.toml` next to
    /// `remote.toml` (GitHub #924); refused as root.
    SetLockDesign(soos_lock_eyes::design::Design),
    /// Take the access of a phone away through `soos-remote` (GitHub #920); refused as root.
    Phone(crate::phones::PhoneChange),
}

impl FeatureAction {
    /// Whether the action opens a Polkit dialog.
    pub fn is_privileged(self) -> bool {
        matches!(
            self,
            Self::SetSystemFlag { .. } | Self::SetNetworkLock { .. }
        )
    }
}

/// Result of a [`FeatureAction`].
#[derive(Debug)]
pub enum FeatureOutcome {
    /// Result of [`FeatureAction::Refresh`].
    Refreshed(FeatureSnapshot),
    /// Result of any other action.
    Applied {
        /// The action.
        action: FeatureAction,
        /// User-facing error message on failure (never file contents).
        result: Result<(), String>,
    },
}

// ---------------------------------------------------------------------------------------------
// Fixed argument vectors
// ---------------------------------------------------------------------------------------------

/// `pkexec soos-admin face|presence disable` (creates the flag, `present`) or `... enable`
/// (removes it). `soos-admin` owns the fixed flag paths; the GUI passes no path (GitHub #758).
pub fn system_flag_command(flag: SystemFlag, present: bool) -> (&'static str, Vec<String>) {
    let verb = if present { "disable" } else { "enable" };
    (
        PKEXEC_PROGRAM,
        vec![
            SOOS_ADMIN_PROGRAM.to_string(),
            flag.admin_subcommand().to_string(),
            verb.to_string(),
        ],
    )
}

/// `pkexec soos-admin network-lock install|uninstall`.
pub fn network_lock_command(installed: bool) -> (&'static str, Vec<String>) {
    let verb = if installed { "install" } else { "uninstall" };
    (
        PKEXEC_PROGRAM,
        vec![
            SOOS_ADMIN_PROGRAM.to_string(),
            "network-lock".to_string(),
            verb.to_string(),
        ],
    )
}

fn user_systemctl(args: &[&str]) -> (&'static str, Vec<String>) {
    (
        SYSTEMCTL_PROGRAM,
        std::iter::once("--user")
            .chain(args.iter().copied())
            .map(str::to_string)
            .collect(),
    )
}

/// `systemctl --user enable|disable --now soos-remote.service`.
pub fn companion_command(enabled: bool) -> (&'static str, Vec<String>) {
    let verb = if enabled { "enable" } else { "disable" };
    user_systemctl(&[verb, "--now", REMOTE_UNIT])
}

/// `systemctl --user try-restart soos-remote.service` (restarts only a running unit).
pub fn companion_restart_command() -> (&'static str, Vec<String>) {
    user_systemctl(&["try-restart", REMOTE_UNIT])
}

/// `systemctl --user show --property=LoadState --property=ActiveState soos-remote.service`.
pub fn unit_show_command() -> (&'static str, Vec<String>) {
    show_command(REMOTE_UNIT)
}

/// The same for another unit of the person.
pub(crate) fn show_command(unit: &str) -> (&'static str, Vec<String>) {
    user_systemctl(&[
        "show",
        "--property=LoadState",
        "--property=ActiveState",
        unit,
    ])
}

/// `systemctl --user show --property=ActiveState --property=SubState soos-remote.service`
/// (the state read by a [`RestartCheck`]).
pub fn companion_state_command() -> (&'static str, Vec<String>) {
    user_systemctl(&[
        "show",
        "--property=ActiveState",
        "--property=SubState",
        REMOTE_UNIT,
    ])
}

/// `systemctl --user show --property=ActiveState --property=SubState
/// --property=ExecMainStartTimestampMonotonic soos-remote.service`: whether the running process
/// started after an unconfirmed `remote.toml` write (GitHub #549).
pub fn companion_start_command() -> (&'static str, Vec<String>) {
    user_systemctl(&[
        "show",
        "--property=ActiveState",
        "--property=SubState",
        "--property=ExecMainStartTimestampMonotonic",
        REMOTE_UNIT,
    ])
}

/// `ExecMainStartTimestampMonotonic=` of `systemctl show` output, in microseconds of
/// `CLOCK_MONOTONIC`. Missing, empty, `0` (never started) or not a `u64` is `None`.
pub fn parse_main_start_monotonic(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix("ExecMainStartTimestampMonotonic="))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
}

/// `CLOCK_MONOTONIC` now in microseconds, the clock of systemd's `…Monotonic` timestamps.
fn monotonic_now_us() -> Option<u64> {
    let now = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).ok()?;
    let secs = u64::try_from(now.tv_sec()).ok()?;
    let micros = u64::try_from(now.tv_nsec()).ok()?.checked_div(1_000)?;
    secs.checked_mul(1_000_000)?.checked_add(micros)
}

/// State of the companion unit as read by a [`RestartCheck`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompanionState {
    /// `ActiveState=active` (not an automatic restart).
    Running,
    /// `activating`, `reloading` or `refreshing` (not an automatic restart).
    Changing,
    /// `ActiveState=deactivating` (not an automatic restart).
    Stopping,
    /// `SubState=auto-restart…` (any `ActiveState`): the service exited and systemd waits to
    /// start it again (`Restart=on-failure`).
    AutoRestart,
    /// `ActiveState=inactive`.
    Inactive,
    /// `ActiveState=failed` (for example a refused configuration, exit 78, never restarted).
    Failed,
    /// Missing or unrecognised `ActiveState`.
    Unknown,
}

impl CompanionState {
    /// Fixed word used in user-facing messages.
    fn word(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Changing => "changing",
            Self::Stopping => "stopping",
            Self::AutoRestart => "restarting",
            Self::Inactive => "inactive",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

/// Maps `ActiveState=` / `SubState=` lines (any order, values trimmed, other lines ignored).
pub fn parse_companion_state(text: &str) -> CompanionState {
    let mut active = None;
    let mut sub = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("ActiveState=") {
            active = Some(value.trim());
        } else if let Some(value) = line.strip_prefix("SubState=") {
            sub = Some(value.trim());
        }
    }
    let Some(active) = active else {
        return CompanionState::Unknown;
    };
    if sub.is_some_and(|s| s.starts_with("auto-restart")) {
        return CompanionState::AutoRestart;
    }
    match active {
        "active" => CompanionState::Running,
        "activating" | "reloading" | "refreshing" => CompanionState::Changing,
        "deactivating" => CompanionState::Stopping,
        "inactive" => CompanionState::Inactive,
        "failed" => CompanionState::Failed,
        _ => CompanionState::Unknown,
    }
}

/// Most state polls of a [`RestartCheck`] (larger values are clamped).
pub const MAX_RESTART_CHECK_POLLS: u32 = 10;
/// Longest pause between two polls of a [`RestartCheck`] (larger values are clamped).
pub const MAX_RESTART_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// How the desktop executor confirms that `soos-remote` survived a restart.
///
/// The unit is `Type=exec`: `systemctl try-restart` returns once the new process is executed,
/// before `soos-remote` reads its configuration, so a refused configuration (exit 78, never
/// restarted) is only visible in the unit state shortly afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartCheck {
    /// State polls after the restart (0 is one poll, at most [`MAX_RESTART_CHECK_POLLS`]).
    pub polls: u32,
    /// Pause before each poll (at most [`MAX_RESTART_CHECK_INTERVAL`]).
    pub interval: Duration,
    /// Deadline of each state call, the probe before the restart included (at most
    /// [`USER_SYSTEMCTL_TIMEOUT`]).
    pub call_timeout: Duration,
}

impl RestartCheck {
    /// Production policy: 3 polls 500 ms apart, 500 ms per call. Worst case with the probe and
    /// `try-restart`: 0.5 s + 3 s + 3 × (0.5 s + 0.5 s) = 6.5 s, on the feature worker thread.
    pub const DEFAULT: RestartCheck = RestartCheck {
        polls: 3,
        interval: Duration::from_millis(500),
        call_timeout: Duration::from_millis(500),
    };

    fn clamped(self) -> Self {
        Self {
            polls: self.polls.clamp(1, MAX_RESTART_CHECK_POLLS),
            interval: self.interval.min(MAX_RESTART_CHECK_INTERVAL),
            call_timeout: self.call_timeout.min(USER_SYSTEMCTL_TIMEOUT),
        }
    }
}

/// Maps `systemctl show` `Key=value` lines to a unit state.
pub fn parse_unit_show(text: &str) -> UnitState {
    let mut load = None;
    let mut active = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("LoadState=") {
            load = Some(value.trim());
        } else if let Some(value) = line.strip_prefix("ActiveState=") {
            active = Some(value.trim());
        }
    }
    match load {
        Some("not-found") => return UnitState::NotInstalled,
        Some("masked") => return UnitState::Masked,
        _ => {}
    }
    match active {
        Some("inactive" | "failed") => UnitState::Inactive,
        Some("active" | "activating" | "reloading" | "refreshing" | "deactivating") => {
            UnitState::Active
        }
        _ => UnitState::Unknown,
    }
}

// ---------------------------------------------------------------------------------------------
// remote.toml
// ---------------------------------------------------------------------------------------------

/// Path of `remote.toml`, resolved like `soos-remote` does.
pub fn remote_config_path(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Option<PathBuf> {
    soos_config_file(xdg_config_home, home, "remote.toml")
}

const REMOTE_KEY_NAMES: [&str; 7] = [
    "allow_unlock",
    "allow_funnel",
    "password_alerts",
    "push_notifications",
    "camera_view",
    "camera_view_funnel",
    "offline_alerts",
];

/// Reads the tour keys of `remote.toml` text. A missing key is `false`; a non-boolean value or a
/// TOML error is [`RemoteConfigState::Invalid`].
pub fn parse_remote_keys(text: &str) -> RemoteConfigState {
    let Ok(table) = text.parse::<toml::Table>() else {
        return RemoteConfigState::Invalid;
    };
    let mut values = [false; 7];
    for (slot, key) in values.iter_mut().zip(REMOTE_KEY_NAMES) {
        match table.get(key) {
            None => {}
            Some(toml::Value::Boolean(b)) => *slot = *b,
            Some(_) => return RemoteConfigState::Invalid,
        }
    }
    let [allow_unlock, allow_funnel, password_alerts, push_notifications, camera_view, camera_view_funnel, offline_alerts] =
        values;
    RemoteConfigState::Keys(RemoteKeys {
        allow_unlock,
        allow_funnel,
        password_alerts,
        push_notifications,
        camera_view,
        camera_view_funnel,
        offline_alerts,
    })
}

/// Reads `path` as UTF-8, bounded, never through a symbolic link and never blocking.
/// `Ok(None)` = not found.
pub(crate) fn read_user_text(path: &Path) -> Result<Option<String>, String> {
    let bytes = read_user_file_bounded(path, MAX_REMOTE_CONFIG_BYTES).map_err(|e| match e {
        UserFileError::NotARegularFile => {
            "remote.toml is not a regular file (symbolic links are refused)".to_string()
        }
        UserFileError::TooLarge => "remote.toml is too large".to_string(),
        UserFileError::Unreadable(kind) => format!("cannot read remote.toml ({kind})"),
    })?;
    bytes
        .map(|bytes| String::from_utf8(bytes).map_err(|_| "remote.toml is not UTF-8".to_string()))
        .transpose()
}

/// Reads `[presence] enabled` (default `true`) and whether `[preview]` allows the remote camera
/// view for `uid` (`enabled`, `remote_view` and `uid` in `allowed_uids`; default `false`) from
/// `daemon.toml` text. A key of the wrong type, or invalid TOML, gives `None` for that value.
pub fn parse_daemon_keys(text: &str, uid: u32) -> (Option<bool>, Option<bool>) {
    let Ok(table) = text.parse::<toml::Table>() else {
        return (None, None);
    };
    let section = |name: &str| table.get(name).and_then(toml::Value::as_table);
    let bool_key = |name: &str, key: &str, default: bool| -> Option<bool> {
        match section(name).and_then(|t| t.get(key)) {
            None => Some(default),
            Some(toml::Value::Boolean(b)) => Some(*b),
            Some(_) => None,
        }
    };
    let presence = if table.get("presence").is_some_and(|v| !v.is_table()) {
        None
    } else {
        bool_key("presence", "enabled", true)
    };
    let remote_view = (|| {
        if table.get("preview").is_some_and(|v| !v.is_table()) {
            return None;
        }
        let enabled = bool_key("preview", "enabled", false)?;
        let remote = bool_key("preview", "remote_view", false)?;
        let allowed = match section("preview").and_then(|t| t.get("allowed_uids")) {
            None => false,
            Some(toml::Value::Array(uids)) => {
                uids.iter().any(|v| v.as_integer() == Some(i64::from(uid)))
            }
            Some(_) => return None,
        };
        Some(enabled && remote && allowed)
    })();
    (presence, remote_view)
}

/// Reads the daemon keys through the daemon's own bounded reader. A missing file means the
/// daemon defaults; any other error is unknown.
fn read_daemon_keys(path: &Path, uid: u32) -> (Option<bool>, Option<bool>) {
    use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
    match read_daemon_config_text(path) {
        Ok(text) => parse_daemon_keys(&text, uid),
        Err(DaemonConfigError::NotFound) => (Some(true), Some(false)),
        Err(_) => (None, None),
    }
}

/// Reads `remote.toml` at `path` (bounded; a symbolic link, an oversized or unreadable file is
/// [`RemoteConfigState::Invalid`]).
pub fn read_remote_config(path: &Path) -> RemoteConfigState {
    match read_user_text(path) {
        Ok(None) => RemoteConfigState::Missing,
        Ok(Some(text)) => parse_remote_keys(&text),
        Err(_) => RemoteConfigState::Invalid,
    }
}

/// Why `remote.toml` was not edited.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteEditError {
    /// A table other than one `[android]` table (another table, a sub-table, an array of
    /// tables, a quoted header), or a key of the switch inside a table.
    #[error(
        "remote.toml uses a layout the GUI does not edit (a table other than [android], or \
         the key inside a table)"
    )]
    UnsupportedLayout,
    /// The key has a value other than `true` / `false` on its line.
    #[error("remote.toml sets `{0}` to a value that is not true or false")]
    UnsupportedValue(&'static str),
    /// The file is not valid TOML.
    #[error("remote.toml is not valid TOML")]
    Invalid,
    /// The edited text did not verify (nothing written).
    #[error("the edited remote.toml did not verify")]
    VerifyFailed,
    /// `soos-remote` would not start with the edited file (nothing written).
    #[error("“Find it over the Internet” needs this: turn it off first (locate_funnel = false)")]
    LocateFunnelFirst,
}

/// Splits `<ws>key<ws>=<ws>rest` and returns `(indent, key, rest)` for a bare key line.
fn split_key_line(line: &str) -> Option<(&str, &str, &str)> {
    let trimmed = line.trim_start();
    let indent = line.get(..line.len().saturating_sub(trimmed.len()))?;
    let eq = trimmed.find('=')?;
    let key = trimmed.get(..eq)?.trim_end();
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let rest = trimmed.get(eq.saturating_add(1)..)?.trim_start();
    Some((indent, key, rest))
}

/// Value of `rest` when it is `true`/`false` optionally followed by a `#` comment; returns the
/// boolean and the comment part (with its leading whitespace).
fn bool_with_comment(rest: &str) -> Option<(bool, &str)> {
    let (value, tail) = match rest.strip_prefix("true") {
        Some(tail) => (true, tail),
        None => (false, rest.strip_prefix("false")?),
    };
    let after = tail.trim_start();
    if after.is_empty() || after.starts_with('#') {
        Some((value, tail.trim_end_matches(['\r'])))
    } else {
        None
    }
}

/// Top-level key of the optional Android app override of `soos-remote` (ADR 2026-12-11).
const ANDROID_TABLE: &str = "android";

/// `true` when `trimmed` (a line without its leading whitespace) is exactly the `[android]`
/// table header, optionally spaced inside the brackets and followed by a `#` comment.
fn is_android_header(trimmed: &str) -> bool {
    let Some(inner) = trimmed.strip_prefix('[') else {
        return false;
    };
    let Some(close) = inner.find(']') else {
        return false;
    };
    let (name, rest) = (inner.get(..close), inner.get(close.saturating_add(1)..));
    let (Some(name), Some(rest)) = (name, rest) else {
        return false;
    };
    let rest = rest.trim();
    name.trim() == ANDROID_TABLE && (rest.is_empty() || rest.starts_with('#'))
}

/// Turns `keys` off in `remote.toml` text by rewriting each top-level `key = true` line to
/// `key = false`. Returns `Ok(None)` when nothing changes; never adds a key and never touches
/// another line. The only table allowed is one `[android]` table (GitHub #429): the lines above
/// it are edited, the table itself is copied byte for byte. The result is verified by a TOML
/// parse: every target key reads `false` or is absent and every other key, `[android]`
/// included, is unchanged.
///
/// # Errors
///
/// [`RemoteEditError`] when the text is not valid TOML, uses a table other than `[android]`
/// or has a target key inside a table, sets a target key to a value the edit does not handle, or the
/// edited text does not verify.
pub fn disable_remote_keys(
    text: &str,
    keys: &[&'static str],
) -> Result<Option<String>, RemoteEditError> {
    let original: toml::Table = text.parse().map_err(|_| RemoteEditError::Invalid)?;
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut in_table = false;
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let trimmed = body.trim_start();
        if trimmed.starts_with('[') {
            if in_table || !is_android_header(trimmed) {
                return Err(RemoteEditError::UnsupportedLayout);
            }
            in_table = true;
            out.push_str(line);
            continue;
        }
        let target = split_key_line(body).and_then(|(indent, key, rest)| {
            keys.iter().find(|k| **k == key).map(|k| (indent, *k, rest))
        });
        match target {
            Some(_) if in_table => return Err(RemoteEditError::UnsupportedLayout),
            Some((indent, key, rest)) => match bool_with_comment(rest) {
                Some((true, comment)) => {
                    out.push_str(indent);
                    out.push_str(key);
                    out.push_str(" = false");
                    out.push_str(comment);
                    out.push_str(newline);
                    changed = true;
                }
                Some((false, _)) => out.push_str(line),
                None => return Err(RemoteEditError::UnsupportedValue(key)),
            },
            None => out.push_str(line),
        }
    }
    let edited: toml::Table = out.parse().map_err(|_| RemoteEditError::VerifyFailed)?;
    for key in keys {
        match edited.get(*key) {
            None | Some(toml::Value::Boolean(false)) => {}
            Some(_) => return Err(RemoteEditError::VerifyFailed),
        }
    }
    let others_equal = original
        .iter()
        .filter(|(k, _)| !keys.contains(&k.as_str()))
        .all(|(k, v)| edited.get(k) == Some(v))
        && edited.keys().all(|k| original.contains_key(k));
    if !others_equal {
        return Err(RemoteEditError::VerifyFailed);
    }
    if changed {
        Ok(Some(out))
    } else {
        Ok(None)
    }
}

/// Whether the top-level `key` of `text` is `true`.
fn still_on(text: &str, key: &str) -> bool {
    text.parse::<toml::Table>()
        .is_ok_and(|table| table.get(key) == Some(&toml::Value::Boolean(true)))
}

/// Writes `contents` over the user file `path` atomically (fresh 0600 temporary file in the same
/// directory, `fsync`, rename). Refuses a symbolic link and a missing parent directory.
///
/// # Errors
///
/// A user-facing message carrying the error kind, never the contents.
pub fn write_user_file_atomically(path: &Path, contents: &str) -> Result<(), String> {
    crate::onboarding::write_atomically(path, contents.as_bytes())
        .map_err(|e| format!("cannot write {} ({})", display_name(path), e.kind()))
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "the file".to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

// ---------------------------------------------------------------------------------------------
// Programs
// ---------------------------------------------------------------------------------------------

/// Output of a finished program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramOutput {
    /// The program exited with status 0.
    pub success: bool,
    /// Exit code, if any.
    pub code: Option<i32>,
    /// Standard output, at most the requested bound.
    pub stdout: Vec<u8>,
}

/// Runs programs (injectable for tests).
pub trait ProgramRunner: Send + Sync {
    /// Runs `program args` with stdin and stderr closed. `deadline = None` waits for completion
    /// (`pkexec`: the user may take long in the Polkit dialog); `Some(d)` kills and reaps the
    /// child after `d`. At most `max_stdout` bytes of standard output are kept.
    ///
    /// # Errors
    ///
    /// A user-facing message when the program cannot run or exceeds its deadline.
    fn run(
        &self,
        program: &str,
        args: &[String],
        deadline: Option<Duration>,
        max_stdout: usize,
    ) -> Result<ProgramOutput, String>;
}

/// Production [`ProgramRunner`] (`std::process::Command`, no shell).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemProgramRunner;

impl ProgramRunner for SystemProgramRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        deadline: Option<Duration>,
        max_stdout: usize,
    ) -> Result<ProgramOutput, String> {
        let capture = max_stdout > 0;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(if capture {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!(
                    "failed to run {} ({})",
                    display_name(Path::new(program)),
                    e.kind()
                )
            })?;
        let status = match deadline {
            None => child
                .wait()
                .map_err(|e| format!("failed to wait ({})", e.kind()))?,
            Some(limit) => wait_within(&mut child, limit, &display_name(Path::new(program)))?,
        };
        // Outputs read here are tiny (a few short lines) and the child has exited: the pipe
        // holds everything it wrote. The read is still bounded.
        let stdout = match child.stdout.take() {
            Some(out) => read_bounded(out, max_stdout).unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(ProgramOutput {
            success: status.success(),
            code: status.code(),
            stdout,
        })
    }
}

/// Waits for `child`, which is killed and reaped after `limit`. `name` is for the message.
pub(crate) fn wait_within(
    child: &mut Child,
    limit: Duration,
    name: &str,
) -> Result<ExitStatus, String> {
    let start = Instant::now();
    let failed = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if start.elapsed() < limit => thread::sleep(CHILD_POLL),
            Ok(None) => {
                break format!("{name} did not answer within {} ms", limit.as_millis());
            }
            Err(e) => break format!("failed to wait ({})", e.kind()),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(failed)
}

// ---------------------------------------------------------------------------------------------
// Executor
// ---------------------------------------------------------------------------------------------

/// Paths and identity the executor works with (temporary directories in tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeaturePaths {
    /// Directory of the flag files (`/etc/soos`).
    pub etc_dir: PathBuf,
    /// Wi-Fi lock rule file.
    pub network_lock_rule: PathBuf,
    /// rfkill udev rule of the Wi-Fi lock.
    pub network_lock_rfkill: PathBuf,
    /// `daemon.toml`.
    pub daemon_config: PathBuf,
    /// `remote.toml` of the user, if a configuration directory is known.
    pub remote_config: Option<PathBuf>,
    /// The GUI runs as root (effective uid 0).
    pub running_as_root: bool,
    /// Real uid of the GUI user (matched against `[preview] allowed_uids`).
    pub uid: u32,
}

impl FeaturePaths {
    /// Production paths: the constants, the user's environment and the effective uid.
    pub fn system() -> Self {
        Self {
            etc_dir: PathBuf::from(SOOS_ETC_DIR),
            network_lock_rule: PathBuf::from(NETWORK_LOCK_RULE_PATH),
            network_lock_rfkill: PathBuf::from(NETWORK_LOCK_RFKILL_PATH),
            daemon_config: PathBuf::from(DAEMON_CONFIG_PATH),
            remote_config: remote_config_path(
                std::env::var_os("XDG_CONFIG_HOME").as_deref(),
                std::env::var_os("HOME").as_deref(),
            ),
            running_as_root: nix::unistd::geteuid().is_root(),
            uid: nix::unistd::getuid().as_raw(),
        }
    }
}

/// `true` when `path` exists as any entry, `false` when absent, `None` on another error (the
/// daemon's rule for its flags).
fn entry_exists(path: &Path) -> Option<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

/// Probes every feature. Never writes and never runs `pkexec`.
pub fn probe_snapshot(paths: &FeaturePaths, runner: &dyn ProgramRunner) -> FeatureSnapshot {
    let remote_unit = if paths.running_as_root {
        UnitState::Unknown
    } else {
        let (program, args) = unit_show_command();
        match runner.run(
            program,
            &args,
            Some(USER_SYSTEMCTL_TIMEOUT),
            MAX_UNIT_SHOW_BYTES,
        ) {
            Ok(out) if out.success => parse_unit_show(&String::from_utf8_lossy(&out.stdout)),
            _ => UnitState::Unknown,
        }
    };
    let (daemon_presence_enabled, daemon_remote_view) =
        read_daemon_keys(&paths.daemon_config, paths.uid);
    FeatureSnapshot {
        network_lock_rfkill_installed: entry_exists(&paths.network_lock_rfkill),
        daemon_presence_enabled,
        daemon_remote_view,
        // Fed by the app from its `DaemonMonitor` (`FeatureSnapshot::with_daemon_state`).
        daemon_running: None,
        global_disabled: entry_exists(&paths.etc_dir.join(GLOBAL_DISABLE_FLAG)),
        presence_disabled: entry_exists(&paths.etc_dir.join(PRESENCE_DISABLE_FLAG)),
        network_lock_installed: entry_exists(&paths.network_lock_rule),
        remote_unit,
        remote_config: paths
            .remote_config
            .as_deref()
            .map_or(RemoteConfigState::Unknown, read_remote_config),
        running_as_root: paths.running_as_root,
    }
}

/// Carries out feature actions. May block for as long as a Polkit dialog is open.
pub trait FeatureExecutor: Send + Sync {
    /// Runs `action` to completion.
    fn execute(&self, action: FeatureAction) -> FeatureOutcome;
}

/// Production executor.
pub struct SystemFeatureExecutor {
    paths: FeaturePaths,
    runner: Arc<dyn ProgramRunner>,
    restart_check: Option<RestartCheck>,
    /// `CLOCK_MONOTONIC` microseconds of a `remote.toml` write whose restart is not confirmed
    /// (`u64::MAX` when the clock could not be read: only a stopped unit clears it).
    unconfirmed_write: Mutex<Option<u64>>,
}

impl SystemFeatureExecutor {
    /// An executor over `paths`, running programs through `runner`. It does **not** confirm the
    /// companion state after a `remote.toml` restart; the desktop GUI uses
    /// [`SystemFeatureExecutor::for_desktop`].
    pub fn new(paths: FeaturePaths, runner: Arc<dyn ProgramRunner>) -> Self {
        Self {
            paths,
            runner,
            restart_check: None,
            unconfirmed_write: Mutex::new(None),
        }
    }

    /// The executor of the desktop GUI: [`SystemFeatureExecutor::new`] with
    /// [`RestartCheck::DEFAULT`].
    pub fn for_desktop(paths: FeaturePaths, runner: Arc<dyn ProgramRunner>) -> Self {
        Self::new(paths, runner).with_restart_check(RestartCheck::DEFAULT)
    }

    /// Confirms the companion state with `check` after each `remote.toml` restart.
    #[must_use]
    pub fn with_restart_check(mut self, check: RestartCheck) -> Self {
        self.restart_check = Some(check);
        self
    }

    fn unconfirmed_write(&self) -> Option<u64> {
        *self
            .unconfirmed_write
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn set_unconfirmed_write(&self, value: Option<u64>) {
        *self
            .unconfirmed_write
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = value;
    }

    /// Whether no `soos-remote` process older than the write at `written` (monotonic
    /// microseconds) can still run: the unit is stopped, failed or restarting automatically, or
    /// its main process started after the write. A failed or unparsable read is `false`.
    fn restarted_since(&self, written: u64) -> bool {
        let (program, args) = companion_start_command();
        let text = match self.runner.run(
            program,
            &args,
            Some(USER_SYSTEMCTL_TIMEOUT),
            MAX_UNIT_SHOW_BYTES,
        ) {
            Ok(out) if out.success => String::from_utf8_lossy(&out.stdout).into_owned(),
            _ => return false,
        };
        match parse_companion_state(&text) {
            CompanionState::Inactive | CompanionState::Failed | CompanionState::AutoRestart => true,
            CompanionState::Running | CompanionState::Changing | CompanionState::Stopping => {
                parse_main_start_monotonic(&text).is_some_and(|start| start > written)
            }
            CompanionState::Unknown => false,
        }
    }

    /// [`probe_snapshot`], with the `remote.toml` keys reported as
    /// [`RemoteConfigState::Unconfirmed`] while a write is not confirmed (GitHub #549).
    fn probe(&self) -> FeatureSnapshot {
        let mut snapshot = probe_snapshot(&self.paths, self.runner.as_ref());
        if let Some(written) = self.unconfirmed_write() {
            if self.restarted_since(written) {
                self.set_unconfirmed_write(None);
            } else if let RemoteConfigState::Keys(keys) = snapshot.remote_config {
                snapshot.remote_config = RemoteConfigState::Unconfirmed(keys);
            }
        }
        snapshot
    }

    /// One bounded state read; a failed call (error or non-zero exit) is `Unknown` and its
    /// output is not parsed.
    fn companion_state(&self, call_timeout: Duration) -> CompanionState {
        let (program, args) = companion_state_command();
        match self
            .runner
            .run(program, &args, Some(call_timeout), MAX_UNIT_SHOW_BYTES)
        {
            Ok(out) if out.success => parse_companion_state(&String::from_utf8_lossy(&out.stdout)),
            _ => CompanionState::Unknown,
        }
    }

    /// Polls the unit after a restart; only `Running` at the last poll confirms it.
    fn confirm_restart(&self, check: RestartCheck) -> Result<(), String> {
        let mut last = CompanionState::Unknown;
        for _ in 0..check.polls {
            thread::sleep(check.interval);
            last = self.companion_state(check.call_timeout);
            if matches!(
                last,
                CompanionState::Failed | CompanionState::Inactive | CompanionState::AutoRestart
            ) {
                return Err(format!(
                    "Saved, but soos-remote stopped after the restart ({}): see journalctl --user -u soos-remote",
                    last.word()
                ));
            }
        }
        if last == CompanionState::Running {
            Ok(())
        } else {
            Err("Saved, but soos-remote was not confirmed running after the restart".to_string())
        }
    }

    fn run_checked(
        &self,
        (program, args): (&'static str, Vec<String>),
        deadline: Option<Duration>,
        what: &str,
    ) -> Result<(), String> {
        let out = self.runner.run(program, &args, deadline, 0)?;
        let refused = refusal(out.code).filter(|_| program == PKEXEC_PROGRAM);
        if out.success {
            Ok(())
        } else if let Some(cause) = refused {
            Err(cause.to_owned())
        } else {
            Err(format!(
                "Failed to {what} (authorization denied or error, exit code {:?})",
                out.code
            ))
        }
    }

    fn disable_remote(&self, switch: RemoteSwitch) -> Result<(), String> {
        if self.paths.running_as_root {
            return Err("This app runs as root: edit remote.toml as your own user".to_string());
        }
        let path = self
            .paths
            .remote_config
            .as_deref()
            .ok_or_else(|| "no configuration directory is known for this user".to_string())?;
        let text = read_user_text(path)?.ok_or_else(|| "remote.toml does not exist".to_string())?;
        let edited =
            disable_remote_keys(&text, switch.keys_to_clear()).map_err(|e| e.to_string())?;
        // The page asks for it first; it cannot when the file was not readable there.
        if switch == RemoteSwitch::Funnel && still_on(&text, "locate_funnel") {
            return Err(RemoteEditError::LocateFunnelFirst.to_string());
        }
        match edited {
            Some(edited) => {
                write_user_file_atomically(path, &edited)?;
                // From here until a confirmed restart, a running process may hold the old keys.
                self.set_unconfirmed_write(Some(monotonic_now_us().unwrap_or(u64::MAX)));
            }
            // Already off, but an earlier write is unconfirmed: retry the restart (#549).
            None if self.unconfirmed_write().is_some() => {}
            None => return Ok(()),
        }
        let result = self.restart_after_write();
        if result.is_ok() {
            self.set_unconfirmed_write(None);
        }
        result
    }

    /// `try-restart` after a `remote.toml` write, confirmed with the [`RestartCheck`] if any.
    fn restart_after_write(&self) -> Result<(), String> {
        let check = self.restart_check.map(RestartCheck::clamped);
        // `try-restart` restarts nothing when the unit is stopped, failed or stopping.
        let was_running = check.map(|c| {
            !matches!(
                self.companion_state(c.call_timeout),
                CompanionState::Inactive | CompanionState::Failed | CompanionState::Stopping
            )
        });
        self.run_checked(
            companion_restart_command(),
            Some(USER_SYSTEMCTL_TIMEOUT),
            "restart soos-remote",
        )
        .map_err(|e| format!("Saved, but soos-remote did not restart: {e}"))?;
        match (check, was_running) {
            (Some(check), Some(true)) => self.confirm_restart(check),
            _ => Ok(()),
        }
    }

    fn apply(&self, action: FeatureAction) -> Result<(), String> {
        match action {
            FeatureAction::Refresh => Ok(()),
            FeatureAction::SetSystemFlag { flag, present } => self.run_checked(
                system_flag_command(flag, present),
                None,
                match (flag, present) {
                    (SystemFlag::Global, true) => "turn face unlock off",
                    (SystemFlag::Global, false) => "turn face unlock on",
                    (SystemFlag::Presence, true) => "turn presence auto-unlock off",
                    (SystemFlag::Presence, false) => "turn presence auto-unlock on",
                },
            ),
            FeatureAction::SetNetworkLock { installed } => self.run_checked(
                network_lock_command(installed),
                None,
                if installed {
                    "install the Wi-Fi lock"
                } else {
                    "remove the Wi-Fi lock"
                },
            ),
            FeatureAction::SetCompanion { enabled } => {
                if self.paths.running_as_root {
                    return Err(
                        "This app runs as root: run systemctl --user as your own user".to_string(),
                    );
                }
                self.run_checked(
                    companion_command(enabled),
                    Some(USER_SYSTEMCTL_TIMEOUT),
                    if enabled {
                        "start the phone companion"
                    } else {
                        "stop the phone companion"
                    },
                )
            }
            FeatureAction::DisableRemote(switch) => self.disable_remote(switch),
            FeatureAction::SetIntruderAlarm(armed) => {
                crate::intruder_switch::set_intruder_alarm(&self.paths, armed)
            }
            FeatureAction::SetLockEyes(enabled) => {
                crate::lock_eyes_switch::set_lock_eyes(&self.paths, enabled).map_err(str::to_owned)
            }
            FeatureAction::SetLockDesign(design) => {
                crate::lock_eyes_switch::set_lock_design(&self.paths, design).map_err(str::to_owned)
            }
            FeatureAction::Phone(change) => {
                crate::phones::change_for(&self.paths, self.runner.as_ref(), change)
                    .map_err(str::to_owned)
            }
        }
    }
}

impl FeatureExecutor for SystemFeatureExecutor {
    fn execute(&self, action: FeatureAction) -> FeatureOutcome {
        match action {
            FeatureAction::Refresh => FeatureOutcome::Refreshed(self.probe()),
            other => FeatureOutcome::Applied {
                action: other,
                result: self.apply(other),
            },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Runner
// ---------------------------------------------------------------------------------------------

/// Error of [`FeatureRunner::submit`].
#[derive(Debug, thiserror::Error)]
pub enum FeatureRunnerError {
    /// Another feature action is running.
    #[error("another feature change is already in progress")]
    Busy,
    /// The worker thread could not be spawned.
    #[error("failed to start the feature worker: {0}")]
    Spawn(#[from] std::io::Error),
}

/// Runs one [`FeatureAction`] at a time on a background thread.
pub struct FeatureRunner {
    executor: Arc<dyn FeatureExecutor>,
    notify: Notify,
    tx: Sender<FeatureOutcome>,
    rx: Receiver<FeatureOutcome>,
    in_flight: Option<(JoinHandle<()>, FeatureAction)>,
}

impl FeatureRunner {
    /// A runner over `executor`, calling `notify` whenever an outcome is delivered.
    pub fn new(executor: Arc<dyn FeatureExecutor>, notify: Notify) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            executor,
            notify,
            tx,
            rx,
            in_flight: None,
        }
    }

    /// Starts `action` on a worker thread and returns immediately.
    ///
    /// # Errors
    ///
    /// [`FeatureRunnerError::Busy`] while another action runs; [`FeatureRunnerError::Spawn`]
    /// when the thread cannot be created.
    pub fn submit(&mut self, action: FeatureAction) -> Result<(), FeatureRunnerError> {
        if self.in_flight.is_some() {
            return Err(FeatureRunnerError::Busy);
        }
        let executor = Arc::clone(&self.executor);
        let notify = Arc::clone(&self.notify);
        let tx = self.tx.clone();
        let handle = thread::Builder::new()
            .name("soos-gui-features".to_string())
            .spawn(move || {
                let outcome = executor.execute(action);
                let _ = tx.send(outcome);
                notify();
            })?;
        self.in_flight = Some((handle, action));
        Ok(())
    }

    /// Whether an action is running.
    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Whether a change is running, and not only a reading.
    pub fn is_changing(&self) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|(_, action)| *action != FeatureAction::Refresh)
    }

    /// Whether a Polkit-backed action is running.
    pub fn privileged_in_flight(&self) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|(_, action)| action.is_privileged())
    }

    /// Drains delivered outcomes without blocking. Call once per frame.
    pub fn poll(&mut self) -> Vec<FeatureOutcome> {
        let finished = self
            .in_flight
            .as_ref()
            .is_some_and(|(handle, _)| handle.is_finished());
        let mut outcomes: Vec<FeatureOutcome> = self.rx.try_iter().collect();
        if !outcomes.is_empty() || finished {
            if finished && outcomes.is_empty() {
                tracing::error!("feature worker terminated without an outcome");
                if let Some((_, action)) = self.in_flight.as_ref() {
                    if *action != FeatureAction::Refresh {
                        outcomes.push(FeatureOutcome::Applied {
                            action: *action,
                            result: Err("The feature change stopped unexpectedly.".to_string()),
                        });
                    }
                }
            }
            self.in_flight = None;
        }
        outcomes
    }
}
