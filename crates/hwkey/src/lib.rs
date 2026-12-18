//! Pure logic of the soos physical security key (GitHub #817; ADR 2026-12-12 "Physical Security
//! Key Unlock (FIDO2) and Lock on Removal"; `Docs/HWKEY_CRATE.md`).
//!
//! - [`ids`]: bounded identifiers ([`KeyId`], [`UserName`], [`Label`], [`CredentialId`],
//!   [`PublicKey`]); credential material never appears in `Debug` output.
//! - [`record`]: [`CredentialRecord`] and the [`CredentialStore`] rules (bounds, duplicates,
//!   revocation) with its strict canonical text codec; the file I/O lives in
//!   `soos-hwkey-adapter`.
//! - [`challenge`]: [`ChallengeBook`], single-use expiring nonces bound to a user and a
//!   [`Purpose`], and the `clientDataHash` the authenticator signs.
//! - [`assertion`]: FIDO2 ES256 assertion verification ([`verify_unlock`] requires the touch and
//!   the PIN; [`verify_presence`] only proves the key is plugged in and can never unlock).
//! - [`pad`]: the plain-stick rotating pad with clone detection (allowed only with the face);
//!   only a [`CommittedStick`] (the next pad confirmed on the stick) reaches [`decide`].
//! - [`mode`]: the [`KeyPolicy`] and the mode decision [`decide`]; off by default, and off is
//!   exactly today's face-only verdict.
//! - [`removal`]: [`RemovalWatch`], the lock-on-removal machine (fires once, never unlocks).
//!
//! No I/O, no clock (callers pass monotonic milliseconds), no randomness (callers pass random
//! bytes), no thread, no logging. Every error maps to "not unlocked", never to success.

#![forbid(unsafe_code)]

pub mod assertion;
pub mod challenge;
mod hex;
pub mod ids;
pub mod mode;
pub mod pad;
pub mod record;
pub mod removal;

pub use assertion::{
    rp_id_hash, verify_presence, verify_unlock, AssertionError, AssertionResponse, CommittedUnlock,
    PresenceProof, UnlockProof, ASSERTION_AUTH_DATA_LEN, FLAG_AT, FLAG_ED, FLAG_UP, FLAG_UV,
    MAX_SIGNATURE_BYTES, RP_ID,
};
pub use challenge::{
    Challenge, ChallengeBook, ChallengeError, IssuedChallenge, Nonce, Purpose,
    MAX_CHALLENGE_TTL_MS, MAX_OUTSTANDING_CHALLENGES, NONCE_BYTES,
};
pub use ids::{
    CredentialId, IdError, KeyId, Label, PublicKey, UserName, VolumeId, KEY_ID_BYTES,
    MAX_CREDENTIAL_ID_BYTES, MAX_LABEL_LEN, MAX_USER_NAME_LEN, MAX_VOLUME_ID_LEN, PUBLIC_KEY_BYTES,
};
pub use mode::{
    decide, face_only_verdict, FaceOutcome, KeyFactor, KeyMode, KeyPolicy, PolicyError,
    RefuseReason, Verdict, KEY_MIN_PIN_RETRIES, KEY_MODE_MIN_TIMEOUT_MS,
};
pub use pad::{
    decode_stick_pad, encode_stick_pad, CommittedStick, PadError, PadProof, PadSecret, StickPad,
    MAX_PAD_FILE_LEN, PAD_FILE_HEADER, PAD_HISTORY,
};
pub use record::{
    CredentialRecord, CredentialStore, KeyKind, KeyListing, KeyStatus, StoreError,
    MAX_KEYS_PER_USER, MAX_RECORDS, MAX_STORE_BYTES, STORE_HEADER,
};
pub use removal::{DeviceState, RemovalAction, RemovalWatch, REMOVAL_CONFIRM_POLLS};
