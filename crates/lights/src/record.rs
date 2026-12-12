//! Snapshot and restore record (spec §3.5): identity hashes, the 0600 atomic record in
//! `$XDG_RUNTIME_DIR`, the matcher (full identity, then the location-free `id_stable` when
//! unique), and the replay rule (age, port, protocol).
//!
//! Phase 2 (TDD Red) skeleton.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sdk::codec::{CodecError, Controller};

/// The record file name in the runtime directory.
pub const RECORD_FILE_NAME: &str = "soos-lights-restore.json";
/// The only accepted `v`.
pub const RECORD_VERSION: u32 = 1;
/// Largest accepted record.
pub const MAX_RECORD_BYTES: u64 = 2 * 1024 * 1024;
/// A record older than this is dropped with a WARN.
pub const RESTORE_MAX_AGE_S: u64 = 3600;
/// Retry period of a failed startup restore.
pub const RESTORE_RETRY_MS: u64 = 5000;

/// One device of the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordDevice {
    /// SHA-256 hex of `name ‖ 0 ‖ vendor ‖ 0 ‖ location ‖ 0 ‖ serial`.
    pub id: String,
    /// SHA-256 hex of `name ‖ 0 ‖ vendor ‖ 0 ‖ serial` (location-free).
    pub id_stable: String,
    /// The previous active mode index.
    pub mode_index: u32,
    /// Lowercase hex of the previous mode record (`encode_mode_record`).
    pub mode: String,
    /// The previous LED colours.
    pub colors: Vec<u32>,
}

/// The record file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreRecord {
    /// [`RECORD_VERSION`].
    pub v: u32,
    /// Wall clock of the write, unix ms.
    pub written_unix_ms: u64,
    /// The server port.
    pub port: u16,
    /// The negotiated protocol version.
    pub protocol: u32,
    /// At most `MAX_CONTROLLERS` devices.
    pub devices: Vec<RecordDevice>,
}

/// A record error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
    /// The runtime directory is not owned by the uid or is group/other accessible.
    #[error("lights runtime directory unsafe")]
    UnsafeDir,
    /// A symlink or a non-regular file.
    #[error("lights restore record not a regular file")]
    NotRegular,
    /// Owned by another uid.
    #[error("lights restore record wrong owner")]
    WrongOwner,
    /// Group or other permission bits.
    #[error("lights restore record insecure mode")]
    InsecureMode,
    /// Larger than [`MAX_RECORD_BYTES`].
    #[error("lights restore record too large")]
    TooLarge,
    /// Not a valid record (JSON, version, hex, hash shape).
    #[error("lights restore record malformed")]
    Malformed,
    /// A count above its bound.
    #[error("lights restore record above its bounds")]
    Bound,
    /// Any other I/O error.
    #[error("lights restore record I/O error")]
    Io,
}

/// Lowercase hex.
#[must_use]
pub fn to_hex(_bytes: &[u8]) -> String {
    String::new()
}

/// Parses lowercase hex; `None` on an odd length or a non-hex character.
#[must_use]
pub fn from_hex(_text: &str) -> Option<Vec<u8>> {
    None
}

/// The full identity hash of a device.
#[must_use]
pub fn identity_hash(_controller: &Controller) -> String {
    String::new()
}

/// The location-free identity hash of a device (`id_stable`, also the `lights.toml` key).
#[must_use]
pub fn stable_hash(_controller: &Controller) -> String {
    String::new()
}

/// The snapshot of a device: identities, the active mode index and record, the colours.
///
/// # Errors
/// A [`CodecError`] when the active mode cannot be encoded.
pub fn snapshot(_controller: &Controller, _protocol: u32) -> Result<RecordDevice, CodecError> {
    Err(CodecError::Truncated)
}

/// Serializes a record (bounded).
///
/// # Errors
/// [`RecordError::Bound`], [`RecordError::Malformed`].
pub fn encode_record(_record: &RestoreRecord) -> Result<Vec<u8>, RecordError> {
    Err(RecordError::Io)
}

/// Parses and bounds a record: at most [`MAX_RECORD_BYTES`], `v == 1`, at most
/// `MAX_CONTROLLERS` devices, at most `MAX_LEDS` colours each, 64-hex hashes, hex modes.
///
/// # Errors
/// [`RecordError::TooLarge`], [`RecordError::Malformed`], [`RecordError::Bound`].
pub fn parse_record(_bytes: &[u8]) -> Result<RestoreRecord, RecordError> {
    Err(RecordError::Io)
}

/// Writes `dir/RECORD_FILE_NAME` atomically (directory checked, temp `O_EXCL | O_NOFOLLOW`
/// 0600, rename).
///
/// # Errors
/// [`RecordError::UnsafeDir`], [`RecordError::Io`], [`RecordError::Bound`].
pub fn write_record(_dir: &Path, _uid: u32, _record: &RestoreRecord) -> Result<(), RecordError> {
    Ok(())
}

/// Reads the record (`O_NOFOLLOW`, owner, mode `& 0o077 == 0`, bounded); `Ok(None)` when
/// missing.
///
/// # Errors
/// Every [`RecordError`] but `UnsafeDir`.
pub fn read_record(_dir: &Path, _uid: u32) -> Result<Option<RestoreRecord>, RecordError> {
    Ok(None)
}

/// Removes the record; a missing record is not an error.
///
/// # Errors
/// [`RecordError::Io`].
pub fn delete_record(_dir: &Path) -> Result<(), RecordError> {
    Ok(())
}

/// Matches record devices to current devices: `(record position, device index)` pairs. Full
/// identity first; else `id_stable` only when unique among both the current devices and the
/// record; an index is never an identity.
#[must_use]
pub fn match_record(_record: &[RecordDevice], _current: &[(u32, Controller)]) -> Vec<(usize, u32)> {
    Vec::new()
}

/// Whether a record may be replayed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayDecision {
    /// Age, port and protocol fit.
    Replay,
    /// Not now (another protocol or port); kept until its age limit.
    Keep,
    /// Older than [`RESTORE_MAX_AGE_S`]: dropped with a WARN.
    Drop,
}

/// The replay rule.
#[must_use]
pub fn replay_decision(
    _record: &RestoreRecord,
    _now_unix_ms: u64,
    _port: u16,
    _protocol: u32,
) -> ReplayDecision {
    ReplayDecision::Keep
}
