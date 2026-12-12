//! `Near` / `Uncertain` / `Away` state machine driven by time-stamped RSSI samples, the absence
//! of samples and adapter failures.
//!
//! Times are caller-supplied monotonic milliseconds; a time earlier than one already seen is
//! clamped to it, so a clock step back never shortens a dwell or the absence timeout.

use std::fmt;

use crate::config::{ConfigError, ProximityConfig};
use crate::filter::RssiFilter;

/// Proximity of the paired device. Only `Near` may ever satisfy a proximity gate; `Uncertain`
/// and `Away` both mean "not near" for a gate (fail closed, ADR 2026-12-12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProximityState {
    /// A strong signal held for the near dwell time.
    Near,
    /// No conclusion: start-up, signal inside the hysteresis band, or adapter unavailable.
    Uncertain,
    /// A weak signal held for the away dwell time, or no sample for the absence timeout.
    Away,
}

impl ProximityState {
    /// Stable lowercase name for status output (`near`, `uncertain`, `away`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Near => "near",
            Self::Uncertain => "uncertain",
            Self::Away => "away",
        }
    }
}

/// Why a transition happened. Loggable: it carries no RSSI value, address or key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionCause {
    /// The median stayed at or above the near threshold for the near dwell time.
    StrongSignal,
    /// The median stayed at or below the away threshold for the away dwell time.
    WeakSignal,
    /// No valid sample for the absence timeout while the adapter was available.
    NoSamples,
    /// The adapter failed or missed its deadline.
    AdapterUnavailable,
}

/// One state change, reported once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    /// State before.
    pub from: ProximityState,
    /// State after.
    pub to: ProximityState,
    /// Monotonic time of the change (ms).
    pub at_ms: u64,
    /// Reason.
    pub cause: TransitionCause,
}

/// The proximity state machine of one paired device. `Debug` shows the state only.
#[derive(Clone)]
pub struct ProximityMachine {
    config: ProximityConfig,
    filter: RssiFilter,
    state: ProximityState,
    adapter_available: bool,
    now_ms: u64,
    last_evidence_ms: u64,
    near_since_ms: Option<u64>,
    away_since_ms: Option<u64>,
}

impl ProximityMachine {
    /// A machine in `Uncertain`; the absence timeout counts from `now_ms`.
    pub fn new(config: ProximityConfig, now_ms: u64) -> Result<Self, ConfigError> {
        config.validate()?;
        Ok(Self {
            filter: RssiFilter::new(config.window)?,
            config,
            state: ProximityState::Uncertain,
            adapter_available: true,
            now_ms,
            last_evidence_ms: now_ms,
            near_since_ms: None,
            away_since_ms: None,
        })
    }

    /// Current state.
    #[must_use]
    pub const fn state(&self) -> ProximityState {
        self.state
    }

    /// `true` only in `Near`.
    #[must_use]
    pub const fn is_near(&self) -> bool {
        matches!(self.state, ProximityState::Near)
    }

    /// Validated configuration.
    #[must_use]
    pub const fn config(&self) -> &ProximityConfig {
        &self.config
    }

    /// One RSSI sample of the paired device. An invalid sample is not evidence of presence and
    /// only advances time. A sample proves the adapter is available again.
    pub fn observe(&mut self, now_ms: u64, rssi_dbm: i16) -> Option<Transition> {
        let now = self.advance(now_ms);
        let timed_out = self.check_timeout(now);
        let Some(median) = self.filter.push(rssi_dbm) else {
            return timed_out;
        };
        self.adapter_available = true;
        self.last_evidence_ms = now;
        let next = if median >= self.config.near_dbm {
            self.away_since_ms = None;
            self.dwell_towards(now, ProximityState::Near, TransitionCause::StrongSignal)
        } else if median <= self.config.away_dbm {
            self.near_since_ms = None;
            self.dwell_towards(now, ProximityState::Away, TransitionCause::WeakSignal)
        } else {
            self.near_since_ms = None;
            self.away_since_ms = None;
            None
        };
        timed_out.or(next)
    }

    /// Advances time without a sample: gives `Away` once no valid sample arrived for the
    /// absence timeout while the adapter was available.
    pub fn tick(&mut self, now_ms: u64) -> Option<Transition> {
        let now = self.advance(now_ms);
        self.check_timeout(now)
    }

    /// The adapter failed (BlueZ call past its deadline, Bluetooth off, adapter missing):
    /// `Uncertain` at once, evidence dropped, and no `Away` from silence until it recovers.
    pub fn adapter_unavailable(&mut self, now_ms: u64) -> Option<Transition> {
        let now = self.advance(now_ms);
        self.adapter_available = false;
        self.reset_evidence();
        self.enter(
            now,
            ProximityState::Uncertain,
            TransitionCause::AdapterUnavailable,
        )
    }

    /// The adapter answers again: the absence timeout restarts from `now_ms`.
    pub fn adapter_ready(&mut self, now_ms: u64) {
        let now = self.advance(now_ms);
        if !self.adapter_available {
            self.adapter_available = true;
            self.last_evidence_ms = now;
        }
    }

    fn advance(&mut self, now_ms: u64) -> u64 {
        self.now_ms = self.now_ms.max(now_ms);
        self.now_ms
    }

    fn reset_evidence(&mut self) {
        self.filter.clear();
        self.near_since_ms = None;
        self.away_since_ms = None;
    }

    fn check_timeout(&mut self, now: u64) -> Option<Transition> {
        if !self.adapter_available {
            return None;
        }
        if now.saturating_sub(self.last_evidence_ms) < self.config.sample_timeout_ms {
            return None;
        }
        self.reset_evidence();
        self.enter(now, ProximityState::Away, TransitionCause::NoSamples)
    }

    fn dwell_towards(
        &mut self,
        now: u64,
        target: ProximityState,
        cause: TransitionCause,
    ) -> Option<Transition> {
        if self.state == target {
            return None;
        }
        let (since, dwell) = match target {
            ProximityState::Near => (&mut self.near_since_ms, self.config.near_dwell_ms),
            _ => (&mut self.away_since_ms, self.config.away_dwell_ms),
        };
        let start = *since.get_or_insert(now);
        if now.saturating_sub(start) < dwell {
            return None;
        }
        *since = None;
        self.enter(now, target, cause)
    }

    fn enter(
        &mut self,
        now: u64,
        target: ProximityState,
        cause: TransitionCause,
    ) -> Option<Transition> {
        if self.state == target {
            return None;
        }
        let from = self.state;
        self.state = target;
        Some(Transition {
            from,
            to: target,
            at_ms: now,
            cause,
        })
    }
}

impl fmt::Debug for ProximityMachine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProximityMachine")
            .field("state", &self.state)
            .field("adapter_available", &self.adapter_available)
            .finish_non_exhaustive()
    }
}
