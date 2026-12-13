//! Snapshot and restore record (spec §3.5): identity hashes, the 0600 atomic record in
//! `$XDG_RUNTIME_DIR`, the matcher (full identity, then the location-free `id_stable` when
//! unique), and the replay rule (age, port, protocol).

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::sdk::codec::{
    encode_mode_record, CodecError, Controller, MAX_COLORS, MAX_CONTROLLERS, MAX_LEDS,
    MAX_STRING_BYTES,
};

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

/// The longest mode record: the longest name, twelve 32-bit fields, the colour count and the
/// most colours (bounds the hex `mode` field before decoding).
const MAX_MODE_RECORD_BYTES: usize = 2 + MAX_STRING_BYTES + 12 * 4 + 2 + 4 * MAX_COLORS;

/// Lowercase hex.
#[must_use]
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for b in bytes {
        for nibble in [b >> 4, b & 0x0F] {
            if let Some(d) = DIGITS.get(usize::from(nibble)) {
                out.push(char::from(*d));
            }
        }
    }
    out
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => c.checked_sub(b'0'),
        b'a'..=b'f' => c.checked_sub(b'a').and_then(|v| v.checked_add(10)),
        _ => None,
    }
}

/// Parses lowercase hex; `None` on an odd length or a non-hex character.
#[must_use]
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    // Even and odd bytes zipped: no chunking helper, no index arithmetic.
    for (hi, lo) in bytes.iter().step_by(2).zip(bytes.iter().skip(1).step_by(2)) {
        out.push(nibble(*hi)?.checked_mul(16)?.checked_add(nibble(*lo)?)?);
    }
    Some(out)
}

fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            h.update([0u8]);
        }
        h.update(part);
    }
    to_hex(&h.finalize())
}

/// The full identity hash of a device.
#[must_use]
pub fn identity_hash(controller: &Controller) -> String {
    sha256_hex(&[
        &controller.name,
        &controller.vendor,
        &controller.location,
        &controller.serial,
    ])
}

/// The location-free identity hash of a device (`id_stable`, also the `lights.toml` key).
#[must_use]
pub fn stable_hash(controller: &Controller) -> String {
    sha256_hex(&[&controller.name, &controller.vendor, &controller.serial])
}

/// The snapshot of a device: identities, the active mode index and record, the colours.
///
/// # Errors
/// A [`CodecError`] when the active mode cannot be encoded.
pub fn snapshot(controller: &Controller, protocol: u32) -> Result<RecordDevice, CodecError> {
    let mode = controller
        .modes
        .get(controller.active_mode)
        .ok_or(CodecError::BadActiveMode)?;
    if controller.colors.len() > MAX_LEDS {
        return Err(CodecError::Bound);
    }
    Ok(RecordDevice {
        id: identity_hash(controller),
        id_stable: stable_hash(controller),
        mode_index: u32::try_from(controller.active_mode).map_err(|_| CodecError::BadActiveMode)?,
        mode: to_hex(&encode_mode_record(mode, protocol)?),
        colors: controller.colors.clone(),
    })
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The bounds of a record (shared by the encoder and the parser).
fn check_bounds(record: &RestoreRecord) -> Result<(), RecordError> {
    let max = usize::try_from(MAX_CONTROLLERS).unwrap_or(usize::MAX);
    if record.devices.len() > max {
        return Err(RecordError::Bound);
    }
    for d in &record.devices {
        if d.colors.len() > MAX_LEDS || d.mode.len() > MAX_MODE_RECORD_BYTES.saturating_mul(2) {
            return Err(RecordError::Bound);
        }
    }
    Ok(())
}

/// Serializes a record (bounded).
///
/// # Errors
/// [`RecordError::Bound`], [`RecordError::Malformed`].
pub fn encode_record(record: &RestoreRecord) -> Result<Vec<u8>, RecordError> {
    check_bounds(record)?;
    let bytes = serde_json::to_vec(record).map_err(|_| RecordError::Malformed)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_RECORD_BYTES {
        return Err(RecordError::Bound);
    }
    Ok(bytes)
}

/// Parses and bounds a record: at most [`MAX_RECORD_BYTES`], `v == 1`, at most
/// `MAX_CONTROLLERS` devices, at most `MAX_LEDS` colours each, 64-hex hashes, hex modes.
///
/// # Errors
/// [`RecordError::TooLarge`], [`RecordError::Malformed`], [`RecordError::Bound`].
pub fn parse_record(bytes: &[u8]) -> Result<RestoreRecord, RecordError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_RECORD_BYTES {
        return Err(RecordError::TooLarge);
    }
    let record: RestoreRecord =
        serde_json::from_slice(bytes).map_err(|_| RecordError::Malformed)?;
    if record.v != RECORD_VERSION {
        return Err(RecordError::Malformed);
    }
    check_bounds(&record)?;
    for d in &record.devices {
        if !is_hash(&d.id) || !is_hash(&d.id_stable) || from_hex(&d.mode).is_none() {
            return Err(RecordError::Malformed);
        }
    }
    Ok(record)
}

