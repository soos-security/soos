//! Text codec of the runtime status record the daemon writes to `/run/soos/proximity-status`
//! and `soos-admin` reads (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock").
//! Pure: the file I/O and its mode belong to the daemon.
//!
//! One canonical form, six `\n`-terminated lines in this order:
//!
//! ```text
//! soos-proximity-status v1
//! gate=<off|face_and_presence|presence_only>
//! walk_away=<off|on>
//! pairing=<not_paired|paired|invalid>
//! state=<near|uncertain|away>
//! adapter=<unknown|working|off|missing|broken>
//! ```
//!
//! It holds enums only: no address, RSSI value, key or time.
//!
//! The display vocabulary shared by `soos-admin` and `soos-gui` ([`gate_view`], [`gate_effect`],
//! [`GateView::short_label`], [`pairing_label`], [`phone_label`], [`bluetooth_label`]) lives here
//! too (GitHub #682 last code slice): fixed texts, never a number, an address or a key.

use std::fmt;

use crate::gate::{
    decide, AdapterHealth, GateDecision, GateInputs, GateMode, GatePath, IgnoreReason,
    PairingState, RefuseReason,
};
use crate::machine::ProximityState;

/// First line of a status record.
pub const STATUS_HEADER: &str = "soos-proximity-status v1";
/// Largest record accepted by [`decode_status`].
pub const MAX_STATUS_LEN: usize = 256;

/// The daemon's current proximity view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeStatus {
    /// Configured gate mode.
    pub gate: GateMode,
    /// Whether the walk-away lock is enabled.
    pub walk_away: bool,
    /// Pairing at daemon start.
    pub pairing: PairingState,
    /// Machine state.
    pub state: ProximityState,
    /// Adapter health.
    pub adapter: AdapterHealth,
}

/// A refused status record. Carries no field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusError {
    /// Longer than [`MAX_STATUS_LEN`].
    TooLong,
    /// Not UTF-8, or the first line is not [`STATUS_HEADER`].
    Header,
    /// A line is missing, out of order, unterminated or holds an unknown value.
    Field(&'static str),
    /// Content after the last field.
    Trailing,
}

impl fmt::Display for StatusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "proximity status is longer than {MAX_STATUS_LEN} bytes"),
            Self::Header => f.write_str("proximity status has no valid header"),
            Self::Field(name) => write!(f, "proximity status field '{name}' is invalid"),
            Self::Trailing => f.write_str("proximity status has trailing content"),
        }
    }
}

impl std::error::Error for StatusError {}

/// The canonical text form.
#[must_use]
pub fn encode_status(status: &RuntimeStatus) -> String {
    format!(
        "{STATUS_HEADER}\ngate={}\nwalk_away={}\npairing={}\nstate={}\nadapter={}\n",
        status.gate.as_str(),
        if status.walk_away { "on" } else { "off" },
        status.pairing.as_str(),
        status.state.as_str(),
        status.adapter.as_str(),
    )
}

fn field<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    name: &'static str,
) -> Result<&'a str, StatusError> {
    lines
        .next()
        .and_then(|line| line.strip_prefix(name))
        .and_then(|rest| rest.strip_prefix('='))
        .ok_or(StatusError::Field(name))
}

fn pick<T: Copy>(
    raw: &str,
    name: &'static str,
    values: &[T],
    label: fn(T) -> &'static str,
) -> Result<T, StatusError> {
    values
        .iter()
        .copied()
        .find(|v| label(*v) == raw)
        .ok_or(StatusError::Field(name))
}

/// Parses the canonical form; anything else is refused.
///
/// # Errors
/// [`StatusError`] naming the faulty field only.
pub fn decode_status(bytes: &[u8]) -> Result<RuntimeStatus, StatusError> {
    if bytes.len() > MAX_STATUS_LEN {
        return Err(StatusError::TooLong);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| StatusError::Header)?;
    let body = text.strip_suffix('\n').ok_or(StatusError::Trailing)?;
    let mut lines = body.split('\n');
    if lines.next() != Some(STATUS_HEADER) {
        return Err(StatusError::Header);
    }
    let gate = pick(
        field(&mut lines, "gate")?,
        "gate",
        &[
            GateMode::Off,
            GateMode::FaceAndPresence,
            GateMode::PresenceOnly,
        ],
        GateMode::as_str,
    )?;
    let walk_away = pick(
        field(&mut lines, "walk_away")?,
        "walk_away",
        &[false, true],
        |on| {
            if on {
                "on"
            } else {
                "off"
            }
        },
    )?;
    let pairing = pick(
        field(&mut lines, "pairing")?,
        "pairing",
        &[
            PairingState::NotPaired,
            PairingState::Paired,
            PairingState::Invalid,
        ],
        PairingState::as_str,
    )?;
    let state = pick(
        field(&mut lines, "state")?,
        "state",
        &[
            ProximityState::Near,
            ProximityState::Uncertain,
            ProximityState::Away,
        ],
        ProximityState::as_str,
    )?;
    let adapter = pick(
        field(&mut lines, "adapter")?,
        "adapter",
        &[
            AdapterHealth::Unknown,
            AdapterHealth::Working,
            AdapterHealth::Off,
            AdapterHealth::Missing,
            AdapterHealth::Broken,
        ],
        AdapterHealth::as_str,
    )?;
    if lines.next().is_some() {
        return Err(StatusError::Trailing);
    }
    Ok(RuntimeStatus {
        gate,
        walk_away,
        pairing,
        state,
        adapter,
    })
}

