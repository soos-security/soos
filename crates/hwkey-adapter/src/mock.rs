//! A deterministic software authenticator for tests (feature `mock`, never in production).
//!
//! It behaves like a CTAP2 key holding one credential scoped to [`soos_hwkey::RP_ID`]: the PIN
//! step counts retries and blocks at zero, the touch can be withheld, the counter increases at
//! every assertion, and the device can be unplugged. Misbehaving keys (no UP or UV flag
//! despite the request) can be scripted to prove the verifier refuses them. It also runs the
//! real authenticator side of the PIN/UV auth protocol 2 for the blind relay ([`PinRelay`]):
//! its own key-agreement key, the `pinHashEnc` check against the PIN, the encrypted token, and
//! the `pinUvAuthParam` check (HMAC-SHA-256 under the token) at assertion time.

use std::time::Instant;

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use sha2::{Digest, Sha256};
use soos_ctap_pin::{PIN_HASH_ENC_LEN, RELAY_PROTOCOL, SEC1_POINT_LEN, TOKEN_ENC_LEN};

use soos_hwkey::{CredentialId, PublicKey};

use crate::authenticator::{
    AssertionRequest, Authenticator, AuthenticatorError, PinUvAuthParam, RawAssertion,
};
use crate::ctap2::{AuthenticatorInfo, MadeCredential, MakeCredentialRequest, CRED_PROTECT_LEVEL};
use crate::enroll::CredentialMaker;
use crate::pin_protocol::Pin;
use crate::relay::PinRelay;

/// PIN retries of a fresh key (CTAP 2.1 default).
pub const MOCK_PIN_RETRIES: u8 = 8;

/// Whether the user touches the key when asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// The key is touched.
    Given,
    /// Nobody touches it: the key times out.
    Never,
}

/// The software key.
pub struct MockAuthenticator {
    key: SigningKey,
    credential_id: Vec<u8>,
    pin: String,
    retries: u8,
    token: Option<[u8; 32]>,
    counter: u32,
    touch: Touch,
    plugged: bool,
    clear_flags: u8,
    silent_refused: bool,
    info: AuthenticatorInfo,
    cred_protect_output: Option<u8>,
    made: usize,
    relay_calls: usize,
}

/// The fixed PIN token of the mock (the real key draws one per power cycle).
fn mock_token(credential_id: &[u8]) -> [u8; 32] {
    Sha256::digest(credential_id).into()
}

