//! Find-my-PC ring routes, gate and watcher of `soos-remote` (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` sections 6 to 8). Red stub: the gate refuses nothing.

use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

use crate::RING_SESSION_CHECK_MS;

/// Wiring of the ring in `ServerState::with_ring`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingSettings {
    /// Interval of the unlock-edge watcher (default [`RING_SESSION_CHECK_MS`]).
    pub watch_interval: Duration,
}

impl Default for RingSettings {
    fn default() -> Self {
        Self {
            watch_interval: Duration::from_millis(RING_SESSION_CHECK_MS),
        }
    }
}

/// Why the gate refuses a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateRefusal {
    /// Within `RING_COOLDOWN_MS` of the previous end; seconds to wait, rounded up.
    Cooldown { retry_after_s: u64 },
    /// `MAX_RINGS_PER_HOUR` starts inside the sliding hour.
    HourlyCap,
}

/// Cooldown and hourly cap (spec section 7); explicit times, never a wall clock.
#[derive(Debug, Default)]
pub struct RingGate {
    _starts: Mutex<Vec<Instant>>,
}

impl RingGate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Refuses a start inside the cooldown of `since_last_end` or over the hourly cap. Never
    /// records anything: a refusal burns no budget.
    pub fn check(
        &self,
        _now: Instant,
        _since_last_end: Option<Duration>,
    ) -> Result<(), GateRefusal> {
        Ok(())
    }

    /// Counts one accepted start (only `Ok(RingStarted)` calls this).
    pub fn record_start(&self, _now: Instant) {}
}
