//! The durable keyboard record `lights-kbd.json` (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.5): one 0600 file in `Options.state_dir`
//! (covers a crash and a reboot), written before the first keyboard write, read back with
//! the owner, mode and size checks of `record.rs` (auditor constraint 24).

use std::collections::HashSet;
use std::path::Path;

use soos_kbd_backlight::{BacklightPath, MAX_BACKLIGHTS, MAX_LEVEL};

use crate::record::{delete_record_file, read_bytes_file, write_bytes_file, RecordError};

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

/// The §5.5 bounds of a record.
fn check(r: &KbdRecord) -> Result<(), RecordError> {
    if r.v != KBD_RECORD_VERSION {
        return Err(RecordError::Malformed);
    }
    if r.backlights.len() > MAX_BACKLIGHTS {
        return Err(RecordError::Bound);
    }
    let mut seen = HashSet::new();
    for e in &r.backlights {
        if BacklightPath::parse(&e.path).is_err() || !seen.insert(e.path.as_str()) {
            return Err(RecordError::Malformed);
        }
        if !(1..=MAX_LEVEL).contains(&e.max) || !(0..=e.max).contains(&e.level) {
            return Err(RecordError::Malformed);
        }
    }
    Ok(())
}

/// Encodes a record (the same refusals as [`parse_kbd_record`]).
///
/// # Errors
/// [`RecordError`].
pub fn encode_kbd_record(r: &KbdRecord) -> Result<Vec<u8>, RecordError> {
    check(r)?;
    let bytes = serde_json::to_vec(r).map_err(|_| RecordError::Malformed)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_KBD_RECORD_BYTES {
        return Err(RecordError::Bound);
    }
    Ok(bytes)
}

/// Refuses: another `v`, more than `MAX_BACKLIGHTS` entries, a path `BacklightPath::parse`
/// refuses, duplicate paths, `max` outside `1..=MAX_LEVEL`, `level` outside `0..=max`,
/// oversize.
///
/// # Errors
/// [`RecordError`].
pub fn parse_kbd_record(bytes: &[u8]) -> Result<KbdRecord, RecordError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_KBD_RECORD_BYTES {
        return Err(RecordError::TooLarge);
    }
    let r: KbdRecord = serde_json::from_slice(bytes).map_err(|_| RecordError::Malformed)?;
    check(&r)?;
    Ok(r)
}

/// Writes `dir/lights-kbd.json` atomically (0600 temp `O_EXCL | O_NOFOLLOW`, rename,
/// directory sync) after the owned-directory check.
///
/// # Errors
/// [`RecordError`].
pub fn write_kbd_record(dir: &Path, uid: u32, r: &KbdRecord) -> Result<(), RecordError> {
    let bytes = encode_kbd_record(r)?;
    write_bytes_file(dir, KBD_RECORD_FILE_NAME, uid, &bytes)
}

/// Reads `dir/lights-kbd.json` (`O_NOFOLLOW`, regular, owned by `uid`, `mode & 0o077 == 0`,
/// at most [`MAX_KBD_RECORD_BYTES`]); `Ok(None)` when missing.
///
/// # Errors
/// [`RecordError`].
pub fn read_kbd_record(dir: &Path, uid: u32) -> Result<Option<KbdRecord>, RecordError> {
    match read_bytes_file(dir, KBD_RECORD_FILE_NAME, uid, MAX_KBD_RECORD_BYTES)? {
        Some(bytes) => parse_kbd_record(&bytes).map(Some),
        None => Ok(None),
    }
}

/// Removes `dir/lights-kbd.json`; a missing file is not an error.
///
/// # Errors
/// [`RecordError::Io`].
pub fn delete_kbd_record(dir: &Path) -> Result<(), RecordError> {
    delete_record_file(dir, KBD_RECORD_FILE_NAME)
}