/// A per-process counter that makes every temp name unique (auditor constraint C23).
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A plain file name: not empty, no `/`, not `.` or `..` (the record I/O never leaves `dir`).
fn plain_name(name: &str) -> Result<(), RecordError> {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err(RecordError::Io);
    }
    Ok(())
}

/// Creates a fresh temp file `.{name}.{pid}.{nanos}.{n}.tmp`, mode 0600, never following a
/// link.
fn create_temp(dir: &Path, name: &str) -> Result<(File, PathBuf), RecordError> {
    let pid = std::process::id();
    for _ in 0..3 {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tmp = dir.join(format!(".{name}.{pid}.{nanos}.{n}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
        {
            Ok(file) => return Ok((file, tmp)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(RecordError::Io),
        }
    }
    Err(RecordError::Io)
}

/// Checks that `dir` is a directory (not a link) owned by `uid` with `mode & 0o077 == 0`.
///
/// # Errors
/// [`RecordError::UnsafeDir`].
pub fn check_private_dir(dir: &Path, uid: u32) -> Result<(), RecordError> {
    let meta = fs::symlink_metadata(dir).map_err(|_| RecordError::UnsafeDir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(RecordError::UnsafeDir);
    }
    Ok(())
}

/// Checks that `dir` is a directory (not a link) owned by `uid` with no group or other write
/// bit (`mode & 0o022 == 0`): the rule of the `soos` state directory (Part 3b §3b.3a).
///
/// # Errors
/// [`RecordError::UnsafeDir`].
pub fn check_owned_dir(dir: &Path, uid: u32) -> Result<(), RecordError> {
    let meta = fs::symlink_metadata(dir).map_err(|_| RecordError::UnsafeDir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err(RecordError::UnsafeDir);
    }
    Ok(())
}

/// Writes `dir/RECORD_FILE_NAME` atomically (directory checked, temp `O_EXCL | O_NOFOLLOW`
/// 0600, rename).
///
/// # Errors
/// [`RecordError::UnsafeDir`], [`RecordError::Io`], [`RecordError::Bound`].
pub fn write_record(dir: &Path, uid: u32, record: &RestoreRecord) -> Result<(), RecordError> {
    encode_record(record)?;
    check_private_dir(dir, uid)?;
    write_record_file(dir, RECORD_FILE_NAME, uid, record)
}

/// Reads the record (`O_NOFOLLOW`, owner, mode `& 0o077 == 0`, bounded); `Ok(None)` when
/// missing.
///
/// # Errors
/// Every [`RecordError`] but `UnsafeDir`.
pub fn read_record(dir: &Path, uid: u32) -> Result<Option<RestoreRecord>, RecordError> {
    read_record_file(dir, RECORD_FILE_NAME, uid)
}

/// Removes the record; a missing record is not an error.
///
/// # Errors
/// [`RecordError::Io`].
pub fn delete_record(dir: &Path) -> Result<(), RecordError> {
    delete_record_file(dir, RECORD_FILE_NAME)
}

/// Writes `dir/name` atomically: the record encoded (bounded) first, the directory checked
/// ([`check_owned_dir`]), a temp `.{name}.{pid}.{nanos}.{n}.tmp` created `O_EXCL |
/// O_NOFOLLOW` 0600, written and synced, renamed over `dir/name`, then the directory synced so
/// the file survives a power loss; the temp is removed on any error. [`write_record`] is this
/// with [`RECORD_FILE_NAME`] after its stricter directory check (Part 3b §3b.3a, the durable
/// base copy).
///
/// # Errors
/// [`RecordError::UnsafeDir`], [`RecordError::Io`], [`RecordError::Bound`].
pub fn write_record_file(
    dir: &Path,
    name: &str,
    uid: u32,
    record: &RestoreRecord,
) -> Result<(), RecordError> {
    plain_name(name)?;
    let bytes = encode_record(record)?;
    write_bytes_file(dir, name, uid, &bytes)
}

/// Writes `bytes` to `dir/name` atomically: the directory checked ([`check_owned_dir`]), a
/// temp `.{name}.{pid}.{nanos}.{n}.tmp` created `O_EXCL | O_NOFOLLOW | O_CLOEXEC` 0600,
/// written and synced, renamed over `dir/name`, then the directory synced; the temp is
/// removed on any error. The byte-level helper of [`write_record_file`] and of the keyboard
/// record (Part 5 §5.5).
///
/// # Errors
/// [`RecordError::UnsafeDir`], [`RecordError::Io`].
pub fn write_bytes_file(dir: &Path, name: &str, uid: u32, bytes: &[u8]) -> Result<(), RecordError> {
    plain_name(name)?;
    check_owned_dir(dir, uid)?;
    let (mut file, tmp) = create_temp(dir, name)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&tmp, dir.join(name)));
    drop(file);
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err(RecordError::Io);
    }
    sync_dir(dir)
}

