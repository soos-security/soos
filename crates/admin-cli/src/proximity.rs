//! `soos-admin proximity status`: read-only report of the BLE proximity pairing (GitHub #682
//! second slice; ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store").
//!
//! The record is `soos_daemon::proximity::PairingStore`'s: a root-owned `0600` file in a `0700`
//! directory. This module duplicates the store's fail-closed read checks (no symlink, owner is
//! the effective user, exact mode, bounded size) rather than depending on `soos-daemon` (a
//! diagnostic CLI must never link the daemon's Tokio/camera/inference graph, as in
//! [`crate::lost_mode`]); the record codec itself is shared through `soos-proximity`.
//!
//! The report shows the random device id only, never the Bluetooth address or the public key.
//! The runtime view (gate mode, walk-away lock, phone state, adapter condition and what the gate
//! does now) comes from the daemon's status file `<runtime_dir>/proximity-status` (GitHub #683,
//! ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"): root-owned `0640`, enums only. Without
//! that file the gate is `off` and the monitor `not running`.
//!
//! `pair` and `unpair` (GitHub #682, ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone
//! Contract") write the store through [`write_record`] and [`remove_record`], which mirror
//! `PairingStore::save` and `PairingStore::remove`: the directory is created `0700` when it is
//! missing and must otherwise be trusted (no symlink, owner is the effective user, exact mode);
//! the record is written to `.device.tmp` with `create_new`, `O_NOFOLLOW` and mode `0600`,
//! `sync_all`ed, renamed over the record and the directory is synced; a stale temporary file is
//! unlinked (never followed) and a failed write leaves nothing behind.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use soos_proximity::{
    decode_pairing_record, decode_status, encode_pairing_record, pairing_label, PairingRecord,
    RssiThresholds, RuntimeStatus, MAX_RECORD_LEN, MAX_STATUS_LEN,
};

/// Directory of the store; equals `soos_daemon::proximity::PROXIMITY_DIR`.
pub const DEFAULT_PROXIMITY_DIR: &str = "/var/lib/soos/proximity";
/// Record file name; equals `soos_daemon::proximity::PAIRING_FILE`.
pub const PAIRING_FILE: &str = "device";
/// Record mode; equals `soos_daemon::proximity::PAIRING_FILE_MODE`.
const PAIRING_FILE_MODE: u32 = 0o600;
/// Directory mode; equals `soos_daemon::proximity::PROXIMITY_DIR_MODE`.
const PROXIMITY_DIR_MODE: u32 = 0o700;
/// Temporary file of an in-flight write; equals the daemon store's.
const TEMP_FILE: &str = ".device.tmp";
/// Runtime directory of the daemon; equals its `[socket] socket_dir` default.
pub const DEFAULT_RUNTIME_DIR: &str = "/run/soos";
/// Runtime status file name; equals `soos_daemon::proximity::STATUS_FILE`.
pub const STATUS_FILE: &str = "proximity-status";

/// What the daemon's runtime status file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeView {
    /// No status file: the gate and the walk-away lock are off, or the daemon is stopped.
    NotRunning,
    /// Permission denied (the file is root-only).
    Unreadable,
    /// The file exists but is not a status record this version understands.
    Invalid,
    /// The daemon's current view.
    Running(RuntimeStatus),
}

/// Reads `<runtime_dir>/proximity-status` without following a symlink, bounded.
#[must_use]
pub fn read_runtime(runtime_dir: &Path) -> RuntimeView {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(runtime_dir.join(STATUS_FILE))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return RuntimeView::NotRunning,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            return RuntimeView::Unreadable
        }
        Err(_) => return RuntimeView::Invalid,
    };
    if !file.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return RuntimeView::Invalid;
    }
    let limit = u64::try_from(MAX_STATUS_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(MAX_STATUS_LEN);
    if file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
    {
        return RuntimeView::Invalid;
    }
    decode_status(&bytes).map_or(RuntimeView::Invalid, RuntimeView::Running)
}

/// What the gate does now, in words (`soos-admin status` and `proximity status`): the shared
/// label of `soos-proximity` (an ignored gate is upper case).
pub use soos_proximity::gate_effect;

