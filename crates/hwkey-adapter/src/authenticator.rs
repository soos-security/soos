//! The authenticator seam: one CTAP2 `authenticatorGetAssertion` bounded by a deadline.
//!
//! The PIN is never an input here. Following the ADR, the component that collects the PIN
//! runs the CTAP2 PIN/UV auth protocol end to end with the key and hands over only the opaque
//! `pinUvAuthParam` (an HMAC of the `clientDataHash` under a token the daemon never sees).

use std::fmt;
use std::time::Instant;

use soos_hwkey::AssertionResponse;

/// CTAP2 status codes this crate maps (CTAP 2.1 §8.2).
pub mod status {
    /// `CTAP2_ERR_OPERATION_DENIED`.
    pub const OPERATION_DENIED: u8 = 0x27;
    /// `CTAP2_ERR_NO_CREDENTIALS`.
    pub const NO_CREDENTIALS: u8 = 0x2E;
    /// `CTAP2_ERR_USER_ACTION_TIMEOUT`.
    pub const USER_ACTION_TIMEOUT: u8 = 0x2F;
    /// `CTAP2_ERR_PIN_INVALID`.
    pub const PIN_INVALID: u8 = 0x31;
    /// `CTAP2_ERR_PIN_BLOCKED`.
    pub const PIN_BLOCKED: u8 = 0x32;
    /// `CTAP2_ERR_PIN_AUTH_INVALID`.
    pub const PIN_AUTH_INVALID: u8 = 0x33;
    /// `CTAP2_ERR_PIN_AUTH_BLOCKED`.
    pub const PIN_AUTH_BLOCKED: u8 = 0x34;
    /// `CTAP2_ERR_PIN_REQUIRED`.
    pub const PIN_REQUIRED: u8 = 0x36;
}

/// An authenticator call that did not produce an assertion. Every variant means "not
/// unlocked" (`PAM_IGNORE`); none carries a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthenticatorError {
    /// Wrong PIN (the key counts the retries).
    #[error("wrong PIN")]
    PinInvalid,
    /// The key locked itself after too many wrong PINs.
    #[error("PIN blocked on the key")]
    PinBlocked,
    /// The `pinUvAuthParam` did not verify (or the key needs a power cycle).
    #[error("PIN authentication invalid")]
    PinAuthInvalid,
    /// The key requires a PIN and none was supplied.
    #[error("PIN required")]
    PinRequired,
    /// The key was not touched in time.
    #[error("key was not touched in time")]
    UserActionTimeout,
    /// The user or the key refused.
    #[error("operation denied by the key")]
    OperationDenied,
    /// None of the allowed credentials is on this key.
    #[error("no enrolled credential on this key")]
    NoCredentials,
    /// The device answered for an allowed credential without proving it holds the enrolled key.
    #[error("device did not prove an enrolled credential")]
    Unproven,
    /// The enrolled key cannot take part in the PIN relay of an unlock (GitHub #931).
    #[error(
        "the enrolled key offers no PIN protocol 2 (or has no PIN set): it cannot unlock, it \
         only serves lock on removal"
    )]
    NoPinRelay,
    /// The device disappeared.
    #[error("key removed")]
    DeviceRemoved,
    /// The deadline passed.
    #[error("key did not answer in time")]
    Timeout,
    /// Any other CTAP or framing failure.
    #[error("key protocol error")]
    Protocol,
}

impl AuthenticatorError {
    /// Maps a non-zero CTAP2 status byte.
    #[must_use]
    pub fn from_ctap_status(code: u8) -> Self {
        match code {
            status::PIN_INVALID => Self::PinInvalid,
            status::PIN_BLOCKED | status::PIN_AUTH_BLOCKED => Self::PinBlocked,
            status::PIN_AUTH_INVALID => Self::PinAuthInvalid,
            status::PIN_REQUIRED => Self::PinRequired,
            status::USER_ACTION_TIMEOUT => Self::UserActionTimeout,
            status::OPERATION_DENIED => Self::OperationDenied,
            status::NO_CREDENTIALS => Self::NoCredentials,
            _ => Self::Protocol,
        }
    }
}

/// The opaque PIN/UV auth parameter of one request; redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct PinUvAuthParam {
    protocol: u8,
    param: Vec<u8>,
}

impl PinUvAuthParam {
    /// PIN/UV auth protocol 1 (16 bytes) or 2 (32 bytes).
    #[must_use]
    pub fn new(protocol: u8, param: &[u8]) -> Option<Self> {
        match (protocol, param.len()) {
            (1, 16) | (2, 32) => Some(Self {
                protocol,
                param: param.to_vec(),
            }),
            _ => None,
        }
    }

    /// The protocol version.
    #[must_use]
    pub fn protocol(&self) -> u8 {
        self.protocol
    }

    /// The parameter bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.param
    }
}

impl fmt::Debug for PinUvAuthParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PinUvAuthParam(protocol {}, <redacted>)", self.protocol)
    }
}

/// One `authenticatorGetAssertion` request.
#[derive(Clone, Copy)]
pub struct AssertionRequest<'a> {
    /// The relying party ([`soos_hwkey::RP_ID`]).
    pub rp_id: &'a str,
    /// From the consumed challenge.
    pub client_data_hash: [u8; 32],
    /// Credential ids of the user's active keys (never empty: soos uses no resident key).
    pub allow_list: &'a [&'a [u8]],
    /// Ask for the touch (`up` option); `false` only for the silent presence check.
    pub user_presence: bool,
    /// The PIN holder's parameter; `None` gives an assertion without UV.
    pub pin_uv_auth: Option<&'a PinUvAuthParam>,
}

impl fmt::Debug for AssertionRequest<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AssertionRequest")
            .field("allowed", &self.allow_list.len())
            .field("user_presence", &self.user_presence)
            .field("pin_uv_auth", &self.pin_uv_auth.is_some())
            .finish_non_exhaustive()
    }
}

/// The authenticator's answer; redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct RawAssertion {
    /// The credential id used.
    pub credential_id: Vec<u8>,
    /// The raw `authenticatorData`.
    pub authenticator_data: Vec<u8>,
    /// The DER signature.
    pub signature: Vec<u8>,
}

impl RawAssertion {
    /// The view [`soos_hwkey::verify_unlock`] takes.
    #[must_use]
    pub fn response(&self) -> AssertionResponse<'_> {
        AssertionResponse {
            credential_id: &self.credential_id,
            authenticator_data: &self.authenticator_data,
            signature: &self.signature,
        }
    }
}

impl fmt::Debug for RawAssertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RawAssertion(<redacted>)")
    }
}

/// A FIDO2 authenticator. Implementations must return by `deadline` whatever the device does.
pub trait Authenticator {
    /// Runs one `authenticatorGetAssertion`.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError>;
}
