//! Restore record on disk and crash recovery (spec section 8.5). Red stub: nothing persists.

use std::path::PathBuf;

use crate::sink::{AudioSink, Level, SinkId};

pub const RESTORE_FILE_NAME: &str = "soos-ring-restore.json";
pub const MAX_RESTORE_FILE_BYTES: u64 = 4096;
pub const RECOVERY_MAX_AGE_S: u64 = 3600;
pub const RESTORE_FUTURE_SKEW_S: u64 = 60;
pub const MAX_RESTORE_DIR_ENTRIES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    PipeWire,
    Pulse,
}

/// The persisted record: backend, sink NAME (never the numeric id), level, mute, wall time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreRecord {
    pub backend: Backend,
    pub sink_name: SinkId,
    pub level: Level,
    pub muted: bool,
    pub saved_unix_s: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RestoreError {
    #[error("restore directory refused")]
    BadDirectory,
    #[error("restore file i/o failed")]
    Io,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoverOutcome {
    /// No restore file.
    NoFile,
    /// The previous level was written back and the file deleted.
    Restored,
    /// The file was refused or stale; nothing was written and the file is gone.
    Discarded,
    /// The write failed; the file is kept so the next start answers `RestorePending`.
    KeptForRetry,
}

#[derive(Debug, Clone)]
pub struct RestoreFile {
    dir: PathBuf,
    expected_uid: u32,
}

impl RestoreFile {
    #[must_use]
    pub fn in_dir(dir: PathBuf, expected_uid: u32) -> Self {
        Self { dir, expected_uid }
    }

    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join(RESTORE_FILE_NAME)
    }

    #[must_use]
    pub fn expected_uid(&self) -> u32 {
        self.expected_uid
    }

    /// Temp file, 0600, fsync, rename over [`RESTORE_FILE_NAME`].
    pub fn persist(&self, _record: &RestoreRecord) -> Result<(), RestoreError> {
        Err(RestoreError::Io)
    }

    /// Reads and validates the file (regular, owner, mode, size, version, time window).
    pub fn load(&self, _now_unix_s: u64) -> Result<Option<RestoreRecord>, RestoreError> {
        Ok(None)
    }

    pub fn clear(&self) {}

    /// Startup recovery: orphan temp cleanup, validation, `resolve` then `restore`.
    pub fn recover(&self, _sink: &mut dyn AudioSink, _now_unix_s: u64) -> RecoverOutcome {
        RecoverOutcome::NoFile
    }
}
