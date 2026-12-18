//! Integration tests of `soos-sonar` (GitHub #819, ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", matrix SON1–SON15). Synthetic signals only: simulated echoes at known
//! delays, noise, a still person, motion. One test binary per crate (`AGENTS.md` "Crate
//! Granularity").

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

mod calibration_tests;
mod chirp_tests;
mod config_tests;
mod estimator_tests;
mod hint_tests;
mod profile_tests;
mod sim;
