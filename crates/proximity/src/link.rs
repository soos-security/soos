//! The LE link decision of the tap path (GitHub #917; ADR 2026-12-24 "LE-Only Proximity Link
//! Through a BlueZ GATT Profile").
//!
//! `org.bluez.Device1.Connect` is the "connect everything" call: BlueZ 5.86 `dev_connect()`
//! (`src/device.c` lines 2816–2830) picks the BR/EDR bearer, and connects every classic profile
//! (A2DP, HFP, AVRCP), when the LE link of a dual-mode phone is up, and a cold call ties and
//! picks BR/EDR too (`select_conn_bearer()`, lines 2660–2706). soos therefore never calls it: the
//! daemon registers a GATT profile for the soos service, BlueZ marks the bonded phone for kernel
//! auto-connect (LE only), and the tap path uses the link only when BlueZ reports it up.

/// What the tap path does before a GATT call to the paired phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStep {
    /// BlueZ reports the phone connected: use the GATT path. `ServicesResolved` is not
    /// consulted: BlueZ resets it whenever either bearer drops (`src/device.c` line 3939) and may
    /// leave it false on a working LE link; a GATT call on a link that is down fails on its own.
    Use,
    /// Not connected, or the state is unknown: fail the step, never connect; BlueZ's LE
    /// auto-connect brings the link back and the next challenge tries again.
    Wait,
}

/// The step for the `Device1` property `Connected` (`None` when absent or not a boolean). Only
/// `Some(true)` gives [`LinkStep::Use`].
#[must_use]
pub const fn link_step(connected: Option<bool>) -> LinkStep {
    match connected {
        Some(true) => LinkStep::Use,
        Some(false) | None => LinkStep::Wait,
    }
}