impl MockAuthenticator {
    /// A key from a seed byte (1..=0x7f), a credential id and a PIN.
    ///
    /// # Panics
    /// Never for a seed in range (test-only type).
    #[must_use]
    pub fn new(seed: u8, credential_id: &[u8], pin: &str) -> Self {
        let scalar = [seed.clamp(1, 0x7f); 32];
        #[allow(
            clippy::expect_used,
            reason = "constant in-range scalar of a test-only type"
        )]
        let key = SigningKey::from_slice(&scalar).expect("valid scalar");
        Self {
            key,
            credential_id: credential_id.to_vec(),
            pin: pin.to_owned(),
            retries: MOCK_PIN_RETRIES,
            token: None,
            counter: 0,
            touch: Touch::Given,
            plugged: true,
            clear_flags: 0,
            silent_refused: false,
            info: AuthenticatorInfo {
                client_pin: Some(true),
                pin_uv_auth_token: true,
                cred_protect: true,
                pin_protocols: vec![2, 1],
            },
            cred_protect_output: Some(CRED_PROTECT_LEVEL),
            made: 0,
            relay_calls: 0,
        }
    }

    /// Relay operations served so far (key agreement and token requests).
    #[must_use]
    pub fn relay_calls(&self) -> usize {
        self.relay_calls
    }

    /// The key-agreement key of the mock, derived from its signing seed.
    fn agreement_key(&self) -> Result<soos_ctap_pin::PlatformKey, AuthenticatorError> {
        let seed: [u8; 32] = Sha256::digest(self.key.to_bytes()).into();
        soos_ctap_pin::PlatformKey::from_bytes(&seed).map_err(AuthenticatorError::from)
    }

    /// Counts one PIN attempt: a wrong PIN costs a retry, and at zero the key is blocked.
    fn check_pin(&mut self, correct: bool) -> Result<(), AuthenticatorError> {
        if self.retries == 0 {
            return Err(AuthenticatorError::PinBlocked);
        }
        if !correct {
            self.retries = self.retries.saturating_sub(1);
            self.token = None;
            return Err(if self.retries == 0 {
                AuthenticatorError::PinBlocked
            } else {
                AuthenticatorError::PinInvalid
            });
        }
        self.retries = MOCK_PIN_RETRIES;
        self.token = Some(mock_token(&self.credential_id));
        Ok(())
    }

    /// Scripts the `authenticatorGetInfo` answer (no PIN, no `credProtect`, ...).
    pub fn set_info(&mut self, info: AuthenticatorInfo) {
        self.info = info;
    }

    /// Scripts the `credProtect` level the key reports at creation.
    pub fn set_cred_protect_output(&mut self, level: Option<u8>) {
        self.cred_protect_output = level;
    }

    /// Credentials created so far.
    #[must_use]
    pub fn credentials_made(&self) -> usize {
        self.made
    }

    /// The credential id (as `makeCredential` would return it).
    #[must_use]
    pub fn credential_id(&self) -> &[u8] {
        &self.credential_id
    }

    /// The SEC1 uncompressed public key.
    #[must_use]
    pub fn public_key(&self) -> Vec<u8> {
        self.key
            .verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .to_vec()
    }

    /// PIN retries left.
    #[must_use]
    pub fn pin_retries(&self) -> u8 {
        self.retries
    }

    /// Scripts the PIN retries left (a key already close to blocking).
    pub fn set_pin_retries(&mut self, retries: u8) {
        self.retries = retries;
    }

    /// Scripts the touch.
    pub fn set_touch(&mut self, touch: Touch) {
        self.touch = touch;
    }

    /// Unplugs or plugs the key back.
    pub fn set_plugged(&mut self, plugged: bool) {
        self.plugged = plugged;
    }

    /// Makes the key misbehave: clears `flags` in every answer.
    pub fn clear_flags(&mut self, flags: u8) {
        self.clear_flags = flags;
    }

    /// Makes the key want its PIN for every assertion (the `alwaysUv` option).
    pub fn set_silent_refused(&mut self, refused: bool) {
        self.silent_refused = refused;
    }

    /// Rewinds the signature counter (a cloned key).
    pub fn set_counter(&mut self, counter: u32) {
        self.counter = counter;
    }

    /// The PIN holder's side: obtains a token with `pin` and returns the `pinUvAuthParam` of
    /// `client_data_hash`. A wrong PIN costs a retry; at zero the key is blocked.
    ///
    /// # Errors
    /// [`AuthenticatorError::PinInvalid`], [`AuthenticatorError::PinBlocked`] or
    /// [`AuthenticatorError::DeviceRemoved`].
    pub fn pin_uv_auth_param(
        &mut self,
        pin: &str,
        client_data_hash: &[u8; 32],
    ) -> Result<PinUvAuthParam, AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        let correct = pin == self.pin;
        self.check_pin(correct)?;
        let token = self.token.ok_or(AuthenticatorError::Protocol)?;
        PinUvAuthParam::new(2, &Self::param(&token, client_data_hash))
            .ok_or(AuthenticatorError::Protocol)
    }

    /// `authenticate(token, clientDataHash)` of protocol 2 (HMAC-SHA-256).
    fn param(token: &[u8; 32], client_data_hash: &[u8; 32]) -> [u8; 32] {
        let mut out = [0u8; 32];
        if let Ok(mac) = soos_ctap_pin::authenticate(2, token, client_data_hash) {
            for (dst, src) in out.iter_mut().zip(mac.iter()) {
                *dst = *src;
            }
        }
        out
    }
}

