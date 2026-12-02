//! Subordinate UID ranges (`/etc/subuid`) for account-keyed admission (security review
//! 2026-11-10, DIPCC-01, GitHub #514).
//!
//! A member of group `soos` that owns a subordinate range can run processes under up to 65 536
//! additional kernel UIDs (user namespace + `newuidmap`, then `setresuid`). Those processes keep
//! the account's supplementary groups, so they reach `daemon.sock`, and `SO_PEERCRED` reports
//! each of them as a different UID. The daemon therefore treats every UID inside a subordinate
//! range as one shared "subordinate" account for admission and for the event quota
//! (`crate::limits::PeerAccount`).
//!
//! Only `/etc/subuid` is read; ranges served by NSS (`subid:` in `nsswitch.conf`) are not seen
//! (documented residual, ADR 2026-11-20).

use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use thiserror::Error;
use tracing::warn;

/// Default subordinate UID file.
pub const DEFAULT_SUBUID_PATH: &str = "/etc/subuid";

/// Maximum size of the subordinate UID file read into memory. Reaching it is an error.
pub const MAX_SUBUID_FILE_BYTES: u64 = 65_536;

/// Maximum number of ranges accepted from the subordinate UID file. More is an error.
pub const MAX_SUBORDINATE_RANGES: usize = 1024;

/// Age below which the dispatcher reuses the published ranges without examining the file
/// again (candid review of 2026-12-02: at most one `stat` per interval reaches the blocking
/// pool, whatever the connection rate).
pub const SUBUID_RECHECK_INTERVAL_MS: u64 = 1_000;

/// Bound of one examination on the blocking pool; past it the last published ranges apply.
pub const SUBUID_EXAMINE_TIMEOUT_MS: u64 = 250;

/// Error raised when the subordinate UID file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubordinateIdError {
    /// More than [`MAX_SUBORDINATE_RANGES`] ranges.
    #[error("too many subordinate ranges")]
    TooManyRanges,
    /// The file reached [`MAX_SUBUID_FILE_BYTES`].
    #[error("subordinate UID file exceeds its bounded size")]
    Oversized,
    /// The file could not be read.
    #[error("subordinate UID file unreadable: {0}")]
    Unreadable(String),
}

/// Parsed subordinate UID ranges, as half-open `[start, end)` intervals in `u64`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubordinateIdRanges {
    ranges: Vec<(u64, u64)>,
}

impl SubordinateIdRanges {
    /// The empty set (no subordinate UID).
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Parses `owner:start:count` lines. Blank and `#` lines, malformed lines and empty ranges
    /// are skipped, as the shadow tools do.
    ///
    /// # Errors
    /// [`SubordinateIdError::TooManyRanges`] above [`MAX_SUBORDINATE_RANGES`] ranges.
    pub fn parse(content: &str) -> Result<Self, SubordinateIdError> {
        let mut ranges = Vec::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut fields = trimmed.split(':');
            let (Some(owner), Some(start), Some(count), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if owner.is_empty() {
                continue;
            }
            let (Ok(start), Ok(count)) = (start.parse::<u32>(), count.parse::<u32>()) else {
                continue;
            };
            if count == 0 {
                continue;
            }
            if ranges.len() >= MAX_SUBORDINATE_RANGES {
                return Err(SubordinateIdError::TooManyRanges);
            }
            let start = u64::from(start);
            ranges.push((start, start.saturating_add(u64::from(count))));
        }
        Ok(Self { ranges })
    }

    /// Returns whether `uid` lies inside a range. UID 0 is never subordinate.
    #[must_use]
    pub fn contains(&self, uid: u32) -> bool {
        if uid == 0 {
            return false;
        }
        let uid = u64::from(uid);
        self.ranges
            .iter()
            .any(|&(start, end)| start <= uid && uid < end)
    }

    /// Number of ranges.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    /// Whether no range is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
}

/// Identity of one version of the file: device, inode, length and modification time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
}

