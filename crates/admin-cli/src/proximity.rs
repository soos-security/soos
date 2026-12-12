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
//! The gate is always `off` and the monitor `not running` in this version: nothing in the
//! daemon starts the adapter or reads the proximity state yet.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use soos_proximity::{decode_record, MAX_RECORD_LEN};

/// Directory of the store; equals `soos_daemon::proximity::PROXIMITY_DIR`.
pub const DEFAULT_PROXIMITY_DIR: &str = "/var/lib/soos/proximity";
/// Record file name; equals `soos_daemon::proximity::PAIRING_FILE`.
pub const PAIRING_FILE: &str = "device";
/// Record mode; equals `soos_daemon::proximity::PAIRING_FILE_MODE`.
const PAIRING_FILE_MODE: u32 = 0o600;
/// Directory mode; equals `soos_daemon::proximity::PROXIMITY_DIR_MODE`.
const PROXIMITY_DIR_MODE: u32 = 0o700;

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
    /// The proximity gate: always `off` in this version.
    pub gate: &'static str,
    /// The BlueZ monitor: always `not running` in this version.
    pub monitor: &'static str,
    /// The store directory that was probed.
    pub dir: PathBuf,
}

impl ProximityStatusReport {
    /// Probes the store in `dir` without writing anything.
    #[must_use]
    pub fn probe(dir: &Path) -> Self {
        let (pairing, device_id) = match read_store(dir) {
            Ok(Some(id)) => (PairingStatus::Paired, Some(id)),
            Ok(None) => (PairingStatus::NotPaired, None),
            Err(status) => (status, None),
        };
        Self {
            pairing,
            device_id,
            gate: "off",
            monitor: "not running",
            dir: dir.to_path_buf(),
        }
    }

    /// Human-readable aligned table.
    #[must_use]
    pub fn format_table(&self) -> String {
        format!(
            "Pairing:     {}\nDevice id:   {}\nGate:        {}\nMonitor:     {}\nStore:       {}\n",
            self.pairing.label(),
            self.device_id.as_deref().unwrap_or("-"),
            self.gate,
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

fn denied(error: &std::io::Error) -> PairingStatus {
    if error.kind() == ErrorKind::PermissionDenied {
        PairingStatus::Unreadable
    } else {
        PairingStatus::Invalid
    }
}

fn trusted(metadata: &fs::Metadata, mode: u32) -> bool {
    metadata.uid() == nix::unistd::geteuid().as_raw()
        && metadata.permissions().mode() & 0o7777 == mode
}

/// The device id of a trusted record; `Ok(None)` when there is none.
fn read_store(dir: &Path) -> Result<Option<String>, PairingStatus> {
    let metadata = match fs::symlink_metadata(dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(denied(&error)),
    };
    if !metadata.file_type().is_dir() || !trusted(&metadata, PROXIMITY_DIR_MODE) {
        return Err(PairingStatus::Invalid);
    }
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir.join(PAIRING_FILE))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(denied(&error)),
    };
    let metadata = file.metadata().map_err(|e| denied(&e))?;
    let limit = u64::try_from(MAX_RECORD_LEN).unwrap_or(u64::MAX);
    if !metadata.file_type().is_file()
        || !trusted(&metadata, PAIRING_FILE_MODE)
        || metadata.len() > limit
    {
        return Err(PairingStatus::Invalid);
    }
    let mut bytes = Vec::with_capacity(MAX_RECORD_LEN);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| denied(&e))?;
    decode_record(&bytes)
        .map(|device| Some(device.id().to_hex()))
        .map_err(|_| PairingStatus::Invalid)
}
