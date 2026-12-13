//! Contract of `soos-kbd-backlight` (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.2 and §5.9 K1–K5; matrix ITA55, ITA56): one test
//! binary (AGENTS.md grouping rule), with the `fake-bus` feature through the dev-dependency
//! on the crate itself.
//!
//! - `k1_encoding`: byte-exact method calls, `NO_AUTO_START`, serials, padding, `SIGNATURE`
//!   iff a body exists.
//! - `k2_reader`: the bounded defensive reader on byte strings (both endiannesses, error
//!   mapping, reply-only `Protocol` cases, property tests).
//! - `k3_sasl`: the `EXTERNAL` handshake against a raw scripted bus.
//! - `k4_transport`: bounded connect, absolute deadlines, unsolicited messages discarded
//!   without allocation, hostile headers, unusable after a failure.
//! - `k5_objects`: `BacklightPath`, the enumeration fallback, value bounds (fake bus).
//!
//! Nothing here touches the real system bus: every socket lives in a temporary directory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod dbus;
mod rawbus;

mod k1_encoding;
mod k2_reader;
mod k3_sasl;
mod k4_transport;
mod k5_objects;
