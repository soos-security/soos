//! On-request position of the PC for the remote companion (GitHub #679, ADR 2026-12-12 "Locate
//! the PC on Request From the Phone: a Narrow Exception to the No-Location Rule").
//!
//! The owner asks for one position from the phone; `soos-remote` asks a [`PositionSource`] for
//! one fix under [`LOCATE_DEADLINE_MS`] and answers it in the HTTP response only. Nothing here
//! stores, caches, logs or pushes a position:
//!
//! - [`Fix`] holds the coordinates in private fields, renders them only through
//!   [`Fix::response_body`], has a redacted `Debug`, no `Display`, no `Clone`, no serde, and
//!   wipes its fields when dropped;
//! - the crate writes no file and never logs (no `tracing` dependency);
//! - [`LocateError`] is a closed enum without data: `Unavailable`, `Denied`, `Timeout`,
//!   `NoFix`;
//! - [`LocateGate`] allows one fix in flight and one start per [`LOCATE_MIN_INTERVAL_MS`];
//! - [`geoclue::GeoClueSource`] asks GeoClue2 on the pinned system bus address
//!   [`SYSTEM_BUS_ADDRESS`], opens its connection only inside a request and drops it at the end;
//! - [`LocateMode`] is the `locate` key of `remote.toml`: `off` (default) or `on_request`.
//!
//! Consumers: `soos-remote` only.

#![forbid(unsafe_code)]

pub mod fix;
pub mod gate;
pub mod geoclue;
#[cfg(feature = "mock")]
pub mod mock;
pub mod source;

pub use fix::Fix;
pub use gate::{GateRefusal, InFlight, LocateGate};
pub use source::{locate_within, FixFuture, PositionSource};

/// Hard deadline of one fix, connection and every GeoClue call included (issue #679: "about
/// 15 s").
pub const LOCATE_DEADLINE_MS: u64 = 15_000;

/// Smallest interval between the starts of two fixes (the request rate limit).
pub const LOCATE_MIN_INTERVAL_MS: u64 = 10_000;

/// The pinned system bus address (the same rule as every other zbus user of soos: never an
/// environment-derived bus).
pub const SYSTEM_BUS_ADDRESS: &str = "unix:path=/run/dbus/system_bus_socket";

/// Largest accuracy radius, in metres, that still counts as a fix (1000 km); a provider that
/// answers worse than that gave no usable position.
pub const MAX_ACCURACY_M: f64 = 1_000_000.0;

/// The `locate` key of `remote.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LocateMode {
    /// `off` (the default): `POST /api/locate` answers `404` and no D-Bus connection is opened.
    #[default]
    Off,
    /// `on_request`: one fix per owner request, after a fresh passkey assertion.
    OnRequest,
}

impl LocateMode {
    /// Exactly `off` or `on_request`; any other value (case included) is `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "off" => Some(Self::Off),
            "on_request" => Some(Self::OnRequest),
            _ => None,
        }
    }

    /// Whether the route is served.
    #[must_use]
    pub fn enabled(self) -> bool {
        self == Self::OnRequest
    }
}

/// Why no position was returned. No variant carries data, so an error never holds a position,
/// a network name or an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LocateError {
    /// The location service could not be reached (no system bus, GeoClue not installed or not
    /// running, a transport failure).
    #[error("location service unavailable")]
    Unavailable,
    /// The location service refused this program (not authorized in the GeoClue
    /// configuration, no agent allowed it).
    #[error("location service denied the request")]
    Denied,
    /// No position before [`LOCATE_DEADLINE_MS`].
    #[error("location request timed out")]
    Timeout,
    /// The service answered without a usable position (malformed or out-of-range values).
    #[error("no usable position")]
    NoFix,
}

impl LocateError {
    /// The HTTP status of the error.
    #[must_use]
    pub fn status(self) -> u16 {
        match self {
            Self::Timeout => 504,
            Self::Unavailable | Self::Denied | Self::NoFix => 503,
        }
    }

    /// The fixed `result` word of the error (the web app shows a text for each).
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Unavailable => "locate_unavailable",
            Self::Denied => "locate_denied",
            Self::Timeout => "locate_timeout",
            Self::NoFix => "locate_no_fix",
        }
    }
}

/// The outcome of one locate request, the only value of its audit line (with the time the
/// journal adds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateOutcome {
    /// A position was returned to the phone.
    Answered,
    /// [`LocateError::Unavailable`].
    Unavailable,
    /// [`LocateError::Denied`].
    Denied,
    /// [`LocateError::Timeout`].
    Timeout,
    /// [`LocateError::NoFix`].
    NoFix,
    /// The passkey assertion was missing, malformed or rejected, or the caller is locked out.
    Refused,
    /// Another fix started less than [`LOCATE_MIN_INTERVAL_MS`] ago.
    RateLimited,
    /// A fix is already in flight.
    Busy,
}

impl LocateOutcome {
    /// The fixed word of the audit line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Unavailable => "unavailable",
            Self::Denied => "denied",
            Self::Timeout => "timeout",
            Self::NoFix => "no_fix",
            Self::Refused => "refused",
            Self::RateLimited => "rate_limited",
            Self::Busy => "busy",
        }
    }

    /// The outcome of a finished fix.
    #[must_use]
    pub fn of(result: &Result<Fix, LocateError>) -> Self {
        match result {
            Ok(_) => Self::Answered,
            Err(LocateError::Unavailable) => Self::Unavailable,
            Err(LocateError::Denied) => Self::Denied,
            Err(LocateError::Timeout) => Self::Timeout,
            Err(LocateError::NoFix) => Self::NoFix,
        }
    }
}

impl From<GateRefusal> for LocateOutcome {
    fn from(refusal: GateRefusal) -> Self {
        match refusal {
            GateRefusal::Busy => Self::Busy,
            GateRefusal::TooSoon => Self::RateLimited,
        }
    }
}
