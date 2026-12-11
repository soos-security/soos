//! Contract of the strobe timing seam (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.2, Part S, Q9; test contract §1b.11 test 13,
//! finding F4; matrix ITA19): on windows `[0,60)`, `[120,180)`, `[240,300)` of a 760 ms period.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::time::Duration;

use soos_intruder::{
    strobe_on, STROBE_BURST_PAUSE_MS, STROBE_FLASHES_PER_BURST, STROBE_FLASH_OFF_MS,
    STROBE_FLASH_ON_MS, STROBE_PERIOD_MS,
};

fn on(ms: u64) -> bool {
    strobe_on(Duration::from_millis(ms))
}

/// ITA19 (test 13): the constants.
#[test]
fn test_ita19_strobe_constants() {
    assert_eq!(
        (
            STROBE_FLASH_ON_MS,
            STROBE_FLASH_OFF_MS,
            STROBE_FLASHES_PER_BURST,
            STROBE_BURST_PAUSE_MS
        ),
        (60, 60, 3, 400)
    );
    assert_eq!(STROBE_PERIOD_MS, 760);
}

/// ITA19 (test 13): the on and off vectors of F4.
#[test]
fn test_ita19_strobe_on_and_off_vectors() {
    for ms in [0, 59, 120, 179, 240, 299, 760, 1000] {
        assert!(on(ms), "on at {ms} ms");
    }
    for ms in [60, 119, 180, 239, 300, 359, 360, 759] {
        assert!(!on(ms), "off at {ms} ms");
    }
}

/// ITA19: exhaustively over two periods, the light is on exactly 180 ms per period, and
/// sub-millisecond time inside a window keeps the window.
#[test]
fn test_ita19_strobe_duty_and_periodicity() {
    let lit = (0..STROBE_PERIOD_MS).filter(|&ms| on(ms)).count();
    assert_eq!(lit, 180);
    for ms in 0..STROBE_PERIOD_MS {
        assert_eq!(on(ms), on(ms + STROBE_PERIOD_MS), "periodic at {ms}");
    }
    assert!(strobe_on(Duration::from_micros(59_999)));
    assert!(!strobe_on(Duration::from_micros(60_000)));
    // A very long elapsed time never panics.
    let _ = strobe_on(Duration::MAX);
}
