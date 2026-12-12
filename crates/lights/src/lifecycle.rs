//! The main loop (spec §3.2): startup recovery, idle polling of the v2 alarm signal,
//! activation (snapshot, record before the first change, one driver per device),
//! deactivation (stop, join, restore in parallel, delete the record when all restored).
//!
//! Phase 2 (TDD Red) skeleton.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::driver::Clock;
use crate::overrides::Overrides;
use crate::sdk::transport::Endpoint;

/// Poll period of the signal file while idle and while flashing.
pub const SIGNAL_POLL_MS: u64 = 250;
/// Bound of each driver join.
pub const DRIVER_JOIN_MS: u64 = 1000;
/// Overall bound of a restore.
pub const RESTORE_DEADLINE_MS: u64 = 5000;
/// The fixed log text of a skipped device (followed by its index only).
pub const LOG_DEVICE_SKIPPED: &str = "light device skipped";
/// The fixed WARN text of a listener owned by another uid.
pub const WARN_SERVER_NOT_OWNED: &str = "openrgb server not owned by the expected user";

/// The log sink: fixed texts and device indexes only, never names, serials or locations.
pub trait Log: Send + Sync {
    /// A WARN line.
    fn warn(&self, text: &str);
    /// An INFO line.
    fn info(&self, text: &str);
}

/// Production log: one line per call on stderr (journald).
#[derive(Debug, Clone, Copy, Default)]
pub struct StderrLog;

impl Log for StderrLog {
    fn warn(&self, _text: &str) {}
    fn info(&self, _text: &str) {}
}

/// Everything the loop needs.
#[derive(Debug, Clone)]
pub struct Options {
    /// The server.
    pub endpoint: Endpoint,
    /// The uid every listener on the port must belong to.
    pub expected_server_uid: u32,
    /// Reduced motion.
    pub reduce_motion: bool,
    /// `$XDG_RUNTIME_DIR` (signal file and restore record).
    pub runtime_dir: PathBuf,
    /// The user (owner of the signal file, the record and the directory).
    pub uid: u32,
    /// The per-device overrides.
    pub overrides: Overrides,
}

/// Why an activation touched nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActivationError {
    /// The listener-owner check refused the server.
    #[error("openrgb server refused")]
    ServerRefused,
    /// Connect, negotiation or listing failed.
    #[error("openrgb server unavailable")]
    ServerUnavailable,
    /// The negotiated version is below 3.
    #[error("openrgb protocol version unsupported")]
    UnsupportedProtocol,
    /// The restore record could not be written: no device was touched.
    #[error("lights restore record not written")]
    RecordWrite,
}

/// A running flash.
#[derive(Debug)]
pub struct Activation {
    drivers: usize,
}

/// The result of a restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RestoreReport {
    /// Devices restored and verified by a re-read.
    pub restored: usize,
    /// Devices whose restore failed.
    pub failed: usize,
    /// The record was deleted (every device restored).
    pub record_deleted: bool,
}

impl Activation {
    /// The number of driver threads started.
    #[must_use]
    pub fn device_count(&self) -> usize {
        self.drivers
    }

    /// Stops and joins every driver (bounded), restores every snapshotted device (dropped
    /// ones included) in parallel within [`RESTORE_DEADLINE_MS`], and deletes the record when
    /// all restored.
    #[must_use]
    pub fn deactivate(self) -> RestoreReport {
        RestoreReport::default()
    }
}

/// Starts a flash: owner check, connect, negotiate, list, snapshot, write the record, spawn
/// one driver per usable device.
///
/// # Errors
/// [`ActivationError`].
pub fn activate(
    _options: &Options,
    _clock: Arc<dyn Clock>,
    _log: Arc<dyn Log>,
) -> Result<Activation, ActivationError> {
    Err(ActivationError::ServerUnavailable)
}

/// One startup recovery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    /// No record.
    NoRecord,
    /// Replayed (or nothing to change) and deleted.
    Restored,
    /// Kept for a later retry (failed restore, server down, other protocol).
    Kept,
    /// Older than `RESTORE_MAX_AGE_S`: deleted with a WARN.
    Dropped,
}

/// Replays the record once if it exists and may be replayed.
#[must_use]
pub fn recover_once(_options: &Options, _now_unix_ms: u64, _log: &dyn Log) -> RecoveryOutcome {
    RecoveryOutcome::Kept
}

/// The service loop until `stop`; returns the exit code (0 on a stop, 1 on an unrecoverable
/// error after the restore).
#[must_use]
pub fn run(
    _options: &Options,
    _clock: Arc<dyn Clock>,
    _stop: Arc<AtomicBool>,
    _log: Arc<dyn Log>,
) -> i32 {
    1
}

/// Registers SIGTERM and SIGINT to raise `stop` (`signal_hook::flag`).
///
/// # Errors
/// The registration error.
pub fn install_signal_flag(_stop: &Arc<AtomicBool>) -> std::io::Result<()> {
    Ok(())
}
