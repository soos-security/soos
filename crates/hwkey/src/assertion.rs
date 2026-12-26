//! FIDO2 (CTAP2) assertion verification, ES256 only.
//!
//! The platform is soos itself, not a browser, so there is no `clientDataJSON` and no user
//! handle: the authenticator signs `authenticatorData || clientDataHash`, where the
//! `clientDataHash` comes from the consumed [`Challenge`]. The checks follow WebAuthn L3
//! §7.2 where they apply, in this order: the record (known, active, of this user); the
//! `authenticatorData` length (exactly 37 bytes: no attested data, no extension); `rpIdHash`;
//! UP (the touch) and UV (the PIN) for an unlock; AT and ED clear; a DER signature of at most
//! [`MAX_SIGNATURE_BYTES`] verified with the stored key; the counter rule (when either counter
//! is non-zero the received one must be strictly greater).
//!
//! `soos-web-crypto::webauthn::verify_assertion` is not reused: it verifies a browser
//! ceremony (it requires the `clientDataJSON` bytes and a user handle) and would pull the Web
//! Push stack into the daemon; both share the same RustCrypto `p256` and `sha2` crates.

use std::fmt;

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::challenge::{Challenge, Purpose};
use crate::ids::{KeyId, UserName};
use crate::mode::KeyFactor;
use crate::record::{CredentialRecord, CredentialStore, KeyStatus, Material, StoreError};

/// The relying party id of every soos credential (CTAP2 `rp.id`).
pub const RP_ID: &str = "pam://soos";
/// `rpIdHash` (32) + flags (1) + signCount (4).
pub const ASSERTION_AUTH_DATA_LEN: usize = 37;
/// Longest DER ECDSA P-256 signature.
pub const MAX_SIGNATURE_BYTES: usize = 72;
/// User present (the touch).
pub const FLAG_UP: u8 = 0x01;
/// User verified (the PIN).
pub const FLAG_UV: u8 = 0x04;
/// Attested credential data included.
pub const FLAG_AT: u8 = 0x40;
/// Extension data included.
pub const FLAG_ED: u8 = 0x80;

/// `SHA-256(RP_ID)`.
#[must_use]
pub fn rp_id_hash() -> [u8; 32] {
    Sha256::digest(RP_ID.as_bytes()).into()
}

/// An assertion refused; fixed English reason classes, never a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertionError {
    /// The challenge was issued for the other purpose.
    WrongPurpose,
    /// No FIDO2 key of this user has this credential id.
    UnknownCredential,
    /// The key was revoked.
    Revoked,
    /// The `authenticatorData` is not exactly 37 bytes or has attested data.
    AuthDataMalformed,
    /// The `rpIdHash` is not the soos relying party.
    RpIdMismatch,
    /// The key was not touched (UP clear).
    UserPresenceMissing,
    /// The PIN was not verified (UV clear).
    UserVerificationMissing,
    /// Extension data the platform never asked for.
    UnexpectedExtensions,
    /// Not a bounded DER signature.
    SignatureMalformed,
    /// The signature does not verify.
    SignatureInvalid,
    /// The signature counter did not increase (a cloned or replayed authenticator).
    CounterRegression,
}

impl fmt::Display for AssertionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongPurpose => "challenge purpose mismatch",
            Self::UnknownCredential => "unknown credential",
            Self::Revoked => "key was revoked",
            Self::AuthDataMalformed => "authenticator data malformed",
            Self::RpIdMismatch => "relying party mismatch",
            Self::UserPresenceMissing => "key was not touched",
            Self::UserVerificationMissing => "PIN was not verified",
            Self::UnexpectedExtensions => "unexpected extension data",
            Self::SignatureMalformed => "signature malformed",
            Self::SignatureInvalid => "signature invalid",
            Self::CounterRegression => "signature counter did not increase",
        })
    }
}

impl std::error::Error for AssertionError {}

/// The authenticator's answer to `authenticatorGetAssertion`.
#[derive(Clone, Copy)]
pub struct AssertionResponse<'a> {
    /// The credential id the authenticator used.
    pub credential_id: &'a [u8],
    /// The raw `authenticatorData`.
    pub authenticator_data: &'a [u8],
    /// The DER ECDSA signature.
    pub signature: &'a [u8],
}

impl fmt::Debug for AssertionResponse<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AssertionResponse(<redacted>)")
    }
}

/// A verified unlock (touch and PIN). It reaches [`crate::decide`] only once its counter is
/// committed to the store ([`CredentialStore::commit_unlock`] returns a [`CommittedUnlock`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockProof {
    key_id: KeyId,
    user: UserName,
    sign_count: u32,
}

impl UnlockProof {
    /// The key used.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The user.
    #[must_use]
    pub fn user(&self) -> &UserName {
        &self.user
    }

    /// The received counter (persisted by [`CredentialStore::commit_unlock`]).
    #[must_use]
    pub fn sign_count(&self) -> u32 {
        self.sign_count
    }
}

/// A verified unlock whose counter is committed to the store: the only FIDO2 input
/// [`crate::decide`] accepts (review MINOR-4 of #817). Only
/// [`CredentialStore::commit_unlock`] builds it, so a proof that lost the commit race (counter
/// regression) or whose key was revoked meanwhile never reaches the decision.
#[derive(Debug, PartialEq, Eq)]
pub struct CommittedUnlock {
    key_id: KeyId,
    user: UserName,
}

impl CommittedUnlock {
    /// The key used.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The user.
    #[must_use]
    pub fn user(&self) -> &UserName {
        &self.user
    }

