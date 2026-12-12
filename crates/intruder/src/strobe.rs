//! Strobe timing of the alarm lights (spec Part S, Q9): three flashes of 60 ms on and 60 ms
//! off, then a 400 ms pause; a 760 ms period. PR 1 adds no light code; this is the seam.

use std::time::Duration;

use crate::{
    STROBE_BURST_PAUSE_MS, STROBE_FLASHES_PER_BURST, STROBE_FLASH_OFF_MS, STROBE_FLASH_ON_MS,
    STROBE_PERIOD_MS,
};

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
#[must_use]
pub fn steps(reduced: bool) -> &'static [(bool, u64)] {
    if reduced {
        &REDUCED_STEPS
    } else {
        &STROBE_STEPS
    }
}

/// The last off step of a burst: the off time of the third flash plus the pause.
const LAST_OFF_MS: u64 = STROBE_FLASH_OFF_MS + STROBE_BURST_PAUSE_MS;

/// The strobe table, built from the strobe constants.
const STROBE_STEPS: [(bool, u64); 6] = [
    (true, STROBE_FLASH_ON_MS),
    (false, STROBE_FLASH_OFF_MS),
    (true, STROBE_FLASH_ON_MS),
    (false, STROBE_FLASH_OFF_MS),
    (true, STROBE_FLASH_ON_MS),
    (false, LAST_OFF_MS),
];

/// The reduced-motion table: a 1 Hz pulse, half on, half off.
const REDUCED_STEPS: [(bool, u64); 2] = [(true, 500), (false, 500)];

// The strobe table sums to the period (one source for every reader).
const _: () = assert!(
    STROBE_FLASHES_PER_BURST == 3
        && STROBE_FLASH_ON_MS * 3 + STROBE_FLASH_OFF_MS * 2 + LAST_OFF_MS == STROBE_PERIOD_MS
);