/// Syncs a directory (its entries survive a power loss), never following a link.
fn sync_dir(dir: &Path) -> Result<(), RecordError> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|_| RecordError::Io)
}

/// Reads `dir/name` with the rules of [`read_record`] (`O_NOFOLLOW`, owner, mode
/// `& 0o077 == 0`, bounded); `Ok(None)` when missing.
///
/// # Errors
/// Every [`RecordError`] but `UnsafeDir`.
pub fn read_record_file(
    dir: &Path,
    name: &str,
    uid: u32,
) -> Result<Option<RestoreRecord>, RecordError> {
    match read_bytes_file(dir, name, uid, MAX_RECORD_BYTES)? {
        Some(buf) => parse_record(&buf).map(Some),
        None => Ok(None),
    }
}

/// Reads the bytes of `dir/name`: opened `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, then fstat
/// (regular, owned by `uid`, `mode & 0o077 == 0`, at most `max` bytes), read through
/// `take(max + 1)` and the length checked again; `Ok(None)` when missing. The byte-level
/// helper of [`read_record_file`] and of the keyboard record (Part 5 §5.5).
///
/// # Errors
/// Every [`RecordError`] but `UnsafeDir`, `Malformed` and `Bound`.
pub fn read_bytes_file(
    dir: &Path,
    name: &str,
    uid: u32,
    max: u64,
) -> Result<Option<Vec<u8>>, RecordError> {
    plain_name(name)?;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.join(name))
    {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENXIO)) => {
            return Err(RecordError::NotRegular)
        }
        Err(_) => return Err(RecordError::Io),
    };
    let meta = file.metadata().map_err(|_| RecordError::Io)?;
    if !meta.file_type().is_file() {
        return Err(RecordError::NotRegular);
    }
    if meta.uid() != uid {
        return Err(RecordError::WrongOwner);
    }
    if meta.mode() & 0o077 != 0 {
        return Err(RecordError::InsecureMode);
    }
    if meta.len() > max {
        return Err(RecordError::TooLarge);
    }
    let mut buf = Vec::new();
    file.take(max.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| RecordError::Io)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > max {
        return Err(RecordError::TooLarge);
    }
    Ok(Some(buf))
}

/// Removes `dir/name`; a missing file is not an error.
///
/// # Errors
/// [`RecordError::Io`].
pub fn delete_record_file(dir: &Path, name: &str) -> Result<(), RecordError> {
    plain_name(name)?;
    match fs::remove_file(dir.join(name)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(RecordError::Io),
    }
}

/// Matches record devices to current devices: `(record position, device index)` pairs. Full
/// identity first, only when unique among both the current devices and the record; else
/// `id_stable` only when unique among both; an index is never an identity, and no current
/// device is ever matched twice.
#[must_use]
pub fn match_record(record: &[RecordDevice], current: &[(u32, Controller)]) -> Vec<(usize, u32)> {
    let hashes: Vec<(u32, String, String)> = current
        .iter()
        .map(|(i, c)| (*i, identity_hash(c), stable_hash(c)))
        .collect();
    let mut out = Vec::new();
    for (pos, d) in record.iter().enumerate() {
        // A full identity matches only when unique on both sides: two identical devices
        // (same name, vendor, location and serial) are never restored from one entry.
        let full_in_record = record.iter().filter(|r| r.id == d.id).count();
        let mut full = hashes.iter().filter(|(_, id, _)| *id == d.id);
        if let (1, Some((index, _, _)), None) = (full_in_record, full.next(), full.next()) {
            out.push((pos, *index));
            continue;
        }
        let in_record = record.iter().filter(|r| r.id_stable == d.id_stable).count();
        let mut in_current = hashes.iter().filter(|(_, _, s)| *s == d.id_stable);
        if let (1, Some((index, _, _)), None) = (in_record, in_current.next(), in_current.next()) {
            out.push((pos, *index));
        }
    }
    out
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

/// The replay rule: older than [`RESTORE_MAX_AGE_S`], or dated more than that in the future
/// (forged or a clock jump; auditor constraint C25), is `Drop`; another port or protocol is
/// `Keep`; else `Replay`.
#[must_use]
pub fn replay_decision(
    record: &RestoreRecord,
    now_unix_ms: u64,
    port: u16,
    protocol: u32,
) -> ReplayDecision {
    let max_age_ms = RESTORE_MAX_AGE_S.saturating_mul(1000);
    let too_old = now_unix_ms > record.written_unix_ms.saturating_add(max_age_ms);
    let future = record.written_unix_ms > now_unix_ms.saturating_add(max_age_ms);
    if too_old || future {
        return ReplayDecision::Drop;
    }
    if record.port != port || record.protocol != protocol {
        return ReplayDecision::Keep;
    }
    ReplayDecision::Replay
}
