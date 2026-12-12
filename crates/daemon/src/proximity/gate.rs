//! The shared proximity gate handle (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away
//! Lock"): written by the [`super::ProximityRunner`], read by the dispatcher (face `Auth`) and
//! the presence worker (presence unlock). Lock-free: the state and the adapter health are two
//! atomics; the decision itself is the pure `soos_proximity::decide`.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use soos_proximity::{
    decide, AdapterHealth, GateDecision, GateInputs, GateMode, GatePath, PairedDevice,
    PairingState, ProximityState, RuntimeStatus,
};
use tracing::{error, warn};

use super::store::PairingStore;

/// Reads the pairing at daemon start, logging once when the feature is enabled without a usable
/// pairing: no record ignores the gate (nothing to follow); a refused store refuses (fail closed:
/// it is not a Bluetooth condition, and only root can write the store).
#[must_use]
pub fn load_pairing(store: &PairingStore) -> (PairingState, Option<PairedDevice>) {
    match store.load() {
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

#[derive(Debug)]
struct Inner {
    mode: GateMode,
    walk_away: bool,
    pairing: PairingState,
    state: AtomicU8,
    health: AtomicU8,
}

/// Cheap to clone; every clone shares the same state.
#[derive(Debug, Clone)]
pub struct ProximityGate(Arc<Inner>);

impl ProximityGate {
    /// A gate in `Uncertain` with an `Unknown` adapter: with a covering mode and a paired phone
    /// it refuses until the first `Near`.
    #[must_use]
    pub fn new(mode: GateMode, walk_away: bool, pairing: PairingState) -> Self {
        Self(Arc::new(Inner {
            mode,
            walk_away,
            pairing,
            state: AtomicU8::new(state_code(ProximityState::Uncertain)),
            health: AtomicU8::new(health_code(AdapterHealth::Unknown)),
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

    /// Current machine state.
    #[must_use]
    pub fn state(&self) -> ProximityState {
        let code = usize::from(self.0.state.load(Ordering::SeqCst));
        STATES
            .get(code)
            .copied()
            .unwrap_or(ProximityState::Uncertain)
    }

    /// Current adapter health.
    #[must_use]
    pub fn health(&self) -> AdapterHealth {
        let code = usize::from(self.0.health.load(Ordering::SeqCst));
        HEALTHS.get(code).copied().unwrap_or(AdapterHealth::Unknown)
    }

    /// Publishes the runner's latest view.
    pub fn update(&self, state: ProximityState, health: AdapterHealth) {
        self.0.state.store(state_code(state), Ordering::SeqCst);
        self.0.health.store(health_code(health), Ordering::SeqCst);
    }

    /// The inputs of the decision now.
    #[must_use]
    pub fn inputs(&self) -> GateInputs {
        GateInputs {
            mode: self.0.mode,
            pairing: self.0.pairing,
            state: self.state(),
            health: self.health(),
        }
    }

    /// The decision for `path` now. Only [`GateDecision::Refuse`] blocks.
    #[must_use]
    pub fn check(&self, path: GatePath) -> GateDecision {
        decide(self.inputs(), path)
    }

    /// The runtime status record of this gate.
    #[must_use]
    pub fn status(&self) -> RuntimeStatus {
        RuntimeStatus {
            gate: self.0.mode,
            walk_away: self.0.walk_away,
            pairing: self.0.pairing,
            state: self.state(),
            adapter: self.health(),
        }
    }
}
