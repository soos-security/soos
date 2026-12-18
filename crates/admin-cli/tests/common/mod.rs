//! Shared test helpers of the consolidated `tests/it` target of `soos-admin-cli` (GitHub #671,
//! ADR 2026-12-18 "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test
//! Binaries"): one copy of each helper for every suite of the target, which imports it as
//! `use crate::common::<name>;`.

/// Real CLOCK_MONOTONIC `Response` stamps shared with the PAM test fixtures (GitHub #287),
/// included once from `crates/pam/tests/common/stamps.rs`.
#[path = "../../../pam/tests/common/stamps.rs"]
pub mod stamps;
