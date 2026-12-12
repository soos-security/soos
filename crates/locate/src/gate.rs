//! The request gate: at most one fix in flight, and at most one start per
//! [`LOCATE_MIN_INTERVAL_MS`](crate::LOCATE_MIN_INTERVAL_MS).
//!
//! [`LocateGate::begin`] returns an [`InFlight`] guard that ends the fix when it is dropped, so a
//! request whose task is cancelled (a closed connection, a shutdown) never leaves the gate busy.
//! The instants are `tokio::time::Instant`, so the paused test clock drives the interval.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::LOCATE_MIN_INTERVAL_MS;

/// Why a fix may not start now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GateRefusal {
    /// A fix is already in flight.
    #[error("a location request is already running")]
    Busy,
    /// The previous fix started less than the minimum interval ago.
    #[error("location requested too soon")]
    TooSoon,
}

impl GateRefusal {
    /// The HTTP status of the refusal.
    #[must_use]
    pub fn status(self) -> u16 {
        match self {
            Self::Busy => 409,
            Self::TooSoon => 429,
        }
    }

    /// The fixed `result` word of the refusal.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Busy => "locate_busy",
            Self::TooSoon => "rate_limited",
        }
    }
}

#[derive(Debug, Default)]
struct GateState {
    in_flight: bool,
    last_start: Option<Instant>,
}

/// The shared gate of one server.
#[derive(Debug)]
pub struct LocateGate {
    state: Mutex<GateState>,
    min_interval: Duration,
}

impl Default for LocateGate {
    fn default() -> Self {
        Self::new()
    }
}

impl LocateGate {
    /// A gate with the production interval [`LOCATE_MIN_INTERVAL_MS`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(GateState::default()),
            min_interval: Duration::from_millis(LOCATE_MIN_INTERVAL_MS),
        }
    }

    fn verdict(state: &GateState, now: Instant, min_interval: Duration) -> Result<(), GateRefusal> {
        if state.in_flight {
            return Err(GateRefusal::Busy);
        }
        match state.last_start {
            Some(last) if now.saturating_duration_since(last) < min_interval => {
                Err(GateRefusal::TooSoon)
            }
            _ => Ok(()),
        }
    }

    /// Whether a fix could start at `now`; records nothing (the pre-check before the passkey).
    ///
    /// # Errors
    ///
    /// [`GateRefusal`].
    pub fn check(&self, now: Instant) -> Result<(), GateRefusal> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        Self::verdict(&state, now, self.min_interval)
    }

    /// Starts a fix at `now`: the same verdict as [`Self::check`], then the gate is busy until
    /// the returned guard is dropped.
    ///
    /// # Errors
    ///
    /// [`GateRefusal`].
    pub fn begin(self: &Arc<Self>, now: Instant) -> Result<InFlight, GateRefusal> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        Self::verdict(&state, now, self.min_interval)?;
        state.in_flight = true;
        state.last_start = Some(now);
        Ok(InFlight(Arc::clone(self)))
    }
}

/// A fix in flight; dropping it frees the gate.
#[derive(Debug)]
pub struct InFlight(Arc<LocateGate>);

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.in_flight = false;
    }
}