/// One-line summary of the runtime view for `soos-admin status`.
#[must_use]
pub fn runtime_summary(view: RuntimeView) -> String {
    match view {
        RuntimeView::NotRunning => "off".to_string(),
        RuntimeView::Unreadable => "unknown (permission denied; run as root)".to_string(),
        RuntimeView::Invalid => "unknown (invalid status file)".to_string(),
        RuntimeView::Running(status) => format!(
            "{} [pairing {}, gate {}, walk-away lock {}, phone {}, Bluetooth {}]",
            gate_effect(&status),
            pairing_label(status.pairing),
            status.gate.as_str(),
            if status.walk_away { "on" } else { "off" },
            status.state.as_str(),
            status.adapter.as_str()
        ),
    }
}

/// What the store holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStatus {
    /// No directory or no record.
    NotPaired,
    /// A trusted, valid record.
    Paired,
    /// A record or directory the daemon would refuse (symlink, owner, mode, type, size or
    /// content): never read as "not paired".
    Invalid,
    /// Permission denied (run as root to read the root-owned store).
    Unreadable,
}

impl PairingStatus {
    /// Human-readable label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotPaired => "not paired",
            Self::Paired => "paired",
            Self::Invalid => "INVALID (the daemon refuses this store)",
            Self::Unreadable => "unknown (permission denied; run as root)",
        }
    }
}

/// Read-only report of the proximity pairing.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProximityStatusReport {
    /// Pairing state of the store.
    pub pairing: PairingStatus,
    /// Random device handle (32 hex digits) when paired; never the Bluetooth address.
    pub device_id: Option<String>,
    /// The configured gate mode (`off` without a runtime status file).
    pub gate: &'static str,
    /// The BlueZ monitor: `running` when the daemon publishes a status, else `not running`.
    pub monitor: &'static str,
    /// What the gate does now (`off`, `open (phone near)`, `IGNORED (...)`, `closed (...)`).
    pub gate_effect: &'static str,
    /// Whether the walk-away lock is enabled (`off` without a runtime status file).
    pub walk_away_lock: &'static str,
    /// Phone state (`near`, `uncertain`, `away`), when the daemon publishes one.
    pub state: Option<&'static str>,
    /// Bluetooth adapter condition (`unknown`, `working`, `off`, `missing`, `broken`).
    pub adapter: Option<&'static str>,
    /// The thresholds calibrated at pairing (`None`: a v1 record or no record, the defaults).
    #[serde(serialize_with = "serialize_thresholds")]
    pub thresholds: Option<RssiThresholds>,
    /// The store directory that was probed.
    pub dir: PathBuf,
}

impl ProximityStatusReport {
    /// Probes the store in `dir` without writing anything, with no runtime view (the gate is
    /// reported `off`, the monitor `not running`).
    #[must_use]
    pub fn probe(dir: &Path) -> Self {
        Self::probe_with_runtime(dir, RuntimeView::NotRunning)
    }

    /// Probes the store in `dir` and adds the daemon's runtime `view`.
    #[must_use]
    pub fn probe_with_runtime(dir: &Path, view: RuntimeView) -> Self {
        let (pairing, device_id, thresholds) = match read_record(dir) {
            Ok(Some(record)) => (
                PairingStatus::Paired,
                Some(record.device().id().to_hex()),
                record.thresholds(),
            ),
            Ok(None) => (PairingStatus::NotPaired, None, None),
            Err(failure) => (failure.status(), None, None),
        };
        let (gate, monitor, gate_effect, walk_away_lock, state, adapter) = match view {
            RuntimeView::Running(status) => (
                status.gate.as_str(),
                "running",
                gate_effect(&status),
                if status.walk_away { "on" } else { "off" },
                Some(status.state.as_str()),
                Some(status.adapter.as_str()),
            ),
            RuntimeView::NotRunning => ("off", "not running", "off", "off", None, None),
            RuntimeView::Unreadable => (
                "unknown",
                "unknown (permission denied; run as root)",
                "unknown",
                "unknown",
                None,
                None,
            ),
            RuntimeView::Invalid => (
                "unknown",
                "unknown (invalid status file)",
                "unknown",
                "unknown",
                None,
                None,
            ),
        };
        Self {
            pairing,
            device_id,
            gate,
            monitor,
            gate_effect,
            walk_away_lock,
            state,
            adapter,
            thresholds,
            dir: dir.to_path_buf(),
        }
    }

