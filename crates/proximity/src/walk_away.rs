//! The walk-away lock timer (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock").
//!
//! Pure: the daemon feeds it the machine state and the adapter health at monotonic times and
//! locks the session when [`WalkAwayTimer::observe`] answers `true`. It only ever locks.
//!
//! - It starts disarmed; `Near` with a working adapter arms it, so a daemon started while the
//!   phone is away never locks on its own.
//! - `Away` with a working adapter starts the away clock; it fires once the clock reaches the
//!   delay, then disarms: never twice for one departure, re-armed only by the next `Near`.
//! - `Uncertain` and an unavailable adapter (Bluetooth off, missing or broken) never lock and
//!   restart the away clock (owner decision of 2026-12-12: Bluetooth off means "ignore").

use crate::gate::AdapterHealth;
use crate::machine::ProximityState;

/// Shortest accepted delay (s).
pub const MIN_WALK_AWAY_DELAY_S: u64 = 10;
/// Longest accepted delay (s).
pub const MAX_WALK_AWAY_DELAY_S: u64 = 600;
/// Default delay (s).
pub const DEFAULT_WALK_AWAY_DELAY_S: u64 = 30;

/// One-shot timer per departure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkAwayTimer {
    delay_ms: u64,
    armed: bool,
    away_since_ms: Option<u64>,
    now_ms: u64,
}

impl WalkAwayTimer {
    /// A disarmed timer; `None` when `delay_s` is outside
    /// `MIN_WALK_AWAY_DELAY_S..=MAX_WALK_AWAY_DELAY_S`.
    #[must_use]
    pub fn new(delay_s: u64) -> Option<Self> {
        if !(MIN_WALK_AWAY_DELAY_S..=MAX_WALK_AWAY_DELAY_S).contains(&delay_s) {
            return None;
        }
        Some(Self {
            delay_ms: delay_s.saturating_mul(1000),
            armed: false,
            away_since_ms: None,
            now_ms: 0,
        })
    }

    /// The delay in milliseconds.
    #[must_use]
    pub const fn delay_ms(&self) -> u64 {
        self.delay_ms
    }

    /// One observation at monotonic `now_ms` (a step back is clamped). `true` means "lock now",
    /// at most once per departure.
    pub fn observe(&mut self, now_ms: u64, state: ProximityState, health: AdapterHealth) -> bool {
        self.now_ms = self.now_ms.max(now_ms);
        let now = self.now_ms;
        let working = matches!(health, AdapterHealth::Working);
        match state {
            ProximityState::Near if working => {
                self.armed = true;
                self.away_since_ms = None;
                false
            }
            ProximityState::Away if working => {
                let since = *self.away_since_ms.get_or_insert(now);
                if self.armed && now.saturating_sub(since) >= self.delay_ms {
                    self.armed = false;
                    return true;
                }
                false
            }
            _ => {
                self.away_since_ms = None;
                false
            }
        }
    }
}