    /// The factor for [`crate::decide`].
    #[must_use]
    pub fn factor(&self) -> KeyFactor<'_> {
        KeyFactor::fido2(&self.user)
    }
}

/// A verified silent presence check: arms the removal lock or picks the key of an unlock (GitHub
/// #928), never unlocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceProof {
    key_id: KeyId,
    sign_count: u32,
}

impl PresenceProof {
    /// The key seen.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The received counter.
    #[must_use]
    pub fn sign_count(&self) -> u32 {
        self.sign_count
    }
}

impl CredentialStore {
    /// Persists the counter of a verified unlock and returns the committed proof that
    /// [`crate::decide`] takes.
    ///
    /// # Errors
    /// [`StoreError::NotFound`], [`StoreError::NotActive`] (revoked meanwhile) or
    /// [`StoreError::CounterRegression`] (another assertion was committed first).
    pub fn commit_unlock(&mut self, proof: &UnlockProof) -> Result<CommittedUnlock, StoreError> {
        self.commit_counter(&proof.key_id, proof.sign_count)?;
        Ok(CommittedUnlock {
            key_id: proof.key_id,
            user: proof.user.clone(),
        })
    }

    /// Persists the counter of a verified presence check.
    ///
    /// # Errors
    /// As [`Self::commit_unlock`].
    pub fn commit_presence(&mut self, proof: &PresenceProof) -> Result<(), StoreError> {
        self.commit_counter(&proof.key_id, proof.sign_count)
    }
}

/// Verifies an unlock assertion: touch (UP) and PIN (UV) required.
///
/// # Errors
/// Every [`AssertionError`].
pub fn verify_unlock(
    store: &CredentialStore,
    challenge: &Challenge,
    response: &AssertionResponse<'_>,
) -> Result<UnlockProof, AssertionError> {
    if challenge.purpose() != Purpose::Unlock {
        return Err(AssertionError::WrongPurpose);
    }
    let (key_id, sign_count) = verify(store, challenge, response, true)?;
    Ok(UnlockProof {
        key_id,
        user: challenge.user().clone(),
        sign_count,
    })
}

/// Verifies a silent presence assertion (no touch, no PIN required).
///
/// # Errors
/// Every [`AssertionError`] but the UP and UV ones.
pub fn verify_presence(
    store: &CredentialStore,
    challenge: &Challenge,
    response: &AssertionResponse<'_>,
) -> Result<PresenceProof, AssertionError> {
    if challenge.purpose() != Purpose::Presence {
        return Err(AssertionError::WrongPurpose);
    }
    let (key_id, sign_count) = verify(store, challenge, response, false)?;
    Ok(PresenceProof { key_id, sign_count })
}

/// The FIDO2 record of `user` holding `credential_id` (constant-time id comparison).
fn find<'a>(
    store: &'a CredentialStore,
    user: &UserName,
    credential_id: &[u8],
) -> Option<&'a CredentialRecord> {
    store.records().iter().find(|r| {
        r.user() == user
            && matches!(&r.material, Material::Fido2 { credential_id: id, .. } if id.matches(credential_id))
    })
}

fn verify(
    store: &CredentialStore,
    challenge: &Challenge,
    response: &AssertionResponse<'_>,
    require_user: bool,
) -> Result<(KeyId, u32), AssertionError> {
    let record = find(store, challenge.user(), response.credential_id)
        .ok_or(AssertionError::UnknownCredential)?;
    if record.status() == KeyStatus::Revoked {
        return Err(AssertionError::Revoked);
    }
    let Material::Fido2 {
        public_key,
        sign_count: stored,
        ..
    } = &record.material
    else {
        return Err(AssertionError::UnknownCredential);
    };
    let auth_data = response.authenticator_data;
    let header: &[u8; ASSERTION_AUTH_DATA_LEN] = auth_data
        .try_into()
        .map_err(|_| AssertionError::AuthDataMalformed)?;
    let (hash, rest) = header.split_at(32);
    if !bool::from(hash.ct_eq(&rp_id_hash())) {
        return Err(AssertionError::RpIdMismatch);
    }
    let (flags, counter) = rest
        .split_first()
        .ok_or(AssertionError::AuthDataMalformed)?;
    if require_user && flags & FLAG_UP == 0 {
        return Err(AssertionError::UserPresenceMissing);
    }
    if require_user && flags & FLAG_UV == 0 {
        return Err(AssertionError::UserVerificationMissing);
    }
    if flags & FLAG_AT != 0 {
        return Err(AssertionError::AuthDataMalformed);
    }
    if flags & FLAG_ED != 0 {
        return Err(AssertionError::UnexpectedExtensions);
    }
    let signature = response.signature;
    if signature.is_empty() || signature.len() > MAX_SIGNATURE_BYTES {
        return Err(AssertionError::SignatureMalformed);
    }
    let parsed = Signature::from_der(signature).map_err(|_| AssertionError::SignatureMalformed)?;
    let key = VerifyingKey::from_sec1_bytes(public_key.as_bytes())
        .map_err(|_| AssertionError::SignatureInvalid)?;
    let mut message = Vec::with_capacity(ASSERTION_AUTH_DATA_LEN.saturating_add(32));
    message.extend_from_slice(auth_data);
    message.extend_from_slice(&challenge.client_data_hash());
    key.verify(&message, &parsed)
        .map_err(|_| AssertionError::SignatureInvalid)?;
    let received = u32::from_be_bytes(
        counter
            .try_into()
            .map_err(|_| AssertionError::AuthDataMalformed)?,
    );
    if (received != 0 || *stored != 0) && received <= *stored {
        return Err(AssertionError::CounterRegression);
    }
    Ok((record.key_id(), received))
}
