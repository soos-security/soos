//! The platform side of the CTAP2 PIN/UV auth protocols 1 and 2 (CTAP 2.1 §6.5.6, §6.5.7),
//! used by `soos-admin key enroll` in the root admin process (no IPC hop; ADR 2026-12-12
//! "Physical Security Key Transport and Enrolment").
//!
//! The math lives in the pure crate `soos-ctap-pin`, shared with the PIN blind relay of
//! `pam_soos.so` (ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"):
//! this module adds the system CSPRNG (`getrandom`) and maps the errors to
//! [`AuthenticatorError`]. Every secret temporary (the PIN and its SHA-256, `Z`, the derived
//! keys, the token, the CBC blocks) is zeroized there; nothing here logs.

use zeroize::Zeroizing;

use crate::authenticator::{AuthenticatorError, PinUvAuthParam};

pub use soos_ctap_pin::{MAX_PIN_BYTES, MIN_PIN_CHARS};

/// AES block size.
const BLOCK: usize = soos_ctap_pin::BLOCK;

impl From<soos_ctap_pin::PinProtocolError> for AuthenticatorError {
    fn from(error: soos_ctap_pin::PinProtocolError) -> Self {
        match error {
            soos_ctap_pin::PinProtocolError::PinInvalid => Self::PinInvalid,
            soos_ctap_pin::PinProtocolError::Protocol => Self::Protocol,
        }
    }
}

/// A PIN typed by the owner; zeroized on drop, redacted in `Debug`.
#[derive(Debug)]
pub struct Pin(soos_ctap_pin::Pin);

impl Pin {
    /// A PIN of 4 to 63 bytes without a NUL (the key enforces its own minimum too). The string
    /// is zeroized whatever the outcome.
    ///
    /// # Errors
    /// [`AuthenticatorError::PinInvalid`] for a PIN the key would refuse.
    pub fn new(pin: String) -> Result<Self, AuthenticatorError> {
        let pin = Zeroizing::new(pin);
        Self::from_bytes(pin.as_bytes())
    }

    /// A PIN from raw bytes (UTF-8); the caller keeps and zeroizes its buffer.
    ///
    /// # Errors
    /// [`AuthenticatorError::PinInvalid`] for a PIN the key would refuse.
    pub fn from_bytes(pin: &[u8]) -> Result<Self, AuthenticatorError> {
        Ok(Self(soos_ctap_pin::Pin::from_bytes(pin)?))
    }

    /// The PIN text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.0.as_bytes()).unwrap_or_default()
    }

    /// The pure PIN.
    #[must_use]
    pub fn inner(&self) -> &soos_ctap_pin::Pin {
        &self.0
    }
}

/// HKDF-SHA-256 (RFC 5869) with a 32-byte output.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] on a MAC construction failure (never with these sizes).
pub fn hkdf_sha256_32(
    salt: &[u8],
    ikm: &[u8],
    info: &[u8],
) -> Result<Zeroizing<[u8; 32]>, AuthenticatorError> {
    Ok(soos_ctap_pin::hkdf_sha256_32(salt, ikm, info)?)
}

/// AES-256-CBC without padding (`plaintext.len()` a multiple of 16).
///
/// # Errors
/// [`AuthenticatorError::Protocol`] for a length that is not a whole number of blocks.
pub fn aes256_cbc_encrypt(
    key: &[u8; 32],
    iv: &[u8; BLOCK],
    plaintext: &[u8],
) -> Result<Vec<u8>, AuthenticatorError> {
    Ok(soos_ctap_pin::aes256_cbc_encrypt(key, iv, plaintext)?)
}

/// AES-256-CBC decryption without padding.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] for a length that is not a whole number of blocks.
pub fn aes256_cbc_decrypt(
    key: &[u8; 32],
    iv: &[u8; BLOCK],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, AuthenticatorError> {
    Ok(soos_ctap_pin::aes256_cbc_decrypt(key, iv, ciphertext)?)
}

/// The shared secret of one key agreement.
#[derive(Debug)]
pub struct SharedSecret(soos_ctap_pin::SharedSecret);

impl SharedSecret {
    /// Derives the keys of `protocol` (1 or 2) from the ECDH x-coordinate `z`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] for another protocol.
    pub fn derive(protocol: u8, z: &[u8; 32]) -> Result<Self, AuthenticatorError> {
        Ok(Self(soos_ctap_pin::SharedSecret::derive(protocol, z)?))
    }

    /// The protocol.
    #[must_use]
    pub fn protocol(&self) -> u8 {
        self.0.protocol()
    }

    /// `encrypt(key, plaintext)`; `iv` is used by protocol 2 only (prepended to the output).
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn encrypt(
        &self,
        iv: &[u8; BLOCK],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, AuthenticatorError> {
        Ok(self.0.encrypt(iv, plaintext)?)
    }

    /// `decrypt(key, ciphertext)`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, AuthenticatorError> {
        Ok(self.0.decrypt(ciphertext)?)
    }

    /// The `hmac_key` view used by the authenticator side of the tests.
    #[must_use]
    pub fn hmac_key(&self) -> &[u8; 32] {
        self.0.hmac_key()
    }

    /// `pinHashEnc` of `pin`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn pin_hash_enc(&self, iv: &[u8; BLOCK], pin: &Pin) -> Result<Vec<u8>, AuthenticatorError> {
        Ok(self.0.pin_hash_enc(iv, pin.inner())?)
    }
}

/// `authenticate(token, message)` of `protocol`: the `pinUvAuthParam`.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] for an unknown protocol or a token of the wrong size.
pub fn authenticate(
    protocol: u8,
    token: &[u8],
    message: &[u8],
) -> Result<PinUvAuthParam, AuthenticatorError> {
    let param = soos_ctap_pin::authenticate(protocol, token, message)?;
    PinUvAuthParam::new(protocol, &param).ok_or(AuthenticatorError::Protocol)
}

/// The platform's ephemeral key-agreement key.
#[derive(Debug)]
pub struct PlatformKey(soos_ctap_pin::PlatformKey);

impl PlatformKey {
    /// A key from 32 random bytes (an out-of-range draw is refused; draw again).
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, AuthenticatorError> {
        Ok(Self(soos_ctap_pin::PlatformKey::from_bytes(bytes)?))
    }

    /// A key from the system CSPRNG.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] when the CSPRNG fails.
    pub fn generate() -> Result<Self, AuthenticatorError> {
        for _ in 0..4 {
            let mut bytes = Zeroizing::new([0u8; 32]);
            getrandom::fill(bytes.as_mut_slice()).map_err(|_| AuthenticatorError::Protocol)?;
            if let Ok(key) = Self::from_bytes(&bytes) {
                return Ok(key);
            }
        }
        Err(AuthenticatorError::Protocol)
    }

    /// The SEC1 uncompressed public point sent to the key.
    #[must_use]
    pub fn public_sec1(&self) -> Vec<u8> {
        self.0.public_sec1().to_vec()
    }

    /// ECDH with the key's point and the protocol's KDF.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] for a point off the curve or an unknown protocol.
    pub fn agree(
        &self,
        protocol: u8,
        peer_sec1: &[u8],
    ) -> Result<SharedSecret, AuthenticatorError> {
        Ok(SharedSecret(self.0.agree(protocol, peer_sec1)?))
    }
}

/// A random IV.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] when the CSPRNG fails.
pub fn random_iv() -> Result<[u8; BLOCK], AuthenticatorError> {
    let mut iv = [0u8; BLOCK];
    getrandom::fill(&mut iv).map_err(|_| AuthenticatorError::Protocol)?;
    Ok(iv)
}
