//! Intruder alarm of soos (GitHub #743, architect spec `AI/architect_spec_intruder_alarm.md`
//! Part 1b): the pure state machine ([`machine`]), the [`Threshold`], the armed-state file
//! codec ([`state_file`]) and the strobe timing seam of the later light adapters ([`strobe`]).
//!
//! No Tokio, no soos crate, no I/O outside [`state_file`]. Consumers: `soos-remote` (the
//! engine), `soos-gui` (the arm switch), `soos-lights` (the room lights) and `soos-lockstatus`
//! (the lock-screen adapters' alarm reader).

#![forbid(unsafe_code)]

pub mod alarm_signal;
pub mod machine;
pub mod state_file;
pub mod strobe;
pub mod threshold_file;

pub use machine::{
    Action, FailureOutcome, IgnoreReason, Input, IntruderMachine, LockObservation, Phase, Step,
    StopCause,
};
pub use state_file::{
    read_state, stamp, state_path_next_to, write_state, ArmSource, ArmedState, FileStamp,
    StateFileError,
};
pub use strobe::strobe_on;
pub use threshold_file::{
    effective_threshold, read_threshold, threshold_path_next_to, write_threshold,
    EffectiveThreshold, ThresholdSource, ThresholdState,
};

/// Smallest accepted threshold.
pub const MIN_THRESHOLD: u8 = 1;
/// Threshold when `intruder_alarm_threshold` is absent (D4).
pub const DEFAULT_THRESHOLD: u8 = 3;
/// Largest accepted threshold (Q6).
pub const MAX_THRESHOLD: u8 = 10;
/// Ring volume of the alarm (D4), independent of the find-my-PC default.
pub const ALARM_VOLUME_PERCENT: u8 = 100;
/// Ring duration of the alarm (D1).
pub const ALARM_DURATION_S: u16 = 30;
/// A partial count expires after this long without a new lock-screen failure (Q1, monotonic).
pub const PARTIAL_COUNT_EXPIRY_MS: u64 = 600_000;
/// The armed-state file, next to `remote.toml`.
pub const STATE_FILE_NAME: &str = "remote-intruder-alarm.json";
/// The only accepted `v` of the state file.
pub const STATE_FILE_VERSION: u32 = 1;
/// Largest accepted state file.
pub const MAX_STATE_FILE_BYTES: u64 = 256;
/// The phone-set threshold file, next to `remote.toml` (GitHub #839).
pub const THRESHOLD_FILE_NAME: &str = "remote-intruder-threshold.json";
/// The only accepted `v` of the threshold file (Phase 2 stub: wrong value until Phase 4).
pub const THRESHOLD_FILE_VERSION: u32 = 0;
/// Largest accepted threshold file (Phase 2 stub: wrong value until Phase 4).
pub const MAX_THRESHOLD_FILE_BYTES: u64 = 0;
/// Strobe: one flash is on this long.
pub const STROBE_FLASH_ON_MS: u64 = 60;
/// Strobe: then off this long.
pub const STROBE_FLASH_OFF_MS: u64 = 60;
/// Strobe: flashes per burst.
pub const STROBE_FLASHES_PER_BURST: u64 = 3;
/// Strobe: pause after a burst.
pub const STROBE_BURST_PAUSE_MS: u64 = 400;
/// Strobe period: `3 * (60 + 60) + 400` ms.
pub const STROBE_PERIOD_MS: u64 = 760;

const _: () = assert!(
    STROBE_PERIOD_MS
        == STROBE_FLASHES_PER_BURST * (STROBE_FLASH_ON_MS + STROBE_FLASH_OFF_MS)
            + STROBE_BURST_PAUSE_MS
);
const _: () = assert!(MIN_THRESHOLD <= DEFAULT_THRESHOLD && DEFAULT_THRESHOLD <= MAX_THRESHOLD);

/// The number of lock-screen failures that fires the alarm, `MIN_THRESHOLD..=MAX_THRESHOLD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Threshold(u8);

/// A threshold outside `MIN_THRESHOLD..=MAX_THRESHOLD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ThresholdError {
    /// Outside `1..=10`.
    #[error("intruder alarm threshold out of range (1..=10)")]
    OutOfRange,
}

impl Threshold {
    /// A checked threshold.
    ///
    /// # Errors
    /// [`ThresholdError::OutOfRange`] outside `MIN_THRESHOLD..=MAX_THRESHOLD`.
    pub fn new(value: u64) -> Result<Self, ThresholdError> {
        u8::try_from(value)
            .ok()
            .filter(|v| (MIN_THRESHOLD..=MAX_THRESHOLD).contains(v))
            .map(Self)
            .ok_or(ThresholdError::OutOfRange)
    }

    /// [`DEFAULT_THRESHOLD`].
    #[must_use]
    pub fn default_threshold() -> Self {
        Self(DEFAULT_THRESHOLD)
    }

    /// The value.
    #[must_use]
    pub fn get(self) -> u8 {
        self.0
    }
}

impl Default for Threshold {
    fn default() -> Self {
        Self::default_threshold()
    }
}