    /// Human-readable aligned table.
    #[must_use]
    pub fn format_table(&self) -> String {
        format!(
            "Pairing:     {}\nDevice id:   {}\nThresholds:  {}\nGate:        {}\n\
             Gate now:    {}\nWalk-away:   {}\nPhone:       {}\nBluetooth:   {}\n\
             Monitor:     {}\nStore:       {}\n",
            self.pairing.label(),
            self.device_id.as_deref().unwrap_or("-"),
            if self.pairing == PairingStatus::Paired {
                thresholds_label(self.thresholds)
            } else {
                "-".to_string()
            },
            self.gate,
            self.gate_effect,
            self.walk_away_lock,
            self.state.unwrap_or("-"),
            self.adapter.unwrap_or("-"),
            self.monitor,
            self.dir.display()
        )
    }

    /// Machine-readable JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// `near >= N dBm, away <= M dBm (calibrated)`, or the defaults for an uncalibrated record.
fn thresholds_label(thresholds: Option<RssiThresholds>) -> String {
    thresholds.map_or_else(
        || "default (not calibrated)".to_string(),
        |t| {
            format!(
                "near >= {} dBm, away <= {} dBm (calibrated)",
                t.near_dbm(),
                t.away_dbm()
            )
        },
    )
}

/// JSON form of the thresholds: `{ "near_dbm": N, "away_dbm": M }` or `null`.
fn serialize_thresholds<S: serde::Serializer>(
    thresholds: &Option<RssiThresholds>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    match thresholds {
        None => serializer.serialize_none(),
        Some(t) => {
            let mut map = serializer.serialize_struct("Thresholds", 2)?;
            map.serialize_field("near_dbm", &t.near_dbm())?;
            map.serialize_field("away_dbm", &t.away_dbm())?;
            map.end()
        }
    }
}

fn trusted(metadata: &fs::Metadata, mode: u32) -> bool {
    metadata.uid() == nix::unistd::geteuid().as_raw()
        && metadata.permissions().mode() & 0o7777 == mode
}

/// Why a store could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFailure {
    /// Permission denied (the store is root-only).
    Denied,
    /// The directory or the record is not trusted (symlink, owner, mode, type, size).
    Untrusted,
    /// The record is trusted but its content is not a valid record.
    Content,
}

impl ReadFailure {
    fn status(self) -> PairingStatus {
        match self {
            Self::Denied => PairingStatus::Unreadable,
            Self::Untrusted | Self::Content => PairingStatus::Invalid,
        }
    }
}

fn read_failure(error: &std::io::Error) -> ReadFailure {
    if error.kind() == ErrorKind::PermissionDenied {
        ReadFailure::Denied
    } else {
        ReadFailure::Untrusted
    }
}

/// `Ok(true)` for a trusted store directory, `Ok(false)` when it does not exist.
fn check_dir(dir: &Path) -> Result<bool, ReadFailure> {
    let metadata = match fs::symlink_metadata(dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(read_failure(&error)),
    };
    if !metadata.file_type().is_dir() {
        return Err(ReadFailure::Untrusted);
    }
    store_dir_verdict(
        metadata.uid(),
        metadata.permissions().mode(),
        nix::unistd::geteuid().as_raw(),
    )?;
    Ok(true)
}

