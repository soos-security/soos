//! Bounded read-only reader of the kernel power-supply class for the battery level of the
//! soos remote companion (GitHub #671, PR 4 of the split of the companion; spec
//! `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-10 "Split of
//! `soos-remote` Into Domain Crates"; feature ADR 2026-10-07 "Live Battery Level in
//! `soos-remote`").
//!
//! - [`battery`]: the pure parsers and aggregation, the blocking sysfs reader
//!   ([`battery::SysfsBattery`]) and the bounded, single-flight runtime
//!   ([`battery::BatteryRuntime`]) of the companion's battery line.
//!
//! No logging, no write, no network, no Tokio `process`. The test-only feature `fake-sysfs`
//! adds [`fake_sysfs`], a fake power-supply class directory and scripted sources, enabled only
//! from `[dev-dependencies]` tables (owner answer Q5 of GitHub #671).
//!
//! This file is the single source of the constants of the reader; the companion re-exports
//! them at its crate root, and keeps the relations that involve its own constants.

#![forbid(unsafe_code)]

pub mod battery;

#[cfg(feature = "fake-sysfs")]
pub mod fake_sysfs;

// ---------------------------------------------------------------------------------------
// Battery level (ADR 2026-10-07 "Live Battery Level in `soos-remote`", architect spec
// `AI/architect_spec_remote_battery.md` §3).
// ---------------------------------------------------------------------------------------

/// Production power-supply class directory (the only `/sys` literal of the crate).
pub const POWER_SUPPLY_ROOT: &str = "/sys/class/power_supply";
/// Most directory entries examined under the root; one more → `BatteryState::Unavailable`.
pub const MAX_POWER_SUPPLIES: usize = 64;
/// Most included system batteries; one more → `BatteryState::Unavailable`.
pub const MAX_BATTERIES: usize = 8;
/// Longest accepted entry name (bytes); longer → entry skipped.
pub const MAX_POWER_SUPPLY_NAME_LEN: usize = 64;
/// Largest attribute value read (bytes, trailing newline included); larger → malformed.
pub const MAX_SYSFS_VALUE_BYTES: usize = 32;
/// Most ASCII digits of an energy/charge value (µWh/µAh); more → malformed.
pub const MAX_SYSFS_MICRO_DIGITS: usize = 19;
/// Bound of one whole sysfs read on the blocking pool (ms); exceeded → `Unavailable`.
pub const BATTERY_READ_TIMEOUT_MS: u64 = 500;
/// Sampler period while at least one stream is open, and the cache lifetime (ms).
pub const BATTERY_SAMPLE_INTERVAL_MS: u64 = 5000;

const _: () = assert!(BATTERY_READ_TIMEOUT_MS < BATTERY_SAMPLE_INTERVAL_MS);
const _: () = assert!(MAX_BATTERIES <= MAX_POWER_SUPPLIES);
// Any value of at most `MAX_SYSFS_MICRO_DIGITS` digits fits a `u64`.
const _: () = assert!(MAX_SYSFS_MICRO_DIGITS < 20);
