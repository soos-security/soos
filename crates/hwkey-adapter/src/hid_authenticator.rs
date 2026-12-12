//! The real authenticator: CTAP2 over a [`CtapHidChannel`] (a hidraw node in production).
//!
//! It implements the [`Authenticator`] seam (`authenticatorGetAssertion`) used by the daemon's
//! presence probe and, later, by the unlock path, and the [`CredentialMaker`] seam used by
//! `soos-admin key enroll` (`authenticatorGetInfo`, the PIN token through PIN/UV auth protocol
//! 2 or 1, and `authenticatorMakeCredential`). Every call is bounded by its deadline.

use std::path::Path;
use std::time::Instant;

use crate::authenticator::{
    AssertionRequest, Authenticator, AuthenticatorError, PinUvAuthParam, RawAssertion,
};
use crate::ctap2::{
    decode_get_assertion, decode_get_info, decode_key_agreement, decode_make_credential,
    decode_pin_token, encode_get_assertion, encode_get_info, encode_get_key_agreement,
    encode_get_pin_token, encode_make_credential, split_status, AuthenticatorInfo, MadeCredential,
    MakeCredentialRequest,
};
use crate::enroll::CredentialMaker;
use crate::pin_protocol::{authenticate, random_iv, Pin, PlatformKey};
use crate::transport::{CtapHidChannel, HidDevice, HidrawDevice, INIT_NONCE_LEN};

/// A CTAP2 key reached through CTAPHID.
pub struct HidAuthenticator<D> {
    channel: CtapHidChannel<D>,
}

impl<D> std::fmt::Debug for HidAuthenticator<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HidAuthenticator")
            .field("channel", &self.channel)
            .finish()
    }
}

impl HidAuthenticator<HidrawDevice> {
    /// Opens the hidraw node `path` and allocates a channel.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`] of [`HidrawDevice::open`] and [`CtapHidChannel::init`].
    pub fn open(path: &Path, deadline: Instant) -> Result<Self, AuthenticatorError> {
        Self::init(HidrawDevice::open(path)?, deadline)
    }

    /// Opens the scanned `device` by identity ([`crate::hidraw::open_verified`], review
    /// MINOR-4 of #817) and allocates a channel.
    ///
    /// # Errors
    /// The errors of [`crate::hidraw::open_verified`] and [`CtapHidChannel::init`].
    pub fn open_verified(
        class_dir: &Path,
        device: &crate::hidraw::FidoDevice,
        deadline: Instant,
    ) -> Result<Self, AuthenticatorError> {
        Self::init(crate::hidraw::open_verified(class_dir, device)?, deadline)
    }
}

impl<D: HidDevice> HidAuthenticator<D> {
    /// Allocates a channel on `device` with a random INIT nonce.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] when the CSPRNG fails, or the errors of
    /// [`CtapHidChannel::init`].
    pub fn init(device: D, deadline: Instant) -> Result<Self, AuthenticatorError> {
        let mut nonce = [0u8; INIT_NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| AuthenticatorError::Protocol)?;
        Ok(Self {
            channel: CtapHidChannel::init(device, nonce, deadline)?,
        })
    }

    /// The channel (keepalive counters, tests).
    #[must_use]
    pub fn channel(&self) -> &CtapHidChannel<D> {
        &self.channel
    }

    /// One CTAP2 command; returns the body of a zero-status answer.
    pub(crate) fn call(
        &mut self,
        request: &[u8],
        deadline: Instant,
    ) -> Result<Vec<u8>, AuthenticatorError> {
        let response = self.channel.cbor(request, deadline)?;
        split_status(&response).map(<[u8]>::to_vec)
    }
}

impl<D: HidDevice> Authenticator for HidAuthenticator<D> {
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError> {
        let body = self.call(&encode_get_assertion(request)?, deadline)?;
        decode_get_assertion(&body, request.allow_list)
    }
}

impl<D: HidDevice> CredentialMaker for HidAuthenticator<D> {
    fn info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        let body = self.call(&encode_get_info(), deadline)?;
        decode_get_info(&body)
    }

    fn pin_uv_auth_param(
        &mut self,
        info: &AuthenticatorInfo,
        pin: &Pin,
        permissions: u8,
        client_data_hash: &[u8; 32],
        deadline: Instant,
    ) -> Result<PinUvAuthParam, AuthenticatorError> {
        let protocol = info.pin_protocol().ok_or(AuthenticatorError::PinRequired)?;
        let platform = PlatformKey::generate()?;
        let body = self.call(&encode_get_key_agreement(protocol)?, deadline)?;
        let peer = decode_key_agreement(&body)?;
        let shared = platform.agree(protocol, &peer)?;
        let pin_hash_enc = shared.pin_hash_enc(&random_iv()?, pin)?;
        let scoped = info.pin_uv_auth_token.then_some(permissions);
        let request =
            encode_get_pin_token(protocol, &platform.public_sec1(), &pin_hash_enc, scoped)?;
        let body = self.call(&request, deadline)?;
        let token = shared.decrypt(&decode_pin_token(&body)?)?;
        authenticate(protocol, &token, client_data_hash)
    }

    fn make_credential(
        &mut self,
        request: &MakeCredentialRequest<'_>,
        deadline: Instant,
    ) -> Result<MadeCredential, AuthenticatorError> {
        let body = self.call(&encode_make_credential(request)?, deadline)?;
        decode_make_credential(&body)
    }
}
