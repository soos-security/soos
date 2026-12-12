//! Shared test helpers of the consolidated `tests/it` target of `soos-remote` (GitHub #671,
//! spec `AI/architect_spec_split_remote_daemon.md` section 4, PR 7): one copy of each helper
//! module for every suite of the target, which imports it as `use crate::common::<name>;`.
//!
//! The suites kept as their own test binaries (`process_guard_tests`, `log_filter_tests`,
//! `ring_server_tests`, the allow-list of `tests/it/main.rs`) still include the helper files
//! directly with `#[path = "common/<name>.rs"] mod <name>;`. The helpers refer to each
//! other as siblings (`super::passkey`, `super::harness`, ...), which both layouts provide.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Shared test fixtures of contractual test suites utilize direct assertions, unwrap, and indexing, as they did inside each suite that included them"
)]

pub mod battery;
pub mod camera;
pub mod harness;
pub mod intruder;
pub mod journal;
pub mod locate;
pub mod passkey;
pub mod push;
pub mod ring;
