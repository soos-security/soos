//! The durable keyboard record `lights-kbd.json` (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.5): one 0600 file in `Options.state_dir`
//! (covers a crash and a reboot), written before the first keyboard write, read back with
//! the owner, mode and size checks of `record.rs`.
//!
//! TDD Red phase: stubs with the specified signatures.

use std::path::Path;

use crate::record::RecordError;

/// The file name in `Options.state_dir`.
pub const KBD_RECORD_FILE_NAME: &str = "lights-kbd.json";
/// The format version.
pub const KBD_RECORD_VERSION: u32 = 1;
/// Largest accepted file.
pub const MAX_KBD_RECORD_BYTES: u64 = 16 * 1024;
/// A record older than this is dropped with a WARN instead of replayed.
pub const KBD_RECORD_MAX_AGE_S: u64 = 7 * 24 * 3600;

/// One captured backlight.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbdRecordEntry {
    /// The UPower object path (a valid `BacklightPath`).
    pub path: String,
    /// The level to restore (`0..=max`).
    pub level: i32,
    /// The backlight's maximum when captured (`1..=MAX_LEVEL`).
    pub max: i32,
}

/// The record.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbdRecord {
    /// [`KBD_RECORD_VERSION`].
    pub v: u32,
    /// When written (Unix ms; bounds the replay and the carry to seven days).
    pub written_unix_ms: u64,
    /// At most `MAX_BACKLIGHTS` entries, unique paths.
    pub backlights: Vec<KbdRecordEntry>,
}

/// Encodes a record (the same refusals as [`parse_kbd_record`]).
///
/// # Errors
/// [`RecordError`].
pub fn encode_kbd_record(r: &KbdRecord) -> Result<Vec<u8>, RecordError> {
    // TDD Red stub.
    let _ = r;
    Err(RecordError::Malformed)
}

/// Refuses: another `v`, more than `MAX_BACKLIGHTS` entries, a path `BacklightPath::parse`
/// refuses, duplicate paths, `max` outside `1..=MAX_LEVEL`, `level` outside `0..=max`,
/// oversize.
///
/// # Errors
/// [`RecordError`].
pub fn parse_kbd_record(bytes: &[u8]) -> Result<KbdRecord, RecordError> {
    // TDD Red stub.
    let _ = bytes;
    Err(RecordError::Malformed)
}

/// Writes `dir/lights-kbd.json` atomically (0600 temp `O_EXCL | O_NOFOLLOW`, rename,
/// directory sync) after the owned-directory check.
///
/// # Errors
/// [`RecordError`].
pub fn write_kbd_record(dir: &Path, uid: u32, r: &KbdRecord) -> Result<(), RecordError> {
    // TDD Red stub.
    let _ = (dir, uid, r);
    Err(RecordError::Io)
}

/// Reads `dir/lights-kbd.json` (`O_NOFOLLOW`, regular, owned by `uid`, `mode & 0o077 == 0`,
/// at most [`MAX_KBD_RECORD_BYTES`]); `Ok(None)` when missing.
///
/// # Errors
/// [`RecordError`].
pub fn read_kbd_record(dir: &Path, uid: u32) -> Result<Option<KbdRecord>, RecordError> {
    // TDD Red stub.
    let _ = (dir, uid);
    Ok(None)
}

/// Removes `dir/lights-kbd.json`; a missing file is not an error.
///
/// # Errors
/// [`RecordError::Io`].
pub fn delete_kbd_record(dir: &Path) -> Result<(), RecordError> {
    // TDD Red stub.
    let _ = dir;
    Ok(())
}
