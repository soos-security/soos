//! Pure logic of the soos BLE proximity token (GitHub #682, part A of the proximity epic #681;
//! ADR 2026-12-12 "BLE Proximity Token Foundation"; `Docs/PROXIMITY_CRATE.md`).
//!
//! - [`device`]: bounded paired-device types ([`PairedDevice`]); the identity address and the
//!   public key never appear in `Debug` output.
//! - [`config`]: validated thresholds, hysteresis, dwell times and absence timeout.
//! - [`filter`]: [`RssiFilter`], a moving median over a bounded window.
//! - [`machine`]: [`ProximityMachine`], the `Near` / `Uncertain` / `Away` state machine driven
//!   by time-stamped samples, the absence of samples and adapter failures.
//! - [`challenge`]: the signed challenge wire format of sub-issue C (#684), fixed early.
//! - [`record`]: the canonical text form of the pairing record the daemon stores (I/O stays in
//!   the daemon's `PairingStore`); v2 adds the calibrated thresholds.
//! - [`calibration`]: per-phone `Near` / `Away` thresholds from desk samples at pairing.
//! - [`gatt`]: the phone contract (service and public-key characteristic UUIDs).
//! - [`gatt_profile`]: the BlueZ GATT profile application of the LE-only link of #917: the static
//!   dispatch table of the one exported `org.bluez.GattProfile1` object and the bounded
//!   re-registration schedule ([`gatt_profile::Registrar`]).
//! - [`gate`]: the proximity gate decision of #683 ([`decide`]); Bluetooth off, missing or broken
//!   ignores the gate (owner decision of 2026-12-12).
//! - [`walk_away`]: [`WalkAwayTimer`], the one-shot walk-away lock timer of #683.
//! - [`tap`]: tap to unlock of #684 ([`TapUnlock`]): challenge issue, bounded replay cache,
//!   rate limit and lockout, and the typed refusals of the phone's signed answer. Off by default
//!   in the daemon; the signature check is the [`SignatureVerifier`] seam.
//! - [`notice`]: [`TapNoticeLedger`], what the daemon tells `soos-remote` about accepted tap
//!   unlocks for the activity notice of #684: a count, the newest time and a short fingerprint
//!   of the phone's device id; one record, nothing secret.
//! - [`arbiter`]: [`UnlockArbiter`], the rate limit shared by the tap unlock and the remote
//!   unlock of #684 (owner decision of 2026-12-23, option A): one 2 s interval per account for
//!   both paths, and a tap lockout that also refuses the remote unlock.
//! - [`link`]: [`link_step`], the LE link decision of the tap path (#917): the link is used only
//!   when BlueZ reports it up; the daemon never calls `Device1.Connect` (it would bring up the
//!   phone's classic profiles), BlueZ's LE auto-connect brings it back.
//! - [`status`]: the canonical text form of the daemon's runtime status record, and the display
//!   labels `soos-admin` and `soos-gui` show for it.
//!
//! `std` only: no I/O, no clock (callers pass monotonic milliseconds), no thread, no logging.
//! Proximity alone never unlocks anything: the state only ever removes rights (ADR); the tap
//! unlock of [`tap`] adds a right only with an explicit tap and a signature of the paired key.

#![forbid(unsafe_code)]

pub mod arbiter;
pub mod calibration;
pub mod challenge;
pub mod config;
pub mod device;
pub mod filter;
pub mod gate;
pub mod gatt;
pub mod gatt_profile;
pub mod link;
pub mod machine;
pub mod notice;
pub mod record;
pub mod status;
pub mod tap;
pub mod walk_away;

pub use arbiter::{RemoteGate, UnlockArbiter, MAX_ARBITER_UIDS, MAX_TAP_UNLOCK_IN_FLIGHT_MS};
pub use calibration::{
    calibrate, CalibrationError, RssiThresholds, AWAY_DBM_MAX, AWAY_DBM_MIN,
    CALIBRATED_HYSTERESIS_DB, MAX_CALIBRATION_SAMPLES, MIN_CALIBRATION_SAMPLES, MIN_DESK_DBM,
    NEAR_DBM_MAX, NEAR_DBM_MIN, NEAR_MARGIN_DB,
};
pub use challenge::{
    ChallengeError, ChallengeSignature, PcId, ProximityChallenge, CHALLENGE_LEN, CHALLENGE_MAGIC,
    CHALLENGE_VERSION, MAX_CHALLENGE_LIFETIME_MS, NONCE_LEN, PC_ID_LEN, SIGNATURE_LEN,
    SIGNING_DOMAIN,
};
pub use config::{
    ConfigError, ProximityConfig, MAX_DWELL_MS, MAX_SAMPLE_TIMEOUT_MS, MAX_WINDOW, MIN_DWELL_MS,
    MIN_HYSTERESIS_DB, MIN_SAMPLE_TIMEOUT_MS, RSSI_MAX_DBM, RSSI_MIN_DBM,
};
pub use device::{
    DeviceError, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, DEVICE_ID_LEN,
    IDENTITY_ADDRESS_LEN, PUBLIC_KEY_LEN,
};
pub use filter::RssiFilter;
pub use gate::{
    decide, AdapterHealth, GateDecision, GateInputs, GateMode, GatePath, IgnoreReason,
    PairingState, RefuseReason,
};
pub use gatt::{
    PROXIMITY_KEY_CHARACTERISTIC_UUID, PROXIMITY_SERVICE_UUID, TAP_CHALLENGE_CHARACTERISTIC_UUID,
    TAP_RESPONSE_CHARACTERISTIC_UUID,
};
pub use link::{link_step, LinkStep};
pub use machine::{ProximityMachine, ProximityState, Transition, TransitionCause};
pub use notice::{phone_fingerprint, TapNoticeLedger, TapNoticeRecord};
pub use record::{
    decode_pairing_record, decode_record, encode_pairing_record, encode_record, PairingRecord,
    RecordError, MAX_RECORD_LEN, RECORD_HEADER, RECORD_HEADER_V2,
};
pub use status::{
    bluetooth_label, decode_status, encode_status, gate_effect, gate_view, pairing_label,
    phone_label, GateView, RuntimeStatus, StatusError, MAX_STATUS_LEN, STATUS_HEADER,
};
pub use tap::{
    SignatureVerifier, TapContext, TapGrant, TapRefusal, TapResponse, TapUnlock,
    MAX_CONSUMED_NONCES, MAX_OUTSTANDING_CHALLENGES, MAX_WITHDRAWN_CHALLENGES,
    MIN_TAP_ATTEMPT_INTERVAL_MS, RESPONSE_LEN, RESPONSE_MAGIC, RESPONSE_VERSION,
    TAP_CHALLENGE_LIFETIME_MS, TAP_LOCKOUT_AFTER_FAILURES, TAP_LOCKOUT_MS,
};
pub use walk_away::{
    WalkAwayTimer, DEFAULT_WALK_AWAY_DELAY_S, MAX_WALK_AWAY_DELAY_S, MIN_WALK_AWAY_DELAY_S,
};
