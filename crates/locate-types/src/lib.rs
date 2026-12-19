//! Pure types of locate-on-request (GitHub #679, ADR 2026-12-12 "Locate the PC on Request From
//! the Phone: a Narrow Exception to the No-Location Rule"), split out of `soos-locate` (GitHub
//! #671, ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and Extraction of
//! `soos-companion-audit` From `soos-remote`", owner decision of 2026-12-19 on LOC-S1).
//!
//! - [`LocateMode`] is the `locate` key of `remote.toml`: `off` (default) or `on_request`;
//! - [`LocateError`] is a closed enum without data: `Unavailable`, `Denied`, `Timeout`,
//!   `NoFix`;
//! - [`LocateOutcome`] is the only value of the audit line of one request.
//!
//! No item carries a position, a network name or an address. The crate has no I/O
//! dependency: no bus, no runtime, no file, no logging (LOC-S11). `soos-locate` re-exports
//! every item at its former path; the position itself (`Fix`), the request gate and the
//! GeoClue2 adapter stay there, reachable from `soos-remote` only (LOC-S1).

#![forbid(unsafe_code)]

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
    /// No position before `soos_locate::LOCATE_DEADLINE_MS`.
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
    /// Another fix started less than `soos_locate::LOCATE_MIN_INTERVAL_MS` ago.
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

    /// The outcome of a finished fix. Generic over the value of a success so that this crate
    /// never names the position type (`soos_locate::Fix`, which stays in `soos-locate`); the
    /// only caller passes `&Result<Fix, LocateError>`, and the mapping is unchanged.
    #[must_use]
    pub fn of<T>(result: &Result<T, LocateError>) -> Self {
        match result {
            Ok(_) => Self::Answered,
            Err(LocateError::Unavailable) => Self::Unavailable,
            Err(LocateError::Denied) => Self::Denied,
            Err(LocateError::Timeout) => Self::Timeout,
            Err(LocateError::NoFix) => Self::NoFix,
        }
    }
}
