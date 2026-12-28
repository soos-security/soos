//! Shared test helpers of the consolidated `tests/it` target of `soos-gui` (GitHub #671, ADR
//! 2026-12-18 "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries"):
//! one copy of each helper for every suite of the target, which imports it as
//! `use crate::common;` or `use crate::common::<name>;`.
//!
//! Bounded polling (GitHub #280): a fixed sleep or a tight poll bound before an assertion
//! guesses how long a background thread needs, which fails on a loaded host. Tests instead
//! poll the observable condition with a generous upper bound and then run their original,
//! unchanged assertion: a condition that never becomes true within the bound still fails that
//! assertion.

#![allow(
    dead_code,
    reason = "Shared test helpers: each suite of the target uses the items it needs"
)]

/// The build-time `SOOS_BINDIR` validation of `crates/gui-onboarding/build.rs`, the code under test of
/// `program_path_tests` (included from outside the tests directory, one copy).
#[path = "../../../gui-onboarding/build_support/bindir.rs"]
pub mod bindir;

/// What the app reads about a PC.
pub mod companion;
/// One page of the interface without a window.
pub mod own_edit;
pub mod page_bench;
pub mod reading;
pub mod sources;
pub mod stamps;

use std::time::{Duration, Instant};

/// Generous upper bound for a background state transition to become observable.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);

/// Interval between two evaluations of the polled condition.
const POLL_INTERVAL: Duration = Duration::from_millis(2);

/// Polls `condition` until it returns `true` or `timeout` elapses.
///
/// Returns the result of the last evaluation. Callers keep their original assertion after the
/// call, so this helper only replaces the fixed wait, never the check itself.
pub fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if condition() {
            return true;
        }
        if start.elapsed() >= timeout {
            return condition();
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
