//! Shared battery test doubles of GitHub #346 (ADR 2026-10-07 "Live Battery Level in
//! `soos-remote`", architect spec `AI/architect_spec_remote_battery.md` §10 helpers).
//!
//! The doubles (`FakeSysfs`, `ScriptedBattery`, `Tracked`, `GateRelease`, `present`, …) live in
//! `soos_power_supply::fake_sysfs`, enabled from `[dev-dependencies]` only (owner answer Q5 of
//! GitHub #671), and are re-exported here so one copy exists.
//!
//! Include with `#[path = "common/battery.rs"] mod battery;`.

#![allow(
    unused_imports,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

pub use soos_power_supply::fake_sysfs::*;
