//! Strobe timing of the alarm lights (spec Part S, Q9): three flashes of 60 ms on and 60 ms
//! off, then a 400 ms pause; a 760 ms period. PR 1 adds no light code; this is the seam.

use std::time::Duration;

use crate::{STROBE_FLASHES_PER_BURST, STROBE_FLASH_OFF_MS, STROBE_FLASH_ON_MS, STROBE_PERIOD_MS};

/// Whether the light is on `elapsed` after the start: `p = elapsed_ms % 760`, on iff
/// `p < 360 && p % 120 < 60`.
#[must_use]
pub fn strobe_on(elapsed: Duration) -> bool {
    let flash_cycle = STROBE_FLASH_ON_MS.saturating_add(STROBE_FLASH_OFF_MS);
    let burst = STROBE_FLASHES_PER_BURST.saturating_mul(flash_cycle);
    let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let p = elapsed_ms.checked_rem(STROBE_PERIOD_MS).unwrap_or(0);
    p < burst && p.checked_rem(flash_cycle).unwrap_or(0) < STROBE_FLASH_ON_MS
}

/// The step table of every reader (spec §3.6): `(on, ms)` pairs; the strobe
/// `[(on,60),(off,60),(on,60),(off,60),(on,60),(off,460)]` built from the strobe constants, or
/// the 1 Hz reduced pulse `[(on,500),(off,500)]`.
///
/// Phase 2 (TDD Red) stub of GitHub #743 part 3.
#[must_use]
pub fn steps(_reduced: bool) -> &'static [(bool, u64)] {
    &[]
}