/// Whether a store directory owned by `owner` with `mode` can be read by `euid` (GitHub #913
/// finding 5). The caller's own `0700` directory is trusted. Root's `0700` directory, the
/// installed `/var/lib/soos/proximity`, is [`ReadFailure::Denied`] for any other user: its state
/// is unknown without root, never `INVALID`. Anything else (another owner, a loose mode) is
/// [`ReadFailure::Untrusted`], as the daemon would refuse it.
///
/// # Errors
/// [`ReadFailure::Denied`] or [`ReadFailure::Untrusted`] as above.
pub const fn store_dir_verdict(owner: u32, mode: u32, euid: u32) -> Result<(), ReadFailure> {
    if mode & 0o7777 != PROXIMITY_DIR_MODE {
        Err(ReadFailure::Untrusted)
    } else if owner == euid {
        Ok(())
    } else if owner == 0 {
        Err(ReadFailure::Denied)
    } else {
        Err(ReadFailure::Untrusted)
    }
}

/// The whole record of a trusted store (v1 or v2); `Ok(None)` when there is none.
///
/// # Errors
/// [`ReadFailure`] for a denied, untrusted or invalid store; never read as "not paired".
pub fn read_record(dir: &Path) -> Result<Option<PairingRecord>, ReadFailure> {
    if !check_dir(dir)? {
        return Ok(None);
    }
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir.join(PAIRING_FILE))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_failure(&error)),
    };
    let metadata = file.metadata().map_err(|e| read_failure(&e))?;
    let limit = u64::try_from(MAX_RECORD_LEN).unwrap_or(u64::MAX);
    if !metadata.file_type().is_file()
        || !trusted(&metadata, PAIRING_FILE_MODE)
        || metadata.len() > limit
    {
        return Err(ReadFailure::Untrusted);
    }
    let mut bytes = Vec::with_capacity(MAX_RECORD_LEN);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| read_failure(&e))?;
    decode_pairing_record(&bytes)
        .map(Some)
        .map_err(|_| ReadFailure::Content)
}

/// A refused store write. Carries no path, address or key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    /// The directory exists but is not trusted (symlink, not a directory, owner, mode).
    #[error("the proximity store directory is not trusted")]
    Untrusted,
    /// An I/O failure.
    #[error("proximity store I/O failed: {0:?}")]
    Io(ErrorKind),
}

impl From<std::io::Error> for WriteError {
    fn from(error: std::io::Error) -> Self {
        if error.raw_os_error() == Some(libc::ELOOP) {
            Self::Untrusted
        } else {
            Self::Io(error.kind())
        }
    }
}

fn write_check_dir(dir: &Path) -> Result<bool, WriteError> {
    match check_dir(dir) {
        Ok(exists) => Ok(exists),
        Err(ReadFailure::Denied) => Err(WriteError::Io(ErrorKind::PermissionDenied)),
        Err(_) => Err(WriteError::Untrusted),
    }
}

/// Writes `record` atomically into `dir` (see the module documentation).
///
/// # Errors
/// An untrusted directory or an I/O failure; nothing is left behind.
pub fn write_record(dir: &Path, record: &PairingRecord) -> Result<(), WriteError> {
    if !write_check_dir(dir)? {
        DirBuilder::new().mode(PROXIMITY_DIR_MODE).create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(PROXIMITY_DIR_MODE))?;
        if !write_check_dir(dir)? {
            return Err(WriteError::Io(ErrorKind::NotFound));
        }
    }
    let temp = dir.join(TEMP_FILE);
    // A stale temporary file (or anything planted there) is unlinked, never opened.
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let result = write_synced(&temp, encode_pairing_record(record).as_bytes())
        .and_then(|()| fs::rename(&temp, dir.join(PAIRING_FILE)).map_err(WriteError::from))
        .and_then(|()| File::open(dir)?.sync_all().map_err(WriteError::from));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Creates `path` (`create_new`, `O_NOFOLLOW`, mode `0600`), writes `bytes` and syncs.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PAIRING_FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    // The umask can only remove bits; set the exact mode on the open descriptor.
    file.set_permissions(fs::Permissions::from_mode(PAIRING_FILE_MODE))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Removes the record of a trusted store; `Ok(false)` when there was none.
///
/// # Errors
/// An untrusted directory or an I/O failure.
pub fn remove_record(dir: &Path) -> Result<bool, WriteError> {
    if !write_check_dir(dir)? {
        return Ok(false);
    }
    match fs::remove_file(dir.join(PAIRING_FILE)) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    File::open(dir)?.sync_all()?;
    Ok(true)
}
