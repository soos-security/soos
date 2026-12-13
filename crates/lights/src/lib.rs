//! Intruder alarm lights of soos (GitHub #743 part 3, architect spec
//! `AI/architect_spec_intruder_alarm.md` Part 3): while the v2 alarm signal is live, every
//! device of the local OpenRGB SDK server flashes red in step with the screen vignette, and
//! every device gets its previous lighting back afterwards.
//!
//! No Tokio, no async, no HTTP: a minimal blocking SDK client on loopback ([`sdk`]), one
//! driver thread per device ([`driver`]), a 0600 restore record ([`record`]), the optional
//! per-device overrides ([`overrides`]) and the loop ([`lifecycle`]).

#![forbid(unsafe_code)]

pub mod after;
pub mod base;
pub mod cli;
pub mod driver;
pub mod kbd;
pub mod kbd_record;
pub mod lifecycle;
pub mod overrides;
mod probe;
pub mod record;
pub mod sdk;

pub use driver::{Clock, Pattern, SystemClock};
pub use lifecycle::{Log, Options};
