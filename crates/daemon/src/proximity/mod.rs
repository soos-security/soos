//! BLE proximity token of the root daemon (GitHub #682 and #683; ADR 2026-12-12 "BLE Proximity
//! Token Foundation" item (5), ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store" and
//! ADR 2026-12-12 "Proximity Gate and Walk-Away Lock").
//!
//! - [`adapter`]: the [`BluezAdapter`] seam (mocked in tests, `AI/MOCK_STRATEGY.md`) and
//!   [`BluezError`];
//! - [`bluez`]: [`ZbusBluez`], the production backend on the pinned system bus;
//! - [`monitor`]: [`ProximityMonitor`], which runs every adapter call under a deadline and feeds
//!   the pure `soos_proximity::ProximityMachine` (a call past its deadline gives `Uncertain`);
//! - [`store`]: [`PairingStore`], the root-owned `0600` record under [`PROXIMITY_DIR`];
//! - [`gatt_link`]: [`keep_link`], the GATT profile application that makes BlueZ keep an LE-only
//!   link to the phone while tap unlock runs (GitHub #917; the daemon never calls
//!   `Device1.Connect`);
//! - [`gate`]: [`ProximityGate`], the shared handle the dispatcher and the presence worker ask;
//! - [`locker`]: [`SessionLocker`], the walk-away lock action (logind `LockSession`);
//! - [`runner`]: [`ProximityRunner`], the polling task that feeds the gate and the walk-away lock;
//! - [`status_file`]: the runtime status file read by `soos-admin`;
//! - [`tap_unlock`]: [`TapUnlockDriver`], tap to unlock with the paired phone (GitHub #684, off
//!   by default: built only with `[proximity] tap_unlock = true`).
//! - [`tap_notice`]: [`TapNoticeBoard`], the record of accepted tap unlocks that `soos-remote`
//!   reads for the activity notice (GitHub #684; exists only with tap unlock on).
//! - [`unlock_arbiter`]: [`UnlockArbiterBoard`], the rate limit shared by the tap unlock and the
//!   remote unlock (GitHub #684, owner decision of 2026-12-23; exists only with tap unlock on).
//!
//! Off by default (`[proximity] gate = "off"`, `walk_away_lock = false`): the runner is started
//! only when one of them is enabled and a phone is paired. The gate only ever refuses; proximity
//! alone never unlocks. Bluetooth off, missing or broken ignores the gate (owner decision of
//! 2026-12-12), logged once per change and shown in the status. No address, RSSI value or key
//! is ever logged.

pub mod adapter;
pub mod bluez;
pub mod gate;
pub mod gatt_link;
pub mod locker;
pub mod monitor;
pub mod runner;
pub mod status_file;
pub mod store;
pub mod tap_notice;
pub mod tap_unlock;
pub mod unlock_arbiter;

pub use adapter::{BluezAdapter, BluezError};
pub use bluez::ZbusBluez;
pub use gate::{ProximityGate, GATE_STALE_AFTER_MS};
pub use gatt_link::keep_link;
pub use locker::{LockFailure, SessionLocker};
pub use monitor::{health_of, ProximityMonitor, UNAVAILABLE_AFTER_FAILURES};
pub use runner::{
    supervise_runner, HealthNotice, ProximityRunner, StepReport, PROXIMITY_POLL_INTERVAL_MS,
    WALK_AWAY_LOCK_TIMEOUT_MS,
};
pub use status_file::{remove_status, write_status, STATUS_FILE, STATUS_FILE_MODE};
pub use store::{
    PairingStore, StoreError, PAIRING_FILE, PAIRING_FILE_MODE, PROXIMITY_DIR, PROXIMITY_DIR_MODE,
};
pub use tap_notice::{
    TapNoticeBoard, TapNoticeDesk, TAP_NOTICE_MAX_REQUESTS_PER_SEC, TAP_NOTICE_MAX_TRACKED_UIDS,
    TAP_NOTICE_RATE_WINDOW_NS,
};
pub use tap_unlock::{
    random_nonce, random_pc_id, select_tap_session, P256Verifier, SeatLock, TapSessions, TapStep,
    TapTransport, TapUnlockDriver, MAX_TAP_ANSWER_LEN, TAP_CALL_TIMEOUT_MS, TAP_ISSUE_INTERVAL_MS,
    TAP_LOGIND_TIMEOUT_MS, TAP_POLL_INTERVAL_MS,
};
pub use unlock_arbiter::UnlockArbiterBoard;

/// Upper bound of one BlueZ call (connect, discovery start or RSSI read). A caller-supplied
/// deadline is clamped to it; expiry is an adapter failure, so the state reads `Uncertain`.
pub const BLUEZ_CALL_TIMEOUT_MS: u64 = 500;

/// Lower bound of a caller-supplied deadline (a zero deadline would fail every call).
pub const MIN_BLUEZ_CALL_TIMEOUT_MS: u64 = 10;
