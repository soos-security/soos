//! The phone-set threshold file `remote-intruder-threshold.json` next to `remote.toml`
//! (GitHub #839, architect spec `AI/architect_spec_intruder_threshold_phone.md` §3.2).
//!
//! - [`read_threshold`]: the same open, fstat and bounded-read rules as the armed-state file
//!   (no final link followed, no blocking, a regular file owned by the uid, `mode & 0o077 ==
//!   0`, at most [`MAX_THRESHOLD_FILE_BYTES`]), then a strict decode: unknown fields refused,
//!   `v == THRESHOLD_FILE_VERSION`, a threshold in `1..=10` (never clamped).
//! - [`write_threshold`]: the shared atomic 0600 writer with fsync of the file and directory.
//! - [`effective_threshold`]: the precedence rule D-1. A readable valid file wins (source
//!   `Phone`); a missing file gives the `remote.toml` value; an unreadable file gives the
//!   `remote.toml` value too, flagged. The engine and the GUI apply the same stateless rule.
//!
//! soos code never removes the file: deleting it is the owner's way back to `remote.toml`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state_file::{
    read_owned_bounded, write_atomic_owned, ArmSource, Durability, StateFileError,
};
use crate::{Threshold, MAX_THRESHOLD_FILE_BYTES, THRESHOLD_FILE_NAME, THRESHOLD_FILE_VERSION};

/// The file content (`deny_unknown_fields`). Wire form:
/// `{"v":1,"threshold":4,"changed_unix_ms":1765700000000,"by":"phone"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThresholdState {
    /// Always `THRESHOLD_FILE_VERSION`.
    pub v: u32,
    /// `MIN_THRESHOLD..=MAX_THRESHOLD`.
    pub threshold: u8,
    /// When it changed, unix ms.
    pub changed_unix_ms: u64,
    /// Who changed it; only `phone` is written today.
    pub by: ArmSource,
}

/// Where the effective threshold comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdSource {
    /// `intruder_alarm_threshold` of `remote.toml` (or its default).
    RemoteToml,
    /// A readable, valid threshold file.
    Phone,
}

/// The threshold the alarm uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveThreshold {
    /// The value in use.
    pub threshold: Threshold,
    /// Where it comes from.
    pub source: ThresholdSource,
    /// The file exists but could not be used (the `remote.toml` value applies).
    pub file_unreadable: bool,
}

/// Reads the file; `Ok(None)` when missing.
///
/// # Errors
/// Every [`StateFileError`] but `UnsafeDir`; an out-of-range threshold is `Malformed`.
pub fn read_threshold(
    path: &Path,
    uid: u32,
) -> Result<Option<(ThresholdState, Threshold)>, StateFileError> {
    let Some((buf, _)) = read_owned_bounded(path, uid, MAX_THRESHOLD_FILE_BYTES)? else {
        return Ok(None);
    };
    let state: ThresholdState =
        serde_json::from_slice(&buf).map_err(|_| StateFileError::Malformed)?;
    if state.v != THRESHOLD_FILE_VERSION {
        return Err(StateFileError::Malformed);
    }
    let threshold =
        Threshold::new(u64::from(state.threshold)).map_err(|_| StateFileError::Malformed)?;
    Ok(Some((state, threshold)))
}

/// Atomic 0600 write (fsync of the file and of the directory).
///
/// # Errors
/// [`StateFileError::UnsafeDir`], [`StateFileError::NotRegular`], [`StateFileError::Io`].
pub fn write_threshold(
    path: &Path,
    uid: u32,
    threshold: Threshold,
    by: ArmSource,
    now_unix_ms: u64,
) -> Result<(), StateFileError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(StateFileError::Io)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(StateFileError::Io)?;
    let bytes = serde_json::to_vec(&ThresholdState {
        v: THRESHOLD_FILE_VERSION,
        threshold: threshold.get(),
        changed_unix_ms: now_unix_ms,
        by,
    })
    .map_err(|_| StateFileError::Io)?;
    write_atomic_owned(parent, name, uid, &bytes, Durability::Synced)
}

/// `<dir of remote_toml>/THRESHOLD_FILE_NAME`; `None` when `remote_toml` has no parent.
#[must_use]
pub fn threshold_path_next_to(remote_toml: &Path) -> Option<PathBuf> {
    remote_toml
        .parent()
        .filter(|_| remote_toml.file_name().is_some())
        .map(|dir| dir.join(THRESHOLD_FILE_NAME))
}

/// The precedence rule of D-1 (pure, total): a valid file wins; a missing file gives
/// `config`; an unreadable file gives `config`, flagged.
#[must_use]
pub fn effective_threshold(
    config: Threshold,
    file: Result<Option<Threshold>, StateFileError>,
) -> EffectiveThreshold {
    match file {
        Ok(Some(threshold)) => EffectiveThreshold {
            threshold,
            source: ThresholdSource::Phone,
            file_unreadable: false,
        },
        Ok(None) => EffectiveThreshold {
            threshold: config,
            source: ThresholdSource::RemoteToml,
            file_unreadable: false,
        },
        Err(_) => EffectiveThreshold {
            threshold: config,
            source: ThresholdSource::RemoteToml,
            file_unreadable: true,
        },
    }
}
