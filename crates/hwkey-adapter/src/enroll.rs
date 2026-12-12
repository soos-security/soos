//! Enrolment of a FIDO2 key (`soos-admin key enroll`; ADR 2026-12-12 "Physical Security Key
//! Transport and Enrolment").
//!
//! The order is fixed so that a refused enrolment stores nothing and touches the key as late
//! as possible:
//! 1. the store rules are checked first (full store, too many keys, duplicate label);
//! 2. `authenticatorGetInfo`: the key must have a PIN set and support `credProtect`;
//! 3. a random key id and a random enrolment challenge are drawn;
//! 4. the PIN token is obtained (CTAP2 PIN/UV auth protocol 2, or 1 on older keys) in this
//!    root process, and the `pinUvAuthParam` of the challenge is computed;
//! 5. `authenticatorMakeCredential` with rp `pam://soos`, ES256, `credProtect` 2, not
//!    resident: the owner touches the key;
//! 6. the answer must carry the soos `rpIdHash`, UP, UV and `credProtect` 2;
//! 7. the record is written through the store file (atomic, under its lock), which refuses a
//!    duplicate credential.
//!
//! Nothing here prints or logs the credential id, the public key or the PIN; errors are fixed
//! reason classes.

use std::time::Instant;

use sha2::{Digest, Sha256};
use soos_hwkey::{CredentialRecord, KeyId, Label, StoreError, UserName};

use crate::authenticator::{AuthenticatorError, PinUvAuthParam};
use crate::ctap2::{
    AuthenticatorInfo, MadeCredential, MakeCredentialRequest, PERMISSION_MAKE_CREDENTIAL,
};
use crate::pin_protocol::Pin;
use crate::random;
use crate::store_file::{CredentialStoreFile, StoreFileError};

/// Domain separation of the enrolment challenge.
const ENROLL_DOMAIN: &[u8] = b"soos-hwkey-enroll-v1\0";

/// The key operations enrolment needs (implemented by the hidraw authenticator and, in
/// tests, by the mock).
pub trait CredentialMaker {
    /// `authenticatorGetInfo`.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError>;

    /// Obtains a PIN token scoped to `permissions` with `pin` and returns the
    /// `pinUvAuthParam` of `client_data_hash`. A wrong PIN costs one of the key's retries.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`] (wrong PIN, blocked PIN, removed key, timeout).
    fn pin_uv_auth_param(
        &mut self,
        info: &AuthenticatorInfo,
        pin: &Pin,
        permissions: u8,
        client_data_hash: &[u8; 32],
        deadline: Instant,
    ) -> Result<PinUvAuthParam, AuthenticatorError>;

    /// `authenticatorMakeCredential` (the owner touches the key).
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn make_credential(
        &mut self,
        request: &MakeCredentialRequest<'_>,
        deadline: Instant,
    ) -> Result<MadeCredential, AuthenticatorError>;
}

/// A refused enrolment; nothing was stored. Carries no credential material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnrollError {
    /// The store refused before the key was used, or while writing.
    #[error("{0}")]
    Store(StoreFileError),
    /// The key has no PIN support.
    #[error("the key does not support a PIN (a FIDO2 key with a PIN is required)")]
    NoPinSupport,
    /// The key supports a PIN but none is set.
    #[error("the key has no PIN set: set one first (for example with the key vendor's tool)")]
    NoPinSet,
    /// The key does not support `credProtect`.
    #[error("the key does not support credProtect (a CTAP 2.1 key is required)")]
    NoCredProtect,
    /// The key's answer did not confirm the touch, the PIN and `credProtect` 2.
    #[error("the key's answer does not meet the enrolment policy (touch, PIN, credProtect 2)")]
    PolicyNotMet,
    /// The key or the transport refused.
    #[error("{0}")]
    Authenticator(AuthenticatorError),
    /// The CSPRNG failed.
    #[error("random source failed")]
    Random,
}

impl From<AuthenticatorError> for EnrollError {
    fn from(error: AuthenticatorError) -> Self {
        Self::Authenticator(error)
    }
}

impl From<StoreFileError> for EnrollError {
    fn from(error: StoreFileError) -> Self {
        Self::Store(error)
    }
}

/// What to enrol.
#[derive(Debug, Clone, Copy)]
pub struct EnrollRequest<'a> {
    /// The account the key unlocks.
    pub user: &'a UserName,
    /// The owner's label (unique per user).
    pub label: &'a Label,
}

/// `SHA-256(domain || len(user) || user || key id || nonce)`.
fn enrol_client_data_hash(user: &UserName, key_id: &KeyId, nonce: &[u8; 32]) -> [u8; 32] {
    let name = user.as_str().as_bytes();
    let mut hasher = Sha256::new();
    hasher.update(ENROLL_DOMAIN);
    hasher.update([u8::try_from(name.len()).unwrap_or(u8::MAX)]);
    hasher.update(name);
    hasher.update(key_id.as_bytes());
    hasher.update(nonce);
    hasher.finalize().into()
}

/// Enrols the key behind `maker` for `request.user`; `before_touch` runs right before the
/// key waits for the touch (the CLI prints its prompt there). Returns the new key id.
///
/// # Errors
/// Every [`EnrollError`]; on any error nothing is stored.
pub fn enroll(
    store: &CredentialStoreFile,
    request: EnrollRequest<'_>,
    maker: &mut impl CredentialMaker,
    pin: &Pin,
    deadline: Instant,
    before_touch: impl FnOnce(),
) -> Result<KeyId, EnrollError> {
    store
        .load()?
        .can_enroll(request.user, request.label)
        .map_err(|e| EnrollError::Store(StoreFileError::Store(e)))?;
    let info = maker.info(deadline)?;
    match info.client_pin {
        None => return Err(EnrollError::NoPinSupport),
        Some(false) => return Err(EnrollError::NoPinSet),
        Some(true) => {}
    }
    if !info.cred_protect {
        return Err(EnrollError::NoCredProtect);
    }
    let key_id = random::key_id().map_err(|_| EnrollError::Random)?;
    let nonce = random::nonce().map_err(|_| EnrollError::Random)?;
    let client_data_hash = enrol_client_data_hash(request.user, &key_id, nonce.as_bytes());
    let param = maker.pin_uv_auth_param(
        &info,
        pin,
        PERMISSION_MAKE_CREDENTIAL,
        &client_data_hash,
        deadline,
    )?;
    before_touch();
    let made = maker.make_credential(
        &MakeCredentialRequest {
            client_data_hash,
            user_id: key_id.as_bytes(),
            user_name: request.user.as_str(),
            pin_uv_auth: &param,
        },
        deadline,
    )?;
    if !made.meets_enrolment_policy() {
        return Err(EnrollError::PolicyNotMet);
    }
    let record = CredentialRecord::fido2(
        key_id,
        request.user.clone(),
        request.label.clone(),
        made.credential_id,
        made.public_key,
        made.sign_count,
    );
    store.update(|s| s.enroll(record))?;
    Ok(key_id)
}

/// Maps a store refusal for messages (`DuplicateCredential` means this key is already
/// enrolled).
#[must_use]
pub fn is_duplicate_key(error: &EnrollError) -> bool {
    matches!(
        error,
        EnrollError::Store(StoreFileError::Store(StoreError::DuplicateCredential))
    )
}
