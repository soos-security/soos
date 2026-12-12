//! The proximity runner (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"): one
//! task of the root daemon that polls the paired phone through the [`ProximityMonitor`] every
//! [`PROXIMITY_POLL_INTERVAL_MS`], publishes the state and the adapter health to the shared
//! [`ProximityGate`], logs an adapter change once, drives the walk-away timer, and writes the
//! runtime status file.
//!
//! Every BlueZ call is bounded by the monitor; the lock action by [`WALK_AWAY_LOCK_TIMEOUT_MS`].
//! Logs carry enums only (state, cause, adapter condition, gate mode), never an address, a
//! signal value or a session id.

use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use soos_proximity::{AdapterHealth, RuntimeStatus, Transition, WalkAwayTimer};

use super::adapter::BluezAdapter;
use super::gate::ProximityGate;
use super::locker::{LockFailure, SessionLocker};
use super::monitor::ProximityMonitor;
use super::status_file::{remove_status, write_status};

/// Period of one poll of the paired phone.
pub const PROXIMITY_POLL_INTERVAL_MS: u64 = 1_000;
/// Bound of one walk-away lock action (connect, listing and every `LockSession`).
pub const WALK_AWAY_LOCK_TIMEOUT_MS: u64 = 3_000;

/// An adapter change worth one log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthNotice {
    /// The adapter became unavailable (or changed kind): the gate is ignored and the walk-away
    /// lock is paused until it answers again.
    GateIgnored(AdapterHealth),
    /// The adapter answers again after being unavailable: the gate applies again.
    AdapterRestored,
}

/// What one [`ProximityRunner::step`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepReport {
    /// The state change of this poll, if any.
    pub transition: Option<Transition>,
    /// The adapter change of this poll, if any (logged once).
    pub notice: Option<HealthNotice>,
    /// The walk-away lock action of this poll, if it fired.
    pub lock: Option<Result<usize, LockFailure>>,
}

/// Polls the phone, feeds the gate and the walk-away lock.
pub struct ProximityRunner<A, L> {
    monitor: ProximityMonitor<A>,
    gate: ProximityGate,
    walk_away: Option<WalkAwayTimer>,
    locker: L,
    status_dir: Option<PathBuf>,
    last_health: AdapterHealth,
    last_status: Option<RuntimeStatus>,
}

impl<A: BluezAdapter, L: SessionLocker> ProximityRunner<A, L> {
    /// A runner; `walk_away` is `None` when the walk-away lock is off. Performs no I/O.
    pub fn new(
        monitor: ProximityMonitor<A>,
        gate: ProximityGate,
        walk_away: Option<WalkAwayTimer>,
        locker: L,
    ) -> Self {
        Self {
            last_health: monitor.health(),
            monitor,
            gate,
            walk_away,
            locker,
            status_dir: None,
            last_status: None,
        }
    }

    /// Writes the runtime status file into `dir` on every change (and removes it on stop).
    #[must_use]
    pub fn with_status_dir(mut self, dir: PathBuf) -> Self {
        self.status_dir = Some(dir);
        self
    }

    /// The shared gate.
    #[must_use]
    pub const fn gate(&self) -> &ProximityGate {
        &self.gate
    }

    /// One poll at monotonic `now_ms`.
    pub async fn step(&mut self, now_ms: u64) -> StepReport {
        let transition = self.monitor.poll(now_ms).await;
        let state = self.monitor.state();
        let health = self.monitor.health();
        self.gate.update(state, health);
        let notice = self.note_health(health);
        let fire = self
            .walk_away
            .as_mut()
            .is_some_and(|timer| timer.observe(now_ms, state, health));
        let lock = if fire { Some(self.lock().await) } else { None };
        self.publish_status();
        StepReport {
            transition,
            notice,
            lock,
        }
    }

    /// Steps every [`PROXIMITY_POLL_INTERVAL_MS`] until `shutdown` turns `true` (or its sender
    /// is dropped); removes the status file on the way out.
    pub async fn run(mut self, mut shutdown: watch::Receiver<bool>) {
        let start = tokio::time::Instant::now();
        let mut ticker = tokio::time::interval(Duration::from_millis(PROXIMITY_POLL_INTERVAL_MS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.publish_status();
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }
            if *shutdown.borrow() {
                break;
            }
            let now_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = self.step(now_ms).await;
        }
        if let Some(dir) = &self.status_dir {
            remove_status(dir);
        }
    }