impl Authenticator for MockAuthenticator {
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        if request.rp_id != soos_hwkey::RP_ID
            || !request.allow_list.contains(&self.credential_id.as_slice())
        {
            return Err(AuthenticatorError::NoCredentials);
        }
        if self.silent_refused && request.pin_uv_auth.is_none() {
            return Err(AuthenticatorError::PinRequired);
        }
        let mut flags = 0u8;
        if let Some(param) = request.pin_uv_auth {
            let token = self.token.ok_or(AuthenticatorError::PinAuthInvalid)?;
            if param.as_bytes() != Self::param(&token, &request.client_data_hash) {
                return Err(AuthenticatorError::PinAuthInvalid);
            }
            flags |= soos_hwkey::FLAG_UV;
        }
        if request.user_presence {
            if self.touch == Touch::Never {
                return Err(AuthenticatorError::UserActionTimeout);
            }
            flags |= soos_hwkey::FLAG_UP;
        }
        flags &= !self.clear_flags;
        self.counter = self.counter.saturating_add(1);
        let mut authenticator_data = soos_hwkey::rp_id_hash().to_vec();
        authenticator_data.push(flags);
        authenticator_data.extend_from_slice(&self.counter.to_be_bytes());
        let mut message = authenticator_data.clone();
        message.extend_from_slice(&request.client_data_hash);
        let signature: Signature = self.key.sign(&message);
        Ok(RawAssertion {
            credential_id: self.credential_id.clone(),
            authenticator_data,
            signature: signature.to_der().as_bytes().to_vec(),
        })
    }
}

impl CredentialMaker for MockAuthenticator {
    fn info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        Ok(self.info.clone())
    }

    fn pin_uv_auth_param(
        &mut self,
        _info: &AuthenticatorInfo,
        pin: &Pin,
        _permissions: u8,
        client_data_hash: &[u8; 32],
        deadline: Instant,
    ) -> Result<PinUvAuthParam, AuthenticatorError> {
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        MockAuthenticator::pin_uv_auth_param(self, pin.as_str(), client_data_hash)
    }

    fn make_credential(
        &mut self,
        request: &MakeCredentialRequest<'_>,
        deadline: Instant,
    ) -> Result<MadeCredential, AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        let token = self.token.ok_or(AuthenticatorError::PinAuthInvalid)?;
        if request.pin_uv_auth.as_bytes() != Self::param(&token, &request.client_data_hash) {
            return Err(AuthenticatorError::PinAuthInvalid);
        }
        if self.touch == Touch::Never {
            return Err(AuthenticatorError::UserActionTimeout);
        }
        let flags =
            (soos_hwkey::FLAG_UP | soos_hwkey::FLAG_UV | soos_hwkey::FLAG_AT | soos_hwkey::FLAG_ED)
                & !self.clear_flags;
        self.made = self.made.saturating_add(1);
        Ok(MadeCredential {
            credential_id: CredentialId::new(&self.credential_id)
                .map_err(|_| AuthenticatorError::Protocol)?,
            public_key: PublicKey::from_sec1(&self.public_key())
                .map_err(|_| AuthenticatorError::Protocol)?,
            sign_count: self.counter,
            flags,
            cred_protect: self.cred_protect_output,
        })
    }
}

impl PinRelay for MockAuthenticator {
    fn relay_info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        CredentialMaker::info(self, deadline)
    }

    fn read_pin_retries(&mut self, deadline: Instant) -> Result<u8, AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        Ok(self.retries)
    }

    fn key_agreement(
        &mut self,
        deadline: Instant,
    ) -> Result<[u8; SEC1_POINT_LEN], AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        self.relay_calls = self.relay_calls.saturating_add(1);
        Ok(self.agreement_key()?.public_sec1())
    }

    fn relay_pin_token(
        &mut self,
        _info: &AuthenticatorInfo,
        platform: &[u8; SEC1_POINT_LEN],
        pin_hash_enc: &[u8; PIN_HASH_ENC_LEN],
        deadline: Instant,
    ) -> Result<[u8; TOKEN_ENC_LEN], AuthenticatorError> {
        if !self.plugged {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        self.relay_calls = self.relay_calls.saturating_add(1);
        let shared = self.agreement_key()?.agree(RELAY_PROTOCOL, platform)?;
        let hash = shared.decrypt(pin_hash_enc)?;
        let expected = soos_ctap_pin::Pin::from_bytes(self.pin.as_bytes())?.hash16();
        let correct = hash.as_slice() == expected.as_slice();
        self.check_pin(correct)?;
        let token = self.token.ok_or(AuthenticatorError::Protocol)?;
        let sealed = shared.encrypt(&[0x5c; 16], &token)?;
        sealed
            .as_slice()
            .try_into()
            .map_err(|_| AuthenticatorError::Protocol)
    }
}
