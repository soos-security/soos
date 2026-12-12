//! The daemon side of the PIN blind relay of an unlock (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes").
//!
//! `pam_soos.so` collects the PIN and runs the CTAP2 PIN/UV auth protocol 2 key agreement
//! itself; the daemon only forwards ciphertexts between it and the key:
//! 1. [`RelayOpener::open_holding`] finds the plugged key that holds one of the user's
//!    credentials with a silent assertion (`up` false, no PIN: `credProtect` 2 lets the key
//!    answer for an allowed credential), so a PIN is never sent to another key, whose retry
//!    counter it would spend. At most [`MAX_UNLOCK_DEVICES`] keys are tried, each opened by
//!    identity (review MINOR-4).
//! 2. [`PinRelay::key_agreement`] reads the key's key-agreement point (`getKeyAgreement`).
//! 3. [`PinRelay::relay_pin_token`] sends the PAM module's platform point and `pinHashEnc` in
//!    `getPinUvAuthTokenUsingPinWithPermissions` (permission `ga`, rp id `pam://soos`), or
//!    `getPinToken` on a key without token permissions, and returns the encrypted token.
//! 4. The unlock itself is a normal [`Authenticator::get_assertion`] with the PAM module's
//!    `pinUvAuthParam`: the key checks the PIN token and waits for the touch.
//!
//! Only protocol 2 is relayed ([`soos_ctap_pin::RELAY_PROTOCOL`]); a key without it cannot
//! unlock through the relay. Nothing here sees the PIN, its hash or the token in clear, and
//! nothing logs.

use std::path::PathBuf;
use std::time::Instant;

use soos_ctap_pin::{PIN_HASH_ENC_LEN, RELAY_PROTOCOL, SEC1_POINT_LEN, TOKEN_ENC_LEN};
use soos_hwkey::RP_ID;

use crate::authenticator::{AssertionRequest, Authenticator, AuthenticatorError};
use crate::ctap2::{
    decode_get_info, decode_key_agreement, decode_pin_retries, decode_pin_token, encode_get_info,
    encode_get_key_agreement, encode_get_pin_retries, encode_get_pin_token, AuthenticatorInfo,
    PERMISSION_GET_ASSERTION,
};
use crate::hid_authenticator::HidAuthenticator;
use crate::hidraw::scan;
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

/// Opens the plugged key that holds one of the user's credentials.
pub trait RelayOpener: Send {
    /// The opened key.
    type Key: PinRelay + Send;

    /// The first plugged key (at most [`MAX_UNLOCK_DEVICES`]) that answers a silent assertion
    /// for `allow_list`.
    ///
    /// # Errors
    /// [`AuthenticatorError::NoCredentials`] when no plugged key holds a credential, or the
    /// last error met.
    fn open_holding(
        &mut self,
        allow_list: &[&[u8]],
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

/// A silent assertion: does `key` hold one of `allow_list`?
///
/// # Errors
/// The key's answer (`NoCredentials` when it holds none), or `Protocol` when the CSPRNG fails.
pub fn holds_credential(
    key: &mut impl Authenticator,
    allow_list: &[&[u8]],
    deadline: Instant,
) -> Result<(), AuthenticatorError> {
    let mut client_data_hash = [0u8; 32];
    getrandom::fill(&mut client_data_hash).map_err(|_| AuthenticatorError::Protocol)?;
    key.get_assertion(
        &AssertionRequest {
            rp_id: RP_ID,
            client_data_hash,
            allow_list,
            user_presence: false,
            pin_uv_auth: None,
        },
        deadline,
    )
    .map(|_| ())
}

impl RelayOpener for HidrawRelayOpener {
    type Key = HidAuthenticator<HidrawDevice>;

    fn open_holding(
        &mut self,
        allow_list: &[&[u8]],
        deadline: Instant,
    ) -> Result<Self::Key, AuthenticatorError> {
        if allow_list.is_empty() {
            return Err(AuthenticatorError::NoCredentials);
        }
        let devices = scan(&self.class_dir)
            .map_err(|_| AuthenticatorError::Protocol)?
            .devices;
        let mut last = AuthenticatorError::NoCredentials;
        for device in devices.iter().take(MAX_UNLOCK_DEVICES) {
            let mut key = match HidAuthenticator::open_verified(&self.class_dir, device, deadline) {
                Ok(key) => key,
                Err(error) => {
                    last = error;
                    continue;
                }
            };
            match holds_credential(&mut key, allow_list, deadline) {
                Ok(()) => return Ok(key),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}