#[derive(Debug, Default)]
struct SourceState {
    /// Stamp of the file version last examined (good or not), so that a bad version is
    /// reported once.
    stamp: Option<FileStamp>,
    /// Last good set.
    ranges: Arc<SubordinateIdRanges>,
}

/// Ranges last returned by [`SubordinateIdSource::current`] and when the file was examined.
/// Its mutex is never held across I/O.
#[derive(Debug, Default)]
struct Published {
    ranges: Arc<SubordinateIdRanges>,
    checked_at: Option<Instant>,
}

/// Cached reader of the subordinate UID file.
#[derive(Debug)]
pub struct SubordinateIdSource {
    path: Option<PathBuf>,
    state: Mutex<SourceState>,
    published: Mutex<Published>,
}

impl SubordinateIdSource {
    /// Reads `path` (normally [`DEFAULT_SUBUID_PATH`]).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            state: Mutex::new(SourceState::default()),
            published: Mutex::new(Published::default()),
        }
    }

    /// A source that never reports a subordinate UID.
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            path: None,
            state: Mutex::new(SourceState::default()),
            published: Mutex::new(Published::default()),
        }
    }

    /// Returns the current ranges: one `stat` per call, a bounded re-read only when the file
    /// changed. A missing file is the empty set; an unreadable, oversized or invalid file keeps
    /// the last good set and is reported once per change.
    ///
    /// Blocking (file system I/O): async callers run it on the blocking pool.
    pub fn current(&self) -> Arc<SubordinateIdRanges> {
        let ranges = self.examine();
        let mut published = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        published.ranges = Arc::clone(&ranges);
        published.checked_at = Some(Instant::now());
        ranges
    }

    /// The ranges last returned by [`Self::current`] (the empty set before the first call),
    /// without any I/O.
    #[must_use]
    pub fn cached(&self) -> Arc<SubordinateIdRanges> {
        let published = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&published.ranges)
    }

    /// The ranges last returned by [`Self::current`] when that call is younger than
    /// `max_age`, without any I/O; `None` when the file should be examined again.
    #[must_use]
    pub fn cached_if_fresh(&self, max_age: Duration) -> Option<Arc<SubordinateIdRanges>> {
        let published = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        published
            .checked_at
            .filter(|checked| checked.elapsed() < max_age)
            .map(|_| Arc::clone(&published.ranges))
    }

    fn examine(&self) -> Arc<SubordinateIdRanges> {
        let Some(path) = self.path.as_ref() else {
            return Arc::new(SubordinateIdRanges::empty());
        };
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                state.stamp = None;
                state.ranges = Arc::new(SubordinateIdRanges::empty());
                return Arc::clone(&state.ranges);
            }
            Err(err) => {
                if state.stamp.is_some() {
                    warn!(error = %err, "Subordinate UID file cannot be examined; keeping the last good ranges");
                    state.stamp = None;
                }
                return Arc::clone(&state.ranges);
            }
        };
        let stamp = FileStamp {
            dev: meta.dev(),
            ino: meta.ino(),
            len: meta.len(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
        };
        if state.stamp == Some(stamp) {
            return Arc::clone(&state.ranges);
        }
        state.stamp = Some(stamp);
        match read_ranges(path) {
            Ok(ranges) => state.ranges = Arc::new(ranges),
            Err(err) => {
                warn!(error = %err, "Subordinate UID file rejected; keeping the last good ranges");
            }
        }
        Arc::clone(&state.ranges)
    }
}

fn read_ranges(path: &PathBuf) -> Result<SubordinateIdRanges, SubordinateIdError> {
    let file =
        fs::File::open(path).map_err(|err| SubordinateIdError::Unreadable(err.to_string()))?;
    let mut content = String::new();
    let read = file
        .take(MAX_SUBUID_FILE_BYTES)
        .read_to_string(&mut content)
        .map_err(|err| SubordinateIdError::Unreadable(err.to_string()))?;
    if u64::try_from(read).map_or(true, |n| n >= MAX_SUBUID_FILE_BYTES) {
        return Err(SubordinateIdError::Oversized);
    }
    SubordinateIdRanges::parse(&content)
}
