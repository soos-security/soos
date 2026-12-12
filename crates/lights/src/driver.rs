//! Device drivers and the strobe (spec §3.4): the per-device mode choice, the step schedule
//! from `soos_intruder::strobe::steps`, absolute deadlines from a shared origin, and the
//! server guard (one reconnect and retry, then the device is dropped).
//!
//! Phase 2 (TDD Red) skeleton.

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::sdk::codec::{Controller, Mode};
use crate::sdk::transport::Endpoint;

/// Granularity of the stop check while a driver holds a steady colour.
pub const STOP_POLL_MS: u64 = 100;

/// A per-device light pattern (the `lights.toml` values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// The strobe table `steps(reduced)`.
    Strobe,
    /// The 1 Hz table `steps(true)`.
    Pulse,
    /// Red until the end: one frame.
    Steady,
}

/// What a device offers, and how it is driven (spec §3.4 table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// A per-LED mode (Direct preferred), brightness at its maximum when the mode has one.
    PerLed {
        /// The mode index sent with `UPDATEMODE`.
        mode_index: usize,
        /// The mode record sent with `UPDATEMODE`.
        mode: Mode,
        /// The number of colours of each `UPDATELEDS` frame.
        led_count: usize,
    },
    /// A mode-specific colour mode (Static preferred): each step is an `UPDATEMODE`.
    ModeColor {
        /// The mode index.
        mode_index: usize,
        /// The mode record whose colours are set red or black.
        mode: Mode,
    },
    /// No mode qualifies by flags but LEDs exist: `SETCUSTOMMODE`, then one re-read.
    CustomMode,
    /// Neither, or 0 LEDs.
    Skip,
}

/// Chooses the plan of a device.
#[must_use]
pub fn choose_plan(_controller: &Controller) -> Plan {
    Plan::Skip
}

/// The plan after `SETCUSTOMMODE` and the re-read: the active mode if it qualifies, else
/// [`Plan::Skip`].
#[must_use]
pub fn plan_after_custom_mode(_controller: &Controller) -> Plan {
    Plan::CustomMode
}

/// The pattern a device runs: an override if any (a `strobe` override on a mode-colour
/// device is a `pulse`), else `strobe` for per-LED and `pulse` for mode-colour devices;
/// `None` for a skipped device.
#[must_use]
pub fn effective_pattern(_plan: &Plan, _override_pattern: Option<Pattern>) -> Option<Pattern> {
    None
}

/// The step table of a pattern: `Strobe` → `steps(reduced)`, `Pulse` → `steps(true)`,
/// `Steady` → empty (one red frame, nothing else).
#[must_use]
pub fn pattern_steps(_pattern: Pattern, _reduced: bool) -> &'static [(bool, u64)] {
    &[]
}

/// A step of the schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepPosition {
    /// Absolute step number since the origin (period × steps + step).
    pub index: u64,
    /// Red (`true`) or black.
    pub on: bool,
    /// When the step ends, on the clock's scale.
    pub ends_at_ms: u64,
}

/// Pure: the step that contains `now_ms` for a table starting at `origin_ms`. A time before
/// the origin is step 0.
#[must_use]
pub fn step_position(_steps: &[(bool, u64)], _origin_ms: u64, _now_ms: u64) -> StepPosition {
    StepPosition {
        index: u64::MAX,
        on: false,
        ends_at_ms: 0,
    }
}

/// The monotonic clock of the drivers (injected in tests).
pub trait Clock: Send + Sync {
    /// Milliseconds on a monotonic scale.
    fn now_ms(&self) -> u64;
    /// Sleeps until `deadline_ms` on the same scale (returns at once when it has passed).
    fn sleep_until_ms(&self, deadline_ms: u64);
}

/// The production clock: milliseconds since its creation.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// A clock whose zero is now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        let _ = self.origin;
        0
    }

    fn sleep_until_ms(&self, _deadline_ms: u64) {}
}

/// One driver's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverSpec {
    /// The server.
    pub endpoint: Endpoint,
    /// The device index on the server.
    pub device_index: u32,
    /// The negotiated protocol version of the activation.
    pub protocol: u32,
    /// The plan of the device ([`Plan::PerLed`] or [`Plan::ModeColor`]).
    pub plan: Plan,
    /// The pattern ([`effective_pattern`]).
    pub pattern: Pattern,
    /// Reduced motion (`steps(true)` for the strobe).
    pub reduced: bool,
    /// The shared burst origin, on the clock's scale.
    pub origin_ms: u64,
}

/// How a driver ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverOutcome {
    /// The stop flag was raised.
    Stopped,
    /// A second server error after one reconnect: dropped for this activation.
    Dropped,
}

/// Runs one device until `stop`: its own connection (connect, negotiate), `UPDATEMODE` to the
/// plan's mode, then one frame per step at absolute deadlines from `origin_ms`; a late wake
/// skips to the current step (no catch-up burst).
#[must_use]
pub fn run_driver(_spec: &DriverSpec, _clock: &dyn Clock, _stop: &AtomicBool) -> DriverOutcome {
    DriverOutcome::Dropped
}
