//! The runtime alarm signal file `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (GitHub #743,
//! architect spec `AI/architect_spec_intruder_alarm.md` §2.2 and §2b.3, signal v2):
//! `soos-remote` writes it while the intruder alarm flashes, refreshing it every
//! [`ALARM_SIGNAL_REFRESH_MS`], and a light (the lock-screen vignette) reads it.
//!
//! The file carries wall-clock times (QML has no monotonic clock) and an explicit expiry, so
//! every reader applies one rule ([`AlarmSignal::is_live`]). Std fs only.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state_file::{write_atomic_owned, Durability, StateFileError};
use crate::ALARM_DURATION_S;

// The constant lines below keep exactly these shapes: `tests/invariants` reads them as text.
pub const ALARM_SIGNAL_FILE_NAME: &str = "soos-intruder-alarm.json";
pub const ALARM_SIGNAL_VERSION: u32 = 2;
pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // 35_000
pub const ALARM_SIGNAL_REFRESH_MS: u64 = 10_000;
pub const ALARM_SIGNAL_SKEW_MS: u64 = 1000;
pub const MAX_ALARM_SIGNAL_BYTES: usize = 256;

const _: () = assert!(ALARM_SIGNAL_TTL_MS == 35_000);
// Three missed heartbeats are tolerated before a reader expires the flash.
const _: () = assert!(ALARM_SIGNAL_REFRESH_MS * 3 < ALARM_SIGNAL_TTL_MS);

/// The file content (signal v2, spec §2b.3): `flash: true` means "the lights should flash
/// now", whatever the reader is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmSignal {
    /// Always `ALARM_SIGNAL_VERSION`.
    pub v: u32,
    /// The lights should flash.
    pub flash: bool,
    /// Wall clock of the first fire of this flash, unix ms (`0` when idle); informational.
    pub since_unix_ms: u64,
    /// Wall clock of the writer's last heartbeat, unix ms (`0` when idle).
    pub refreshed_unix_ms: u64,
    /// Wall clock of the expiry, unix ms (`0` when idle).
    pub until_unix_ms: u64,
}

impl AlarmSignal {
    /// A flashing signal: `until = refreshed.saturating_add(ALARM_SIGNAL_TTL_MS)`.
    #[must_use]
    pub fn flashing(since_unix_ms: u64, refreshed_unix_ms: u64) -> Self {
        Self {
            v: ALARM_SIGNAL_VERSION,
            flash: true,
            since_unix_ms,
            refreshed_unix_ms,
            until_unix_ms: refreshed_unix_ms.saturating_add(ALARM_SIGNAL_TTL_MS),
        }
    }

    /// Not flashing, times `0`.
    #[must_use]
    pub fn idle() -> Self {
        Self {
            v: ALARM_SIGNAL_VERSION,
            flash: false,
            since_unix_ms: 0,
            refreshed_unix_ms: 0,
            until_unix_ms: 0,
        }
    }

    /// The reader rule (pure): `v == 2`, `flash`, and
    /// `refreshed - ALARM_SIGNAL_SKEW_MS <= now < min(until, refreshed + ALARM_SIGNAL_TTL_MS)`.
    /// The cap at `refreshed + ALARM_SIGNAL_TTL_MS` bounds a forged expiry and a frozen
    /// writer: a reader stops at most 35 s after the last heartbeat. `since` never matters.
    #[must_use]
    pub fn is_live(&self, now_unix_ms: u64) -> bool {
        self.v == ALARM_SIGNAL_VERSION
            && self.flash
            && self.refreshed_unix_ms.saturating_sub(ALARM_SIGNAL_SKEW_MS) <= now_unix_ms
            && now_unix_ms < self.until_unix_ms
            && now_unix_ms < self.refreshed_unix_ms.saturating_add(ALARM_SIGNAL_TTL_MS)
    }
}

/// Pure: parses at most `MAX_ALARM_SIGNAL_BYTES`; `None` on any error.
#[must_use]
pub fn parse_alarm_signal(bytes: &[u8]) -> Option<AlarmSignal> {
    if bytes.len() > MAX_ALARM_SIGNAL_BYTES {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

/// Writes `dir/ALARM_SIGNAL_FILE_NAME` with the same safety as `write_state` (directory owned
/// by `uid` and not group- or other-writable, re-checked on every write; temp file
/// `O_EXCL | O_NOFOLLOW` mode 0600; a rename over the path, which replaces a planted symlink
/// and never follows it; the temp file removed on error), without any fsync (runtime tmpfs).
///
/// # Errors
/// [`StateFileError::UnsafeDir`], [`StateFileError::Io`].
pub fn write_alarm_signal(
    dir: &Path,
    uid: u32,
    signal: &AlarmSignal,
) -> Result<(), StateFileError> {
    let bytes = serde_json::to_vec(signal).map_err(|_| StateFileError::Io)?;
    write_atomic_owned(
        dir,
        ALARM_SIGNAL_FILE_NAME,
        uid,
        &bytes,
        Durability::Volatile,
    )
}

/// Bounded read of `dir/ALARM_SIGNAL_FILE_NAME` (spec §3.6): `O_NOFOLLOW | O_NONBLOCK |
/// O_CLOEXEC`, a regular file owned by `uid` and not group- or other-writable, at most
/// [`MAX_ALARM_SIGNAL_BYTES`], then [`parse_alarm_signal`]. `None` on any error.
#[must_use]
pub fn read_alarm_signal(dir: &Path, uid: u32) -> Option<AlarmSignal> {
    // A missing file, a symbolic link (ELOOP) or a FIFO without a writer all read as None.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.join(ALARM_SIGNAL_FILE_NAME))
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return None;
    }
    let limit = u64::try_from(MAX_ALARM_SIGNAL_BYTES)
        .ok()?
        .saturating_add(1);
    let mut buf = Vec::with_capacity(MAX_ALARM_SIGNAL_BYTES.saturating_add(1));
    file.take(limit).read_to_end(&mut buf).ok()?;
    parse_alarm_signal(&buf)
}
