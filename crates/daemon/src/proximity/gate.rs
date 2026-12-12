//! The shared proximity gate handle (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away
//! Lock"): written by the [`super::ProximityRunner`], read by the dispatcher (face `Auth`) and
//! the presence worker (presence unlock). Lock-free: the state and the adapter health are two
//! atomics; the decision itself is the pure `soos_proximity::decide`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use soos_proximity::{
    decide, AdapterHealth, GateDecision, GateInputs, GateMode, GatePath, PairedDevice,
    PairingRecord, PairingState, ProximityState, RuntimeStatus,
};
use tracing::{error, warn};

use super::store::PairingStore;

/// Reads the pairing at daemon start, logging once when the feature is enabled without a usable
/// pairing: no record ignores the gate (nothing to follow); a refused store refuses (fail closed:
/// it is not a Bluetooth condition, and only root can write the store).
#[must_use]
pub fn load_pairing(store: &PairingStore) -> (PairingState, Option<PairedDevice>) {
    let (state, record) = load_pairing_record(store);
    (state, record.map(|record| *record.device()))
}

/// [`load_pairing`] with the whole record, so the monitor runs with the thresholds calibrated
/// at pairing (GitHub #682; the defaults for a v1 record). Logs exactly as [`load_pairing`].
#[must_use]
pub fn load_pairing_record(store: &PairingStore) -> (PairingState, Option<PairingRecord>) {
    match store.load_record() {
        Ok(Some(paired)) => (PairingState::Paired, Some(paired)),
        Ok(None) => {
            warn!(
                "[proximity] is enabled but no phone is paired: the proximity gate is ignored \
                 and the walk-away lock does nothing"
            );
            (PairingState::NotPaired, None)
        }
        Err(err) => {
            error!(
                error = %err,
                "[proximity] the pairing store is refused: the proximity gate refuses face and \
                 presence unlock until it is repaired (the password still works)"
            );
            (PairingState::Invalid, None)
        }
    }
}

const STATES: [ProximityState; 3] = [
    ProximityState::Near,
    ProximityState::Uncertain,
    ProximityState::Away,
];
const HEALTHS: [AdapterHealth; 5] = [
    AdapterHealth::Unknown,
    AdapterHealth::Working,
    AdapterHealth::Off,
    AdapterHealth::Missing,
    AdapterHealth::Broken,
];

fn state_code(state: ProximityState) -> u8 {
    match state {
        ProximityState::Near => 0,
        ProximityState::Uncertain => 1,
        ProximityState::Away => 2,
    }
}

fn health_code(health: AdapterHealth) -> u8 {
    match health {
        AdapterHealth::Unknown => 0,
        AdapterHealth::Working => 1,
        AdapterHealth::Off => 2,
        AdapterHealth::Missing => 3,
        AdapterHealth::Broken => 4,
    }
}

/// A reading older than this is stale: the gate then reads `Uncertain` with an `Unknown` adapter,
/// which refuses (candid review of #683, MINOR 1). The runner publishes at least once per poll
/// (`PROXIMITY_POLL_INTERVAL_MS` = 1 s, a poll takes at most three 500 ms BlueZ deadlines), so
/// 5 s is about three poll periods plus the longest poll; a stalled or dead runner closes the gate.
pub const GATE_STALE_AFTER_MS: u64 = 5_000;

/// Bits of the packed view: state (8), health (8), `updated_ms + 1` (48; 0 = never updated).
const FIELD_BITS: u32 = 8;
const TIME_SHIFT: u32 = 16;
const TIME_MASK: u64 = (1 << 48) - 1;

#[derive(Debug)]
struct Inner {
    mode: GateMode,
    walk_away: bool,
    pairing: PairingState,
    /// State, health and update time, packed so a reader never sees a mixed pair.
    view: AtomicU64,
    /// Set by the supervisor when the runner ended: refuse until the daemon restarts.
    dead: AtomicBool,
    /// Origin of the gate's monotonic milliseconds.
    epoch: Instant,
}

/// Cheap to clone; every clone shares the same state.
#[derive(Debug, Clone)]
pub struct ProximityGate(Arc<Inner>);

fn pack(state: ProximityState, health: AdapterHealth, updated_ms: Option<u64>) -> u64 {
    let time = updated_ms.map_or(0, |ms| (ms.saturating_add(1)) & TIME_MASK);
    u64::from(state_code(state))
        | (u64::from(health_code(health)) << FIELD_BITS)
        | (time << TIME_SHIFT)
}

impl ProximityGate {
    /// A gate in `Uncertain` with an `Unknown` adapter and no reading: with a covering mode and
    /// a paired phone it refuses until the first fresh `Near`.
    #[must_use]
    pub fn new(mode: GateMode, walk_away: bool, pairing: PairingState) -> Self {
        Self(Arc::new(Inner {
            mode,
            walk_away,
            pairing,
            view: AtomicU64::new(pack(
                ProximityState::Uncertain,
                AdapterHealth::Unknown,
                None,
            )),
            dead: AtomicBool::new(false),
            epoch: Instant::now(),
        }))
    }

