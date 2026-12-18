//! Integration tests of `soos-hwkey` (GitHub #817, ADR 2026-12-12 "Physical Security Key Unlock
//! (FIDO2) and Lock on Removal", matrix HWK1–HWK9, HWS1–HWS2). One test binary per crate (`AGENTS.md`
//! "Crate Granularity").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Test code uses direct assertions, indexing and arithmetic on bounded test values"
)]

mod assertion_tests;
mod challenge_tests;
mod ids_tests;
mod mode_tests;
mod pad_tests;
mod removal_tests;
mod stick_tests;
mod store_tests;
mod support;
