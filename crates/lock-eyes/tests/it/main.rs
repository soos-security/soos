//! The single integration test target of `soos-lock-eyes` (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §3 and §9.1; matrix LEY1–LEY3, LEY16).
//!
//! Each suite is one module, so `cargo test -p soos-lock-eyes --test it setting_tests::`
//! selects one suite.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;
mod design_tests;
mod read_tests;
mod setting_tests;
mod watcher_tests;
mod write_tests;