    /// Configured mode.
    #[must_use]
    pub fn mode(&self) -> GateMode {
        self.0.mode
    }

    /// Pairing at daemon start.
    #[must_use]
    pub fn pairing(&self) -> PairingState {
        self.0.pairing
    }

    /// Whether the walk-away lock is enabled.
    #[must_use]
    pub fn walk_away(&self) -> bool {
        self.0.walk_away
    }

    /// Monotonic milliseconds since the gate was built (the time base of [`Self::check_at`]).
    #[must_use]
    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.0.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn view(&self) -> (ProximityState, AdapterHealth, Option<u64>) {
        let raw = self.0.view.load(Ordering::SeqCst);
        let state = STATES
            .get(usize::try_from(raw & 0xff).unwrap_or(usize::MAX))
            .copied()
            .unwrap_or(ProximityState::Uncertain);
        let health = HEALTHS
            .get(usize::try_from((raw >> FIELD_BITS) & 0xff).unwrap_or(usize::MAX))
            .copied()
            .unwrap_or(AdapterHealth::Unknown);
        let time = (raw >> TIME_SHIFT) & TIME_MASK;
        (state, health, time.checked_sub(1))
    }

    /// Last published machine state (raw, freshness not applied).
    #[must_use]
    pub fn state(&self) -> ProximityState {
        self.view().0
    }

    /// Last published adapter health (raw, freshness not applied).
    #[must_use]
    pub fn health(&self) -> AdapterHealth {
        self.view().1
    }

    /// Publishes the runner's latest view, stamped now. Ignored once the runner is marked dead.
    pub fn update(&self, state: ProximityState, health: AdapterHealth) {
        self.update_at(state, health, self.now_ms());
    }

    /// [`Self::update`] stamped at `now_ms` (tests).
    pub fn update_at(&self, state: ProximityState, health: AdapterHealth, now_ms: u64) {
        if self.0.dead.load(Ordering::SeqCst) {
            return;
        }
        self.0
            .view
            .store(pack(state, health, Some(now_ms)), Ordering::SeqCst);
    }

    /// The runner ended or stopped answering for good (supervisor): the gate refuses from now
    /// on, until the daemon restarts.
    pub fn mark_runner_dead(&self) {
        self.0.dead.store(true, Ordering::SeqCst);
        self.0.view.store(
            pack(ProximityState::Uncertain, AdapterHealth::Unknown, None),
            Ordering::SeqCst,
        );
    }

    /// Whether the supervisor marked the runner dead.
    #[must_use]
    pub fn runner_dead(&self) -> bool {
        self.0.dead.load(Ordering::SeqCst)
    }

    /// `true` when the runner is alive and published within [`GATE_STALE_AFTER_MS`] of `now_ms`.
    #[must_use]
    pub fn is_fresh_at(&self, now_ms: u64) -> bool {
        let (_, _, updated) = self.view();
        !self.runner_dead()
            && updated.is_some_and(|at| now_ms.saturating_sub(at) <= GATE_STALE_AFTER_MS)
    }

    /// The inputs of the decision at `now_ms`: a dead runner, no reading, or a reading older
    /// than [`GATE_STALE_AFTER_MS`] reads `Uncertain` with an `Unknown` adapter (refuses).
    #[must_use]
    pub fn inputs_at(&self, now_ms: u64) -> GateInputs {
        let (state, health, _) = self.view();
        let (state, health) = if self.is_fresh_at(now_ms) {
            (state, health)
        } else {
            (ProximityState::Uncertain, AdapterHealth::Unknown)
        };
        GateInputs {
            mode: self.0.mode,
            pairing: self.0.pairing,
            state,
            health,
        }
    }

    /// The inputs of the decision now.
    #[must_use]
    pub fn inputs(&self) -> GateInputs {
        self.inputs_at(self.now_ms())
    }

    /// The decision for `path` now. Only [`GateDecision::Refuse`] blocks.
    #[must_use]
    pub fn check(&self, path: GatePath) -> GateDecision {
        decide(self.inputs(), path)
    }

    /// The decision for `path` at `now_ms` (tests of the freshness bound).
    #[must_use]
    pub fn check_at(&self, path: GatePath, now_ms: u64) -> GateDecision {
        decide(self.inputs_at(now_ms), path)
    }

    /// The runtime status record of this gate (freshness applied).
    #[must_use]
    pub fn status(&self) -> RuntimeStatus {
        let inputs = self.inputs();
        RuntimeStatus {
            gate: self.0.mode,
            walk_away: self.0.walk_away,
            pairing: self.0.pairing,
            state: inputs.state,
            adapter: inputs.health,
        }
    }
}