/// What the gate does now, as shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GateView {
    /// No gate configured.
    Off,
    /// The gate lets face and presence unlock through (phone near).
    Open,
    /// The gate is ignored: face and presence work without the phone.
    Ignored(IgnoreReason),
    /// The gate refuses face and presence unlock (the password still works).
    Closed(RefuseReason),
}

impl GateView {
    /// Short fixed label for a table row; an ignored gate is upper case.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Open => "open",
            Self::Ignored(IgnoreReason::AdapterOff) => "IGNORED: Bluetooth off",
            Self::Ignored(IgnoreReason::AdapterMissing) => "IGNORED: no Bluetooth adapter",
            Self::Ignored(IgnoreReason::AdapterBroken) => "IGNORED: Bluetooth errors",
            Self::Ignored(IgnoreReason::NotPaired) => "IGNORED: no phone paired",
            Self::Closed(RefuseReason::Away) => "closed: phone away",
            Self::Closed(RefuseReason::Uncertain) => "closed: phone not detected",
            Self::Closed(RefuseReason::PairingInvalid) => "closed: pairing invalid",
        }
    }
}

/// The gate view of `status`: the decision of the path the configured mode gates (face for
/// `face_and_presence`, presence for `presence_only`).
#[must_use]
pub fn gate_view(status: &RuntimeStatus) -> GateView {
    let path = match status.gate {
        GateMode::Off => return GateView::Off,
        GateMode::FaceAndPresence => GatePath::Face,
        GateMode::PresenceOnly => GatePath::Presence,
    };
    let inputs = GateInputs {
        mode: status.gate,
        pairing: status.pairing,
        state: status.state,
        health: status.adapter,
    };
    match decide(inputs, path) {
        GateDecision::NotGated => GateView::Off,
        GateDecision::Allow => GateView::Open,
        GateDecision::Ignored(reason) => GateView::Ignored(reason),
        GateDecision::Refuse(reason) => GateView::Closed(reason),
    }
}

/// What the gate does now, in words (`soos-admin status` and `proximity status`). An ignored gate
/// is upper case: face and presence unlock work without the phone.
#[must_use]
pub fn gate_effect(status: &RuntimeStatus) -> &'static str {
    match gate_view(status) {
        GateView::Off => "off",
        GateView::Open => "open (phone near)",
        GateView::Ignored(IgnoreReason::AdapterOff) => {
            "IGNORED (Bluetooth off: face and presence work without the phone)"
        }
        GateView::Ignored(IgnoreReason::AdapterMissing) => {
            "IGNORED (no Bluetooth adapter: face and presence work without the phone)"
        }
        GateView::Ignored(IgnoreReason::AdapterBroken) => {
            "IGNORED (Bluetooth adapter errors: face and presence work without the phone)"
        }
        GateView::Ignored(IgnoreReason::NotPaired) => "IGNORED (no phone paired)",
        GateView::Closed(RefuseReason::Away) => "closed (phone away)",
        GateView::Closed(RefuseReason::Uncertain) => "closed (phone not detected)",
        GateView::Closed(RefuseReason::PairingInvalid) => "closed (pairing store invalid)",
    }
}

/// The pairing, as shown to the user.
#[must_use]
pub const fn pairing_label(pairing: PairingState) -> &'static str {
    match pairing {
        PairingState::NotPaired => "not paired",
        PairingState::Paired => "paired",
        PairingState::Invalid => "INVALID pairing",
    }
}

/// The phone state, as shown to the user.
#[must_use]
pub const fn phone_label(state: ProximityState) -> &'static str {
    match state {
        ProximityState::Near => "near",
        ProximityState::Uncertain => "not detected",
        ProximityState::Away => "away",
    }
}

/// The Bluetooth adapter condition, as shown to the user.
#[must_use]
pub const fn bluetooth_label(health: AdapterHealth) -> &'static str {
    match health {
        AdapterHealth::Unknown => "starting",
        AdapterHealth::Working => "working",
        AdapterHealth::Off => "off",
        AdapterHealth::Missing => "no adapter",
        AdapterHealth::Broken => "errors",
    }
}
