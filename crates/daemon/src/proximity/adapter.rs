//! The BlueZ seam of the proximity monitor. Production: [`super::ZbusBluez`]; tests: a scripted
//! double (`AI/MOCK_STRATEGY.md` "Proximity Token Doubles").

use std::future::Future;

use soos_proximity::IdentityAddress;

/// A BlueZ access failure. Every variant means "adapter unavailable" to the monitor (fail
/// closed: the state reads `Uncertain`). Carries no address, RSSI value or bus message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BluezError {
    /// The system bus could not be reached, or the connection broke.
    #[error("system bus unavailable")]
    BusUnavailable,
    /// A call exceeded its deadline.
    #[error("bluez call timed out")]
    Timeout,
    /// No Bluetooth adapter is known to BlueZ.
    #[error("bluetooth adapter missing")]
    AdapterMissing,
    /// The adapter is powered off or not ready.
    #[error("bluetooth adapter powered off")]
    PoweredOff,
    /// A reply did not have the expected shape.
    #[error("bluez reply malformed")]
    Malformed,
    /// BlueZ answered with another error.
    #[error("bluez call failed")]
    Call,
}

/// Mockable BlueZ access. Implementations need not bound their calls: the monitor runs each
/// one under its deadline, so a call that never answers costs at most that deadline.
pub trait BluezAdapter: Send + Sync + 'static {
    /// Opens the system-bus connection when none is held (no-op when one is).
    fn connect(&self) -> impl Future<Output = Result<(), BluezError>> + Send;

    /// Starts LE discovery filtered on the bonded device's identity address, so BlueZ keeps
    /// its `RSSI` property fresh.
    fn start_discovery(
        &self,
        address: &IdentityAddress,
    ) -> impl Future<Output = Result<(), BluezError>> + Send;

    /// The current RSSI of the bonded device in dBm; `Ok(None)` when BlueZ has no reading (the
    /// device is not in range of discovery), which is silence, not a failure.
    fn device_rssi(
        &self,
        address: &IdentityAddress,
    ) -> impl Future<Output = Result<Option<i16>, BluezError>> + Send;
}
