//! Integration tests of `soos-sonar-helper` (GitHub #819 PR 2, ADR 2026-12-19 "Experimental
//! Ultrasonic Sonar Presence Sensing", matrix SAH1–SAH14, SSW2–SSW4 of PR 4). No sound device is ever opened: the
//! flows run on the `mock-audio` seam (a scripted `pactl` and a simulated room), and the process
//! tests spawn only harmless coreutils programs. One test binary per crate (`AGENTS.md` "Crate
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

mod baseline_tests;
mod cli_tests;
mod flow_tests;
mod link_tests;
mod message_tests;
mod route_tests;
mod sync_tests;
mod tools_tests;