    fn note_health(&mut self, health: AdapterHealth) -> Option<HealthNotice> {
        let previous = std::mem::replace(&mut self.last_health, health);
        let notice = if health.is_unavailable() && health != previous {
            Some(HealthNotice::GateIgnored(health))
        } else if previous.is_unavailable() && !health.is_unavailable() {
            Some(HealthNotice::AdapterRestored)
        } else {
            None
        };
        match notice {
            Some(HealthNotice::GateIgnored(condition)) => warn!(
                adapter = condition.as_str(),
                gate = self.gate.mode().as_str(),
                walk_away = self.gate.walk_away(),
                "Bluetooth is unavailable: the proximity gate is ignored (face and presence \
                 unlock work without the phone) and the walk-away lock is paused"
            ),
            Some(HealthNotice::AdapterRestored) => info!(
                gate = self.gate.mode().as_str(),
                "Bluetooth answers again: the proximity gate and the walk-away lock apply again"
            ),
            None => {}
        }
        notice
    }

    async fn lock(&self) -> Result<usize, LockFailure> {
        info!("The paired phone is away: walk-away lock of the seat sessions");
        let result = tokio::time::timeout(
            Duration::from_millis(WALK_AWAY_LOCK_TIMEOUT_MS),
            self.locker.lock_seat_sessions(),
        )
        .await
        .unwrap_or(Err(LockFailure::Timeout));
        match result {
            Ok(sessions) => info!(sessions, "Walk-away lock requested"),
            Err(error) => warn!(error = %error, "Walk-away lock failed; the session stays as is"),
        }
        result
    }

    fn publish_status(&mut self) {
        let Some(dir) = self.status_dir.as_ref() else {
            return;
        };
        let status = self.gate.status();
        if self.last_status == Some(status) {
            return;
        }
        match write_status(dir, &status) {
            Ok(()) => self.last_status = Some(status),
            Err(kind) => {
                // Logged once per failed status, then retried on the next change.
                self.last_status = Some(status);
                warn!(error = ?kind, "Proximity status file could not be written");
            }
        }
    }
}

/// Supervises the runner task (candid review of #683, MINOR 1). Every poll period it checks the
/// gate's freshness: a stalled runner (no update for `GATE_STALE_AFTER_MS`) already refuses
/// through the gate; the supervisor logs it once and publishes the `Uncertain` view to the status
/// file. When the task ends before a stop was requested (a panic, or any return), the gate is
/// marked dead: it refuses until the daemon restarts, logged once. Returns when the task ended.
pub async fn supervise_runner(
    mut task: JoinHandle<()>,
    gate: ProximityGate,
    stop: watch::Receiver<bool>,
    status_dir: Option<PathBuf>,
) {
    let mut ticker = tokio::time::interval(Duration::from_millis(PROXIMITY_POLL_INTERVAL_MS));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut stalled = false;
    // Only a runner that once published can stall (its first poll may still be running).
    let mut published = false;
    loop {
        tokio::select! {
            ended = &mut task => {
                if !*stop.borrow() {
                    gate.mark_runner_dead();
                    error!(
                        panicked = ended.as_ref().err().is_some_and(tokio::task::JoinError::is_panic),
                        "Proximity runner stopped: the proximity gate refuses face and presence \
                         unlock until the daemon restarts (the password still works)"
                    );
                    publish(status_dir.as_ref(), &gate);
                }
                return;
            }
            _ = ticker.tick() => {
                let fresh = gate.is_fresh_at(gate.now_ms());
                published |= fresh;
                if published && !fresh && !stalled && !*stop.borrow() {
                    warn!(
                        "Proximity runner stalled: the proximity gate refuses face and presence \
                         unlock until it answers again"
                    );
                    publish(status_dir.as_ref(), &gate);
                } else if fresh && stalled {
                    info!("Proximity runner answers again");
                    // The runner only rewrites the file on a change of its own view.
                    publish(status_dir.as_ref(), &gate);
                }
                stalled = !fresh;
            }
        }
    }
}

fn publish(dir: Option<&PathBuf>, gate: &ProximityGate) {
    if let Some(dir) = dir {
        if let Err(kind) = write_status(dir, &gate.status()) {
            warn!(error = ?kind, "Proximity status file could not be written");
        }
    }
}

impl<A, L> std::fmt::Debug for ProximityRunner<A, L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProximityRunner")
            .field("monitor", &self.monitor)
            .field("gate", &self.gate)
            .field("walk_away", &self.walk_away)
            .finish_non_exhaustive()
    }
}
