//! The daemon side of the PIN blind relay of an unlock (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes").
//!
//! `pam_soos.so` collects the PIN and runs the CTAP2 PIN/UV auth protocol 2 key agreement
//! itself; the daemon only forwards ciphertexts between it and the key:
//! 1. [`RelayOpener::open_holding`] finds the plugged key that holds one of the user's
//!    credentials with a silent assertion (`up` false, no PIN: `credProtect` 2 lets the key
//!    answer for an allowed credential). The answer must verify against the public key stored
//!    at enrolment, over a fresh challenge ([`holds_credential`], GitHub #928), before anything
//!    about the PIN is exchanged: another key never spends a PIN retry, and a device that only
//!    echoes a credential id never receives the PIN hash. At most [`MAX_UNLOCK_DEVICES`] keys
//!    are tried, each opened by identity (review MINOR-4). What this cannot detect is a device
//!    that can forward the probe to the genuine key (placed inline, for example) and then
//!    answers with its own key-agreement point: CTAP2 does not authenticate that point.
//! 2. [`PinRelay::key_agreement`] reads the key's key-agreement point (`getKeyAgreement`).
//! 3. [`PinRelay::relay_pin_token`] sends the PAM module's platform point and `pinHashEnc` in
//!    `getPinUvAuthTokenUsingPinWithPermissions` (permission `ga`, rp id `pam://soos`), or
//!    `getPinToken` on a key without token permissions, and returns the encrypted token.
//! 4. The unlock itself is a normal [`Authenticator::get_assertion`] with the PAM module's
//!    `pinUvAuthParam`: the key checks the PIN token and waits for the touch.
//!
//! Only protocol 2 is relayed ([`soos_ctap_pin::RELAY_PROTOCOL`]); a key without it cannot
//! unlock through the relay ([`AuthenticatorError::NoPinRelay`]). Nothing here sees the PIN, its hash or the token in clear, and
//! nothing logs.

use std::path::PathBuf;
use std::time::Instant;

use soos_ctap_pin::{PIN_HASH_ENC_LEN, RELAY_PROTOCOL, SEC1_POINT_LEN, TOKEN_ENC_LEN};
use soos_hwkey::{verify_presence, ChallengeBook, CredentialStore, Purpose, UserName, RP_ID};

use crate::authenticator::{AssertionRequest, Authenticator, AuthenticatorError};
use crate::ctap2::{
    decode_get_info, decode_key_agreement, decode_pin_retries, decode_pin_token, encode_get_info,
    encode_get_key_agreement, encode_get_pin_retries, encode_get_pin_token, AuthenticatorInfo,
    PERMISSION_GET_ASSERTION,
};
use crate::hid_authenticator::HidAuthenticator;
use crate::hidraw::scan;
use crate::random;
use crate::removal_monitor::PRESENCE_CHALLENGE_TTL_MS;
use crate::transport::{HidDevice, HidrawDevice};

/// Most plugged FIDO devices tried for one unlock.
pub const MAX_UNLOCK_DEVICES: usize = 4;

/// The key operations of the relay (implemented by the hidraw key and, in tests, the mock).
pub trait PinRelay: Authenticator {
    /// `authenticatorGetInfo`.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn relay_info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError>;

    /// The PIN retries left (`getPinRetries`); reading them spends none. The daemon refuses to
    /// relay a PIN to a key with too few left (review MAJOR-2 of #817 PR 3).
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn read_pin_retries(&mut self, deadline: Instant) -> Result<u8, AuthenticatorError>;

    /// The key's protocol-2 key-agreement point (SEC1 uncompressed).
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn key_agreement(
        &mut self,
        deadline: Instant,
    ) -> Result<[u8; SEC1_POINT_LEN], AuthenticatorError>;

    /// Relays the PAM module's `platform` point and `pin_hash_enc` and returns the encrypted
    /// PIN token (protocol 2: IV and two blocks). A wrong PIN costs one of the key's retries.
    ///
    /// # Errors
    /// [`AuthenticatorError::PinInvalid`], [`AuthenticatorError::PinBlocked`] and every other
    /// [`AuthenticatorError`].
    fn relay_pin_token(
        &mut self,
        info: &AuthenticatorInfo,
        platform: &[u8; SEC1_POINT_LEN],
        pin_hash_enc: &[u8; PIN_HASH_ENC_LEN],
        deadline: Instant,
    ) -> Result<[u8; TOKEN_ENC_LEN], AuthenticatorError>;
}

/// Whether `info` allows the relay: a PIN is set and protocol 2 is offered.
#[must_use]
pub fn supports_relay(info: &AuthenticatorInfo) -> bool {
    info.client_pin == Some(true) && info.pin_protocols.contains(&RELAY_PROTOCOL)
}

