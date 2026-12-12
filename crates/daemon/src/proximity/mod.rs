//! BLE proximity token adapter of the root daemon (GitHub #682 second slice; ADR 2026-12-12
//! "BLE Proximity Token Foundation" item (5) and ADR 2026-12-12 "BLE Proximity Adapter Seam and
//! Pairing Store").
//!
//! - [`adapter`]: the [`BluezAdapter`] seam (mocked in tests, `AI/MOCK_STRATEGY.md`) and
//!   [`BluezError`];
//! - [`bluez`]: [`ZbusBluez`], the production backend on the pinned system bus;
//! - [`monitor`]: [`ProximityMonitor`], which runs every adapter call under a deadline and feeds
//!   the pure `soos_proximity::ProximityMachine` (a call past its deadline gives `Uncertain`);
//! - [`store`]: [`PairingStore`], the root-owned `0600` record under [`PROXIMITY_DIR`].
//!
//! Not wired: nothing in the daemon starts the monitor or reads its state yet, so the proximity
//! gate is off and never part of an unlock decision (invariant PXY21). Proximity alone never
//! unlocks. No address, RSSI value or key is ever logged.

pub mod adapter;
pub mod bluez;
pub mod monitor;
pub mod store;

pub use adapter::{BluezAdapter, BluezError};
pub use bluez::ZbusBluez;
pub use monitor::ProximityMonitor;
pub use store::{
    PairingStore, StoreError, PAIRING_FILE, PAIRING_FILE_MODE, PROXIMITY_DIR, PROXIMITY_DIR_MODE,
};

/// Upper bound of one BlueZ call (connect, discovery start or RSSI read). A caller-supplied
/// deadline is clamped to it; expiry is an adapter failure, so the state reads `Uncertain`.
pub const BLUEZ_CALL_TIMEOUT_MS: u64 = 500;

/// Lower bound of a caller-supplied deadline (a zero deadline would fail every call).
pub const MIN_BLUEZ_CALL_TIMEOUT_MS: u64 = 10;
