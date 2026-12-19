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
//! - [`LocateMode`] is the `locate` key of `remote.toml`: `off` (default) or `on_request`;
//! - [`LocateMode`], [`LocateError`] and [`LocateOutcome`] are defined in the I/O-free
//!   `soos-locate-types` and re-exported here at their former paths (GitHub #671).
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
// The pure mode, error and outcome enums live in the I/O-free soos-locate-types (GitHub #671,
// owner decision of 2026-12-19 on LOC-S1); the paths stay.
pub use soos_locate_types::{LocateError, LocateMode, LocateOutcome};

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

/// A refusal of the request gate as the outcome of its audit line (kept here with the gate; the
/// outcome enum itself lives in `soos-locate-types`).
impl From<GateRefusal> for LocateOutcome {
    fn from(refusal: GateRefusal) -> Self {
        match refusal {
            GateRefusal::Busy => Self::Busy,
            GateRefusal::TooSoon => Self::RateLimited,
        }
    }
}
