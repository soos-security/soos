//! Integration tests of `soos-hwkey-adapter` (GitHub #817, ADR 2026-12-12 "Physical Security
//! Key Unlock (FIDO2) and Lock on Removal", matrix HWK8–HWK11 and HWK18–HWK20, HWS3–HWS6). One test binary per crate.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Test code uses direct assertions, indexing and arithmetic on bounded test values"
)]

mod ctaphid_tests;
mod enroll_tests;
mod fake_key;
mod hidraw_tests;
mod mock_flow_tests;
mod relay_tests;
mod removal_monitor_tests;
mod stick_tests;
mod store_file_tests;
mod transport_tests;
