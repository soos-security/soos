//! Drives the pure proximity state machine from the BlueZ seam, with a deadline on every call.

use std::future::Future;
use std::time::Duration;

use soos_proximity::{
    AdapterHealth, ConfigError, PairedDevice, ProximityConfig, ProximityMachine, ProximityState,
    Transition,
};

use super::adapter::{BluezAdapter, BluezError};
use super::{BLUEZ_CALL_TIMEOUT_MS, MIN_BLUEZ_CALL_TIMEOUT_MS};

/// One paired device followed through a [`BluezAdapter`]. Driven by [`super::ProximityRunner`]
/// when the gate or the walk-away lock is enabled (ADR 2026-12-12 "Proximity Gate and Walk-Away
/// Lock").
pub struct ProximityMonitor<A> {
    adapter: A,
    device: PairedDevice,
    machine: ProximityMachine,
    call_deadline: Duration,
    discovering: bool,
    health: AdapterHealth,
    failures: u32,
}

/// Consecutive failed polls before the adapter counts as off, missing or broken (candid review
/// of #683, MINOR 2): one transient BlueZ error never ignores the gate; until then the health
/// reads `Unknown`, which the gate treats as working, so `Uncertain` refuses.
pub const UNAVAILABLE_AFTER_FAILURES: u32 = 3;

/// The adapter health a [`BluezError`] means: `PoweredOff` is `Off`, `AdapterMissing` is
/// `Missing`, and every other failure (bus unavailable, timeout, malformed reply, BlueZ error) is
/// `Broken`. All three ignore the gate (owner decision of 2026-12-12).
#[must_use]
pub const fn health_of(error: BluezError) -> AdapterHealth {
    match error {
        BluezError::PoweredOff => AdapterHealth::Off,
        BluezError::AdapterMissing => AdapterHealth::Missing,
        BluezError::BusUnavailable
        | BluezError::Timeout
        | BluezError::Malformed
        | BluezError::Call => AdapterHealth::Broken,
    }
}

/// Runs `call` under `deadline`; expiry is [`BluezError::Timeout`].
async fn bounded<T>(
    deadline: Duration,
    call: impl Future<Output = Result<T, BluezError>>,
) -> Result<T, BluezError> {
    tokio::time::timeout(deadline, call)
        .await
        .unwrap_or(Err(BluezError::Timeout))
}

impl<A: BluezAdapter> ProximityMonitor<A> {
    /// A monitor in `Uncertain`; performs no BlueZ call. `call_deadline` is clamped into
    /// [`MIN_BLUEZ_CALL_TIMEOUT_MS`]`..=`[`BLUEZ_CALL_TIMEOUT_MS`].
    pub fn new(
        adapter: A,
        device: PairedDevice,
        config: ProximityConfig,
        call_deadline: Duration,
        now_ms: u64,
    ) -> Result<Self, ConfigError> {
        let call_deadline = call_deadline.clamp(
            Duration::from_millis(MIN_BLUEZ_CALL_TIMEOUT_MS),
            Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS),
        );
        Ok(Self {
            adapter,
            device,
            machine: ProximityMachine::new(config, now_ms)?,
            call_deadline,
            discovering: false,
            health: AdapterHealth::Unknown,
            failures: 0,
        })
    }

    /// Current state. Only `Near` may ever satisfy a gate.
    #[must_use]
    pub const fn state(&self) -> ProximityState {
        self.machine.state()
    }

    /// Adapter health after the last poll: `Unknown` before the first answer and while fewer
    /// than [`UNAVAILABLE_AFTER_FAILURES`] polls in a row failed.
    #[must_use]
    pub const fn health(&self) -> AdapterHealth {
        self.health
    }

    /// The effective per-call deadline.
    #[must_use]
    pub const fn call_deadline(&self) -> Duration {
        self.call_deadline
    }

    /// One monitoring step at monotonic `now_ms`: (re)connects and starts discovery when
    /// needed, then reads the RSSI. Every call is bounded by [`Self::call_deadline`], so a step
    /// takes at most three deadlines. Any failure gives `Uncertain` at once.
    pub async fn poll(&mut self, now_ms: u64) -> Option<Transition> {
        let transition = match self.read().await {
            Ok(Some(rssi)) => {
                self.failures = 0;
                self.health = AdapterHealth::Working;
                self.machine.adapter_ready(now_ms);
                self.machine.observe(now_ms, rssi)
            }
            Ok(None) => {
                self.failures = 0;
                self.health = AdapterHealth::Working;
                self.machine.adapter_ready(now_ms);
                self.machine.tick(now_ms)
            }
            Err(error) => {
                self.failures = self.failures.saturating_add(1);
                self.health = if self.failures >= UNAVAILABLE_AFTER_FAILURES {
                    health_of(error)
                } else {
                    AdapterHealth::Unknown
                };
                self.discovering = false;
                self.machine.adapter_unavailable(now_ms)
            }
        };
        if let Some(t) = transition {
            tracing::info!(
                from = t.from.as_str(),
                to = t.to.as_str(),
                cause = ?t.cause,
                "proximity state changed"
            );
        }
        transition
    }

    async fn read(&mut self) -> Result<Option<i16>, BluezError> {
        let target = *self.device.identity_address();
        if !self.discovering {
            bounded(self.call_deadline, self.adapter.connect()).await?;
            bounded(self.call_deadline, self.adapter.start_discovery(&target)).await?;
            self.discovering = true;
        }
        bounded(self.call_deadline, self.adapter.device_rssi(&target)).await
    }
}

impl<A> std::fmt::Debug for ProximityMonitor<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProximityMonitor")
            .field("machine", &self.machine)
            .field("discovering", &self.discovering)
            .field("health", &self.health)
            .finish_non_exhaustive()
    }
}
