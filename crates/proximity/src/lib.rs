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
//!   the daemon's `PairingStore`).
//! - [`gate`]: the proximity gate decision of #683 ([`decide`]); Bluetooth off, missing or broken
//!   ignores the gate (owner decision of 2026-12-12).
//! - [`walk_away`]: [`WalkAwayTimer`], the one-shot walk-away lock timer of #683.
//! - [`status`]: the canonical text form of the daemon's runtime status record.
//!
//! `std` only: no I/O, no clock (callers pass monotonic milliseconds), no thread, no logging.
//! Proximity alone never unlocks anything: the state only ever removes rights (ADR).

#![forbid(unsafe_code)]

pub mod challenge;
pub mod config;
pub mod device;
pub mod filter;
pub mod gate;
pub mod machine;
pub mod record;
pub mod status;
pub mod walk_away;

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
pub use machine::{ProximityMachine, ProximityState, Transition, TransitionCause};
pub use record::{decode_record, encode_record, RecordError, MAX_RECORD_LEN, RECORD_HEADER};
pub use status::{
    decode_status, encode_status, RuntimeStatus, StatusError, MAX_STATUS_LEN, STATUS_HEADER,
};
pub use walk_away::{
    WalkAwayTimer, DEFAULT_WALK_AWAY_DELAY_S, MAX_WALK_AWAY_DELAY_S, MIN_WALK_AWAY_DELAY_S,
};
