//! Integration tests of `soos-proximity` (GitHub #682, ADR 2026-12-12 "BLE Proximity Token
//! Foundation", matrix PXY1–PXY12, PXY16, PXY22–PXY24, PXY32, PXY33; tap to unlock of #684: PTU1–PTU13, PTU24). One test binary per crate (`AGENTS.md` "Crate Granularity").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Test code uses direct assertions, indexing and arithmetic on bounded test values"
)]

mod arbiter_tests;
mod calibration_tests;
mod challenge_tests;
mod config_tests;
mod device_tests;
mod filter_tests;
mod gate_tests;
mod gatt_profile_tests;
mod link_tests;
mod machine_tests;
mod record_tests;
mod status_tests;
mod tap_notice_tests;
mod tap_tests;
mod walk_away_tests;