impl<D: HidDevice> PinRelay for HidAuthenticator<D> {
    fn relay_info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        let body = self.call(&encode_get_info(), deadline)?;
        decode_get_info(&body)
    }

    fn read_pin_retries(&mut self, deadline: Instant) -> Result<u8, AuthenticatorError> {
        let body = self.call(&encode_get_pin_retries(RELAY_PROTOCOL)?, deadline)?;
        decode_pin_retries(&body)
    }

    fn key_agreement(
        &mut self,
        deadline: Instant,
    ) -> Result<[u8; SEC1_POINT_LEN], AuthenticatorError> {
        let body = self.call(&encode_get_key_agreement(RELAY_PROTOCOL)?, deadline)?;
        decode_key_agreement(&body)
    }

    fn relay_pin_token(
        &mut self,
        info: &AuthenticatorInfo,
        platform: &[u8; SEC1_POINT_LEN],
        pin_hash_enc: &[u8; PIN_HASH_ENC_LEN],
        deadline: Instant,
    ) -> Result<[u8; TOKEN_ENC_LEN], AuthenticatorError> {
        let scoped = info.pin_uv_auth_token.then_some(PERMISSION_GET_ASSERTION);
        let request = encode_get_pin_token(RELAY_PROTOCOL, platform, pin_hash_enc, scoped)?;
        let body = self.call(&request, deadline)?;
        decode_pin_token(&body)?
            .as_slice()
            .try_into()
            .map_err(|_| AuthenticatorError::Protocol)
    }
}

/// Opens the plugged key that proves it holds one of the user's credentials.
pub trait RelayOpener: Send {
    /// The opened key.
    type Key: PinRelay + Send;

    /// The first plugged key (at most [`MAX_UNLOCK_DEVICES`]) that proves it holds an active
    /// credential of `user` ([`holds_credential`]).
    ///
    /// # Errors
    /// As [`first_holding`], or `Protocol` when the devices cannot be listed.
    fn open_holding(
        &mut self,
        store: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<Self::Key, AuthenticatorError>;
}

/// The production opener: the FIDO hidraw devices under a sysfs class directory.
#[derive(Debug, Clone)]
pub struct HidrawRelayOpener {
    class_dir: PathBuf,
}

impl HidrawRelayOpener {
    /// An opener scanning `class_dir` (normally [`crate::hidraw::SYSFS_HIDRAW`]).
    #[must_use]
    pub fn new(class_dir: PathBuf) -> Self {
        Self { class_dir }
    }
}

/// Does `key` hold an active credential of `user`? A silent assertion over a fresh challenge,
/// verified against the public key in `store`. The counter is checked but not stored: the
/// challenge is used once, and the unlock that follows commits a higher one.
///
/// # Errors
/// The key's answer (`NoCredentials` when it holds none), [`AuthenticatorError::Unproven`] when
/// the answer does not verify, or `Protocol` when the CSPRNG fails.
pub fn holds_credential(
    key: &mut impl Authenticator,
    store: &CredentialStore,
    user: &UserName,
    deadline: Instant,
) -> Result<(), AuthenticatorError> {
    let started = Instant::now();
    let nonce = random::nonce().map_err(|_| AuthenticatorError::Protocol)?;
    let mut book = ChallengeBook::new();
    let issued = book
        .issue(nonce, user, Purpose::Presence, 0, PRESENCE_CHALLENGE_TTL_MS)
        .map_err(|_| AuthenticatorError::Protocol)?;
    let answer = key.get_assertion(
        &AssertionRequest {
            rp_id: RP_ID,
            client_data_hash: issued.client_data_hash,
            allow_list: &store.allow_list(user),
            user_presence: false,
            pin_uv_auth: None,
        },
        deadline,
    )?;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let challenge = book
        .consume(&issued.nonce, elapsed_ms)
        .map_err(|_| AuthenticatorError::Timeout)?;
    verify_presence(store, &challenge, &answer.response())
        .map(|_| ())
        .map_err(|_| AuthenticatorError::Unproven)
}

/// The first of `candidates` that [`holds_credential`] accepts for `user`. At most
/// [`MAX_UNLOCK_DEVICES`] are taken; a refused one is closed before the next is opened.
///
/// # Errors
/// [`AuthenticatorError::NoCredentials`] without a candidate, [`AuthenticatorError::Unproven`]
/// when one did not verify, or the last error met.
pub fn first_holding<K: Authenticator>(
    candidates: impl IntoIterator<Item = Result<K, AuthenticatorError>>,
    store: &CredentialStore,
    user: &UserName,
    deadline: Instant,
) -> Result<K, AuthenticatorError> {
    let mut last = AuthenticatorError::NoCredentials;
    for candidate in candidates.into_iter().take(MAX_UNLOCK_DEVICES) {
        let proved = candidate
            .and_then(|mut key| holds_credential(&mut key, store, user, deadline).map(|()| key));
        match proved {
            Ok(key) => return Ok(key),
            // A device that lied stays the answer, whatever is tried after it.
            Err(_) if last == AuthenticatorError::Unproven => {}
            Err(error) => last = error,
        }
    }
    Err(last)
}

impl RelayOpener for HidrawRelayOpener {
    type Key = HidAuthenticator<HidrawDevice>;

    fn open_holding(
        &mut self,
        store: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<Self::Key, AuthenticatorError> {
        if store.allow_list(user).is_empty() {
            return Err(AuthenticatorError::NoCredentials);
        }
        let devices = scan(&self.class_dir)
            .map_err(|_| AuthenticatorError::Protocol)?
            .devices;
        first_holding(
            devices
                .iter()
                .map(|device| HidAuthenticator::open_verified(&self.class_dir, device, deadline)),
            store,
            user,
            deadline,
        )
    }
}
