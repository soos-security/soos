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

use std::fmt;

use crate::gate::{AdapterHealth, GateMode, PairingState};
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
