//! Restore record on disk and crash recovery (spec section 8.5).
//!
//! The record names the sink by its `node.name` (never the volatile numeric id), is written
//! before the first mutation, and is replayed at startup after an unclean stop. All file I/O is
//! `std` only; the runtime directory must be the process owner's own, without group or other
//! access.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::sink::{
    AudioError, AudioSink, Level, SinkId, SinkSnapshot, MAX_CHANNELS, MAX_LEVEL_MILLI,
};

pub const RESTORE_FILE_NAME: &str = "soos-ring-restore.json";
pub const MAX_RESTORE_FILE_BYTES: u64 = 4096;
pub const RECOVERY_MAX_AGE_S: u64 = 3600;
pub const RESTORE_FUTURE_SKEW_S: u64 = 60;
pub const MAX_RESTORE_DIR_ENTRIES: usize = 4096;

/// Largest raw per-channel Pulse value kept (four times the nominal 65 536).
const MAX_PULSE_RAW: u32 = 262_144;
const RECORD_VERSION: u8 = 1;
const TEMP_PREFIX: &str = "soos-ring-restore.json.";
const TEMP_SUFFIX: &str = ".tmp";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    #[serde(rename = "pipewire")]
    PipeWire,
    #[serde(rename = "pulse")]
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LevelRepr {
    Uniform { milli: u32 },
    PerChannel(Vec<u32>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordRepr {
    version: u8,
    backend: Backend,
    sink_name: String,
    level: LevelRepr,
    muted: bool,
    saved_unix_s: u64,
}

impl RecordRepr {
    fn from_record(record: &RestoreRecord) -> Self {
        Self {
            version: RECORD_VERSION,
            backend: record.backend,
            sink_name: record.sink_name.as_str().to_string(),
            level: match &record.level {
                Level::Uniform { milli } => LevelRepr::Uniform { milli: *milli },
                Level::PerChannel(values) => LevelRepr::PerChannel(values.clone()),
            },
            muted: record.muted,
            saved_unix_s: record.saved_unix_s,
        }
    }

    /// Total validation of a decoded record (spec 8.5 and audit constraint 16).
    fn into_record(self) -> Option<RestoreRecord> {
        if self.version != RECORD_VERSION {
            return None;
        }
        let sink_name = SinkId::new(&self.sink_name).ok()?;
        let level = match self.level {
            LevelRepr::Uniform { milli } => Level::Uniform { milli },
            LevelRepr::PerChannel(values) => Level::PerChannel(values),
        };
        if !level_in_bounds(&level, self.backend) {
            return None;
        }
        Some(RestoreRecord {
            backend: self.backend,
            sink_name,
            level,
            muted: self.muted,
            saved_unix_s: self.saved_unix_s,
        })
    }
}

fn level_in_bounds(level: &Level, backend: Backend) -> bool {
    match level {
        Level::Uniform { milli } => *milli <= MAX_LEVEL_MILLI,
        Level::PerChannel(values) => {
            let bound = match backend {
                Backend::PipeWire => MAX_LEVEL_MILLI,
                Backend::Pulse => MAX_PULSE_RAW,
            };
            !values.is_empty() && values.len() <= MAX_CHANNELS && values.iter().all(|v| *v <= bound)
        }
    }
}

/// `soos-ring-restore.json.<digits>.<digits>.tmp`.
fn is_temp_name(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix(TEMP_PREFIX)
        .and_then(|rest| rest.strip_suffix(TEMP_SUFFIX))
    else {
        return false;
    };
    let mut parts = middle.split('.');
    let digits = |p: Option<&str>| {
        p.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    };
    digits(parts.next()) && digits(parts.next()) && parts.next().is_none()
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

    /// The directory must be a real directory owned by the expected uid without group or
    /// other access.
    fn check_dir(&self) -> Result<(), RestoreError> {
        let meta = fs::symlink_metadata(&self.dir).map_err(|_| RestoreError::BadDirectory)?;
        let own = meta.is_dir() && meta.uid() == self.expected_uid && meta.mode() & 0o077 == 0;
        if own {
            Ok(())
        } else {
            Err(RestoreError::BadDirectory)
        }
    }

    /// Temp file, 0600, fsync, rename over [`RESTORE_FILE_NAME`].
    pub fn persist(&self, record: &RestoreRecord) -> Result<(), RestoreError> {
        self.check_dir()?;
        if !level_in_bounds(&record.level, record.backend) {
            return Err(RestoreError::Io);
        }
        let bytes =
            serde_json::to_vec(&RecordRepr::from_record(record)).map_err(|_| RestoreError::Io)?;
        let serial = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = self.dir.join(format!(
            "{TEMP_PREFIX}{}.{serial}{TEMP_SUFFIX}",
            std::process::id()
        ));
        let result = write_temp(&temp, &bytes).and_then(|()| fs::rename(&temp, self.path()));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return Err(RestoreError::Io);
        }
        Ok(())
    }

    /// Reads and validates the file (regular, owner, mode, size, version, time window).
    /// `Ok(None)` when there is no file; a file that fails any rule is an `Err`.
    pub fn load(&self, now_unix_s: u64) -> Result<Option<RestoreRecord>, RestoreError> {
        self.check_dir()?;
        match fs::symlink_metadata(self.path()) {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return Err(RestoreError::Io),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(RestoreError::Io),
        }
        let record = self.read_record().ok_or(RestoreError::Io)?;
        let lower = now_unix_s.saturating_sub(RECOVERY_MAX_AGE_S);
        let upper = now_unix_s.saturating_add(RESTORE_FUTURE_SKEW_S);
        if record.saved_unix_s < lower || record.saved_unix_s > upper {
            return Err(RestoreError::Io);
        }
        Ok(Some(record))
    }

    /// Opens the file, decides on the handle's own metadata, reads at most the bound.
    fn read_record(&self) -> Option<RestoreRecord> {
        let file = File::open(self.path()).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file()
            || meta.uid() != self.expected_uid
            || meta.mode() & 0o077 != 0
            || meta.len() > MAX_RESTORE_FILE_BYTES
        {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_RESTORE_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .ok()?;
        if u64::try_from(bytes.len()).ok()? > MAX_RESTORE_FILE_BYTES {
            return None;
        }
        serde_json::from_slice::<RecordRepr>(&bytes)
            .ok()?
            .into_record()
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(self.path());
    }

    /// Deletes the orphan temp files of crashed predecessors: regular files of the expected
    /// uid with the exact temp name; nothing else is touched.
    fn remove_orphans(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten().take(MAX_RESTORE_DIR_ENTRIES) {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !is_temp_name(name) {
                continue;
            }
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_file() && meta.uid() == self.expected_uid {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    /// Startup recovery: orphan temp cleanup, validation, `resolve` then `restore`.
    pub fn recover(&self, sink: &mut dyn AudioSink, now_unix_s: u64) -> RecoverOutcome {
        if self.check_dir().is_err() {
            tracing::warn!("restore directory refused: previous audio level not restored");
            return RecoverOutcome::Discarded;
        }
        self.remove_orphans();
        match fs::symlink_metadata(self.path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return RecoverOutcome::NoFile,
            Err(_) => return RecoverOutcome::Discarded,
            Ok(meta) if !meta.is_file() => {
                // A symlink, socket or directory is never opened.
                if meta.is_dir() {
                    let _ = fs::remove_dir(self.path());
                } else {
                    self.clear();
                }
                return RecoverOutcome::Discarded;
            }
            Ok(_) => {}
        }
        let record = match self.load(now_unix_s) {
            Ok(Some(record)) => record,
            Ok(None) => return RecoverOutcome::NoFile,
            Err(_) => {
                self.clear();
                tracing::warn!("previous audio level not restored: record refused");
                return RecoverOutcome::Discarded;
            }
        };
        sink.prefer_backend(record.backend);
        let info = match sink.resolve(&record.sink_name) {
            Ok(info) => info,
            Err(AudioError::Gone | AudioError::BadOutput) => {
                self.clear();
                tracing::warn!("previous audio level not restored: output no longer present");
                return RecoverOutcome::Discarded;
            }
            Err(_) => {
                tracing::warn!("previous audio level not restored: audio server unavailable");
                return RecoverOutcome::KeptForRetry;
            }
        };
        let snapshot = SinkSnapshot {
            sink: info,
            level: record.level,
            muted: record.muted,
        };
        match sink.restore(&snapshot) {
            Ok(()) => {
                self.clear();
                tracing::info!("previous audio level restored after an unclean stop");
                RecoverOutcome::Restored
            }
            Err(_) => {
                tracing::warn!("previous audio level not restored: write failed");
                RecoverOutcome::KeptForRetry
            }
        }
    }
}

fn write_temp(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
