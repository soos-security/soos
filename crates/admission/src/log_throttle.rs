//! Bounded logging of client-attributable connection rejections (security review 2026-11-10,
//! DRUN-03, GitHub #521).
//!
//! journald drops every further message of a service once it logged more than
//! `RateLimitBurst` (10 000) lines within `RateLimitIntervalSec` (30 s), per service. Without a
//! bound, any process able to connect to `daemon.sock` could write two `warn` lines per trivial
//! connection and so hide the daemon's own security lines (verdicts, spoof detections, evidence,
//! presence unlocks) for the rest of each window. Every rejection line that a client can cause
//! goes through one [`LogThrottle`]: at most `burst` lines per window, the number of dropped
//! lines reported on the next emitted one. Security outcome lines never use it.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Default window of the connection-rejection log throttle, in milliseconds.
pub const REJECTION_LOG_WINDOW_MS: u64 = 10_000;

/// Default number of connection-rejection lines emitted per window.
pub const REJECTION_LOG_BURST: u32 = 5;

/// Decision of [`LogThrottle::permit_at`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogPermit {
    /// Emit the line; `suppressed` lines were dropped since the last emitted one.
    Emit {
        /// Lines dropped since the last emitted line.
        suppressed: u64,
    },
    /// Drop the line (it is counted).
    Suppress,
}

#[derive(Debug, Default)]
struct ThrottleState {
    window_start: Option<Instant>,
    emitted: u32,
    suppressed: u64,
}

/// Fixed-window line budget shared by every connection handler of one dispatcher.
#[derive(Debug)]
pub struct LogThrottle {
    window: Duration,
    burst: u32,
    state: Mutex<ThrottleState>,
}

impl Default for LogThrottle {
    fn default() -> Self {
        Self::new(
            Duration::from_millis(REJECTION_LOG_WINDOW_MS),
            REJECTION_LOG_BURST,
        )
    }
}

impl LogThrottle {
    /// At most `burst` lines per `window`. A `burst` of zero never emits.
    #[must_use]
    pub fn new(window: Duration, burst: u32) -> Self {
        Self {
            window,
            burst,
            state: Mutex::new(ThrottleState::default()),
        }
    }

    /// Decides at `Instant::now()`.
    pub fn permit(&self) -> LogPermit {
        self.permit_at(Instant::now())
    }

    /// Decides whether a line observed at `now` is emitted.
    pub fn permit_at(&self, now: Instant) -> LogPermit {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let expired = state
            .window_start
            .is_none_or(|start| now.saturating_duration_since(start) >= self.window);
        if expired {
            state.window_start = Some(now);
            state.emitted = 0;
        }
        if state.emitted >= self.burst {
            state.suppressed = state.suppressed.saturating_add(1);
            return LogPermit::Suppress;
        }
        state.emitted = state.emitted.saturating_add(1);
        let suppressed = std::mem::take(&mut state.suppressed);
        LogPermit::Emit { suppressed }
    }
}
