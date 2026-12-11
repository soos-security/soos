//! The runtime alarm signal file `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (GitHub #743,
//! architect spec `AI/architect_spec_intruder_alarm.md` §2.2): `soos-remote` writes it while
//! the intruder alarm rings, and a lock screen reads it to draw the red vignette.
//!
//! The file carries wall-clock times (QML has no monotonic clock) and an explicit expiry, so
//! every reader applies one rule ([`AlarmSignal::is_live`]). Std fs only.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state_file::{write_atomic_owned, Durability, StateFileError};
use crate::ALARM_DURATION_S;

// The constant lines below keep exactly these shapes: `tests/invariants` reads them as text.
pub const ALARM_SIGNAL_FILE_NAME: &str = "soos-intruder-alarm.json";
pub const ALARM_SIGNAL_VERSION: u32 = 1;
pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // 35_000
pub const ALARM_SIGNAL_SKEW_MS: u64 = 1000;
pub const MAX_ALARM_SIGNAL_BYTES: usize = 256;

const _: () = assert!(ALARM_SIGNAL_TTL_MS == 35_000);

/// The file content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmSignal {
    /// Always `ALARM_SIGNAL_VERSION`.
    pub v: u32,
    /// The intruder alarm rings.
    pub ringing: bool,
    /// Wall clock of the start, unix ms (`0` when not ringing).
    pub started_unix_ms: u64,
    /// Wall clock of the expiry, unix ms (`0` when not ringing).
    pub until_unix_ms: u64,
}

impl AlarmSignal {
    /// A ringing signal: `until = started.saturating_add(ALARM_SIGNAL_TTL_MS)`.
    #[must_use]
    pub fn ringing(started_unix_ms: u64) -> Self {
        Self {
            v: ALARM_SIGNAL_VERSION,
            ringing: true,
            started_unix_ms,
            until_unix_ms: started_unix_ms.saturating_add(ALARM_SIGNAL_TTL_MS),
        }
    }

    /// Not ringing, times `0`.
    #[must_use]
    pub fn idle() -> Self {
        Self {
            v: ALARM_SIGNAL_VERSION,
            ringing: false,
            started_unix_ms: 0,
            until_unix_ms: 0,
        }
    }

    /// The reader rule (pure): `v == 1`, `ringing`, and
    /// `started - ALARM_SIGNAL_SKEW_MS <= now < min(until, started + ALARM_SIGNAL_TTL_MS)`.
    /// The cap at `started + ALARM_SIGNAL_TTL_MS` bounds a forged expiry (auditor constraint
    /// C17): a same-uid forged file shows for at most 35 s per write.
    #[must_use]
    pub fn is_live(&self, now_unix_ms: u64) -> bool {
        self.v == ALARM_SIGNAL_VERSION
            && self.ringing
            && self.started_unix_ms.saturating_sub(ALARM_SIGNAL_SKEW_MS) <= now_unix_ms
            && now_unix_ms < self.until_unix_ms
            && now_unix_ms < self.started_unix_ms.saturating_add(ALARM_SIGNAL_TTL_MS)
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
