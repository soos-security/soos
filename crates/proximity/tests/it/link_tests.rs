//! PLE1–PLE3: the LE link decision of the tap path (GitHub #917, ADR 2026-12-24 "LE-Only
//! Proximity Link Through a BlueZ GATT Profile"). The tap path never calls `Device1.Connect`:
//! BlueZ's LE auto-connect, armed by the daemon's GATT profile, brings the link up.

use soos_proximity::{link_step, LinkStep};

/// PLE1: the full truth table of `link_step`.
#[test]
fn test_ple1_truth_table() {
    assert_eq!(link_step(Some(true)), LinkStep::Use);
    assert_eq!(link_step(Some(false)), LinkStep::Wait);
    assert_eq!(link_step(None), LinkStep::Wait);
}

/// PLE2: the decision has exactly two outcomes and none of them connects: a link that is down
/// or unknown fails the step closed.
#[test]
fn test_ple2_no_connect_outcome() {
    for connected in [None, Some(false), Some(true)] {
        match link_step(connected) {
            LinkStep::Use => assert_eq!(connected, Some(true)),
            LinkStep::Wait => assert_ne!(connected, Some(true)),
        }
    }
}

/// PLE3: a connected device always goes to the GATT path (BlueZ may leave `ServicesResolved`
/// false on a working LE link after a BR/EDR drop, `src/device.c` line 3939, so it is not
/// consulted); the decision is a `const fn` (no I/O, no state).
#[test]
fn test_ple3_connected_goes_to_gatt() {
    const UP: LinkStep = link_step(Some(true));
    assert_eq!(UP, LinkStep::Use);
    let step = LinkStep::Wait;
    let copy = step;
    assert_eq!(format!("{step:?}"), format!("{copy:?}"));
}
