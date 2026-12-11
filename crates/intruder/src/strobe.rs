//! Strobe timing of the alarm lights (spec Part S, Q9): three flashes of 60 ms on and 60 ms
//! off, then a 400 ms pause; a 760 ms period. PR 1 adds no light code; this is the seam.
//!
//! TDD red phase: [`strobe_on`] is deliberately incomplete.

use std::time::Duration;

/// Whether the light is on `elapsed` after the start: `p = elapsed_ms % 760`, on iff
/// `p < 360 && p % 120 < 60`.
#[must_use]
pub fn strobe_on(elapsed: Duration) -> bool {
    // TDD red stub.
    let _ = elapsed;
    false
}
