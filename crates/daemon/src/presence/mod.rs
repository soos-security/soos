//! Presence auto-unlock of locked local sessions (GitHub #323).
//!
//! While a local, seat-attached session is locked (logind `LockedHint`), the daemon runs the
//! unchanged face pipeline (camera wake, multi-frame PAD consensus, cosine match) for the
//! session owner and asks systemd-logind to unlock the session after a fresh, single-use
//! `Allow`, a fresh logind re-check and a fresh account check (`pam_faillock`, shadow
//! expiry). Every error, unknown state or timeout leaves the session locked; the locker and
//! its PAM password path are never touched.
//!
//! The presence state (`config`, `display`, `period`, `tracker`, `account`, the kill-switch
//! flag files `switch`, the presence constants and `PresenceError`) lives in the Tokio-free
//! crate `soos-presence-core` (GitHub #671, PR 10 of the split and its follow-up) and is
//! re-exported here at its former paths, as is the lost-mode latch at `crate::lost_mode`. What
//! stays here:
//!
//! - [`logind`]: the logind access trait and its zbus implementation (pinned system bus);
//! - [`worker`]: the presence worker (one tick = one decision), with its absence watch
//!   (GitHub #811, `worker/absence_lock.rs`).

#![forbid(unsafe_code)]

pub use soos_presence_core::{account, config, display, period, switch, tracker};
// GitHub #811: the pure absence watch of the maximum security mode.
pub use soos_presence_core::absence_lock;

pub mod logind;
pub mod worker;

// `soos-presence-core` cannot name `soos-vision` (no ONNX Runtime in the presence core, GitHub
// #671): the off value of the presence face distance gate is pinned to the vision one here, at
// compile time.
const _: () = assert!(
    config::PRESENCE_MIN_FACE_RATIO_OFF.to_bits() == soos_vision::MIN_FACE_RATIO_OFF.to_bits(),
    "PRESENCE_MIN_FACE_RATIO_OFF must equal soos_vision::MIN_FACE_RATIO_OFF"
);

pub use soos_presence_core::{
    presence_settle_window, reconnect_backoff, PresenceError, PresenceSettle, ABSENCE_ARM_CAPTURES,
    ACCOUNT_CHECK_TIMEOUT_MS, DBUS_CALL_TIMEOUT_MS, DBUS_CONNECT_TIMEOUT_MS,
    DBUS_RECONNECT_BACKOFF_MAX_MS, DBUS_RECONNECT_BACKOFF_MIN_MS, DEFAULT_DRM_SYSFS_DIR,
    DEFAULT_FAILLOCK_CONF, DEFAULT_FAILLOCK_DENY, DEFAULT_FAILLOCK_DIR,
    DEFAULT_FAILLOCK_FAIL_INTERVAL_S, DEFAULT_FAILLOCK_UNLOCK_TIME_S, DEFAULT_KILL_SWITCH_DIR,
    DEFAULT_PAM_CONF, DEFAULT_PAM_DIRS, DEFAULT_SHADOW_PATH, GLOBAL_DISABLE_FLAG,
    LOCK_POLL_INTERVAL_MS, MAX_ALLOW_TO_UNLOCK_MS, MAX_DRM_CONNECTORS, MAX_FAILLOCK_CONF_BYTES,
    MAX_FAILLOCK_TIME_INTERVAL, MAX_LOGIND_ERROR_LEN, MAX_PAM_DIR_ENTRIES, MAX_PAM_FILE_BYTES,
    MAX_PRESENCE_SEAT_SESSIONS, MAX_SHADOW_BYTES, MAX_SHADOW_LINES, MAX_SYSFS_ATTR_BYTES,
    MAX_TALLY_BYTES, MAX_TRACKED_LOCKED_SESSIONS, MAX_USER_NAME_LEN, PRESENCE_DISABLE_FLAG,
    PRESENCE_RESERVED_ATTEMPTS, PRESENCE_WAKE_SETTLE_MS, SYSTEM_BUS_ADDRESS, TALLY_RECORD_BYTES,
    TALLY_STATUS_VALID, UNLOCK_CONFIRM_TIMEOUT_MS, VENDOR_FAILLOCK_CONF,
};
