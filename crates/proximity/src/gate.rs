//! The proximity gate decision (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away
//! Lock"). Pure: the daemon feeds it the configured mode, the pairing, the machine state and the
//! adapter health, and refuses face or presence unlock on [`GateDecision::Refuse`].
//!
//! The gate only ever removes rights. Owner decision of 2026-12-12: when Bluetooth is off,
//! missing or broken the gate is **ignored** (face and presence keep working), which is not fail
//! closed; the daemon makes that visible (log once, status).

use crate::machine::ProximityState;

/// Which unlock paths the gate covers (`daemon.toml` `[proximity] gate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GateMode {
    /// No gate (the default).
    #[default]
    Off,
    /// Every face `Auth` (lock screens, login, `sudo`, `su`, polkit) and presence unlock.
    FaceAndPresence,
    /// Presence unlock only.
    PresenceOnly,
}

impl GateMode {
    /// Parses `off`, `face_and_presence` or `presence_only` (ASCII case-insensitive); anything
    /// else is `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        [Self::Off, Self::FaceAndPresence, Self::PresenceOnly]
            .into_iter()
            .find(|mode| raw.eq_ignore_ascii_case(mode.as_str()))
    }

    /// Stable configuration name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::FaceAndPresence => "face_and_presence",
            Self::PresenceOnly => "presence_only",
        }
    }

    /// `true` when the mode gates `path`.
    #[must_use]
    pub const fn covers(self, path: GatePath) -> bool {
        matches!(
            (self, path),
            (Self::FaceAndPresence, _) | (Self::PresenceOnly, GatePath::Presence)
        )
    }
}

/// The unlock path asking the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GatePath {
    /// A face `Auth` request of the PAM module (every service, elevation included).
    Face,
    /// A presence auto-unlock of a locked session.
    Presence,
}

/// Condition of the Bluetooth adapter, from the last BlueZ poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdapterHealth {
    /// No poll answered yet (start-up): treated as working, so the gate refuses until `Near`.
    Unknown,
    /// The last poll answered.
    Working,
    /// The adapter is powered off.
    Off,
    /// No adapter, or BlueZ is not on the bus.
    Missing,
    /// The adapter is present but failed: timeout, bus error, malformed reply, BlueZ error.
    Broken,
}

impl AdapterHealth {
    /// `true` for `Off`, `Missing` and `Broken`: the gate is ignored.
    #[must_use]
    pub const fn is_unavailable(self) -> bool {
        matches!(self, Self::Off | Self::Missing | Self::Broken)
    }

    /// Stable name (`unknown`, `working`, `off`, `missing`, `broken`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Working => "working",
            Self::Off => "off",
            Self::Missing => "missing",
            Self::Broken => "broken",
        }
    }
}

/// What the pairing store held at daemon start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairingState {
    /// No record: nothing to follow, the gate is ignored.
    NotPaired,
    /// A valid record.
    Paired,
    /// A record or directory the store refuses: the gate refuses (fail closed).
    Invalid,
}

impl PairingState {
    /// Stable name (`not_paired`, `paired`, `invalid`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotPaired => "not_paired",
            Self::Paired => "paired",
            Self::Invalid => "invalid",
        }
    }
}

/// Why a covering gate let the request through without checking the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IgnoreReason {
    /// Bluetooth powered off.
    AdapterOff,
    /// No Bluetooth adapter or no BlueZ.
    AdapterMissing,
    /// The adapter returns errors or misses its deadlines.
    AdapterBroken,
    /// No phone is paired.
    NotPaired,
}

impl IgnoreReason {
    /// Stable, value-free name for logs and status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AdapterOff => "bluetooth_off",
            Self::AdapterMissing => "bluetooth_missing",
            Self::AdapterBroken => "bluetooth_broken",
            Self::NotPaired => "not_paired",
        }
    }
}

/// Why the gate refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefuseReason {
    /// The phone is away.
    Away,
    /// The phone is not known to be near (start-up, signal in the hysteresis band).
    Uncertain,
    /// The pairing store is invalid.
    PairingInvalid,
}

impl RefuseReason {
    /// Stable, value-free name for logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Away => "away",
            Self::Uncertain => "uncertain",
            Self::PairingInvalid => "pairing_invalid",
        }
    }
}

/// The answer of the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GateDecision {
    /// The mode does not cover this path.
    NotGated,
    /// The phone is near.
    Allow,
    /// The gate covers the path but is ignored (owner decision for Bluetooth off or broken).
    Ignored(IgnoreReason),
    /// Face or presence unlock is refused; the password path is unchanged.
    Refuse(RefuseReason),
}

impl GateDecision {
    /// `false` only for [`GateDecision::Refuse`].
    #[must_use]
    pub const fn allows(self) -> bool {
        !matches!(self, Self::Refuse(_))
    }
}

/// Everything the decision depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateInputs {
    /// Configured mode.
    pub mode: GateMode,
    /// Pairing at daemon start.
    pub pairing: PairingState,
    /// Current machine state.
    pub state: ProximityState,
    /// Current adapter health.
    pub health: AdapterHealth,
}

/// The gate decision for `path` (table of the ADR, in order: coverage, pairing, adapter, state).
#[must_use]
pub const fn decide(inputs: GateInputs, path: GatePath) -> GateDecision {
    if !inputs.mode.covers(path) {
        return GateDecision::NotGated;
    }
    match inputs.pairing {
        PairingState::NotPaired => return GateDecision::Ignored(IgnoreReason::NotPaired),
        PairingState::Invalid => return GateDecision::Refuse(RefuseReason::PairingInvalid),
        PairingState::Paired => {}
    }
    match inputs.health {
        AdapterHealth::Off => return GateDecision::Ignored(IgnoreReason::AdapterOff),
        AdapterHealth::Missing => return GateDecision::Ignored(IgnoreReason::AdapterMissing),
        AdapterHealth::Broken => return GateDecision::Ignored(IgnoreReason::AdapterBroken),
        AdapterHealth::Unknown | AdapterHealth::Working => {}
    }
    match inputs.state {
        ProximityState::Near => GateDecision::Allow,
        ProximityState::Uncertain => GateDecision::Refuse(RefuseReason::Uncertain),
        ProximityState::Away => GateDecision::Refuse(RefuseReason::Away),
    }
}
