//! The phone-set threshold file `remote-intruder-threshold.json` next to `remote.toml`
//! (GitHub #839, architect spec `AI/architect_spec_intruder_threshold_phone.md` §3.2).
//!
//! Phase 2 (TDD red) stub: the types are final, every function returns a wrong value until
//! the developer phase implements the spec.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state_file::{ArmSource, StateFileError};
use crate::Threshold;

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
    _path: &Path,
    _uid: u32,
) -> Result<Option<(ThresholdState, Threshold)>, StateFileError> {
    Err(StateFileError::Io)
}

/// Atomic 0600 write.
///
/// # Errors
/// [`StateFileError::UnsafeDir`], [`StateFileError::NotRegular`], [`StateFileError::Io`].
pub fn write_threshold(
    _path: &Path,
    _uid: u32,
    _threshold: Threshold,
    _by: ArmSource,
    _now_unix_ms: u64,
) -> Result<(), StateFileError> {
    Err(StateFileError::Io)
}

/// `<dir of remote_toml>/THRESHOLD_FILE_NAME`; `None` when `remote_toml` has no parent.
#[must_use]
pub fn threshold_path_next_to(_remote_toml: &Path) -> Option<PathBuf> {
    None
}

/// The precedence rule of D-1 (pure, total).
#[must_use]
pub fn effective_threshold(
    _config: Threshold,
    _file: Result<Option<Threshold>, StateFileError>,
) -> EffectiveThreshold {
    EffectiveThreshold {
        threshold: Threshold::default_threshold(),
        source: ThresholdSource::Phone,
        file_unreadable: true,
    }
}
