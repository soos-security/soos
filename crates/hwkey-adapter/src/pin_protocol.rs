//! The platform side of the CTAP2 PIN/UV auth protocols 1 and 2 (CTAP 2.1 §6.5.6, §6.5.7),
//! used by `soos-admin key enroll` in the root admin process (no IPC hop; ADR 2026-12-12
//! "Physical Security Key Transport and Enrolment").
//!
//! - Key agreement: an ephemeral P-256 key from the system CSPRNG, ECDH with the key's
//!   key-agreement point (constant-time group arithmetic of `p256`), `Z` = the x-coordinate.
//! - KDF: protocol 1 `SHA-256(Z)` for both keys; protocol 2 `HKDF-SHA-256(salt = 32 zero
//!   bytes, Z, info = "CTAP2 HMAC key" | "CTAP2 AES key")`, built on the workspace `hmac`.
//! - Encrypt: AES-256-CBC without padding; protocol 1 with a zero IV, protocol 2 with a random
//!   IV prepended. Built on the `aes` block cipher already in `Cargo.lock` (through
//!   `aes-gcm`), so no new crate enters the graph.
//! - Authenticate: HMAC-SHA-256 (protocol 1 keeps the first 16 bytes).
//!
//! The PIN, `Z`, the shared keys and the token are zeroized on drop and never logged; this
//! module never logs anything.

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use hmac::{Hmac, Mac};
use p256::elliptic_curve::point::AffineCoordinates;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::authenticator::{AuthenticatorError, PinUvAuthParam};

/// AES block size.
const BLOCK: usize = 16;
/// Shortest PIN the key accepts (CTAP 2.1: 4 Unicode code points).
pub const MIN_PIN_CHARS: usize = 4;
/// Longest PIN (CTAP 2.1: 63 bytes UTF-8).
pub const MAX_PIN_BYTES: usize = 63;

/// A PIN typed by the owner; zeroized on drop, redacted in `Debug`.
pub struct Pin(Zeroizing<String>);

impl Pin {
    /// A PIN of 4 to 63 bytes without a NUL (the key enforces its own minimum too).
    ///
    /// # Errors
    /// [`AuthenticatorError::PinInvalid`] for a PIN the key would refuse.
    pub fn new(pin: String) -> Result<Self, AuthenticatorError> {
        let pin = Zeroizing::new(pin);
        let ok = pin.chars().count() >= MIN_PIN_CHARS
            && pin.len() <= MAX_PIN_BYTES
            && !pin.contains('\0');
        if !ok {
            return Err(AuthenticatorError::PinInvalid);
        }
        Ok(Self(pin))
    }

    /// The PIN text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `LEFT(SHA-256(pin), 16)`.
    fn hash16(&self) -> Zeroizing<[u8; 16]> {
        let digest = Sha256::digest(self.0.as_bytes());
        let mut out = Zeroizing::new([0u8; 16]);
        for (dst, src) in out.iter_mut().zip(digest.iter()) {
            *dst = *src;
        }
        out
    }
}

impl std::fmt::Debug for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pin(<redacted>)")
    }
}

fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> Result<Zeroizing<[u8; 32]>, AuthenticatorError> {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(key).map_err(|_| AuthenticatorError::Protocol)?;
    for part in parts {
        mac.update(part);
    }
    let mut digest = mac.finalize().into_bytes();
    let mut out = Zeroizing::new([0u8; 32]);
    for (dst, src) in out.iter_mut().zip(digest.iter()) {
        *dst = *src;
    }
    digest.as_mut_slice().zeroize();
    Ok(out)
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
    let prk = hmac_sha256(salt, &[ikm])?;
    hmac_sha256(prk.as_slice(), &[info, &[1u8]])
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
    if !plaintext.len().is_multiple_of(BLOCK) {
        return Err(AuthenticatorError::Protocol);
    }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut previous = *iv;
    let mut out = Vec::with_capacity(plaintext.len());
    for chunk in plaintext.as_chunks::<BLOCK>().0 {
        let mut block = GenericArray::from(*chunk);
        for (b, p) in block.iter_mut().zip(previous.iter()) {
            *b ^= *p;
        }
        cipher.encrypt_block(&mut block);
        previous.copy_from_slice(&block);
        out.extend_from_slice(&block);
    }
    Ok(out)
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
    if !ciphertext.len().is_multiple_of(BLOCK) {
        return Err(AuthenticatorError::Protocol);
    }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut previous = *iv;
    let mut out = Zeroizing::new(Vec::with_capacity(ciphertext.len()));
    for chunk in ciphertext.as_chunks::<BLOCK>().0 {
        let mut block = GenericArray::from(*chunk);
        cipher.decrypt_block(&mut block);
        for (b, p) in block.iter_mut().zip(previous.iter()) {
            *b ^= *p;
        }
        previous = *chunk;
        out.extend_from_slice(&block);
    }
    Ok(out)
}

/// The shared secret of one key agreement.
pub struct SharedSecret {
    protocol: u8,
    hmac_key: Zeroizing<[u8; 32]>,
    aes_key: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for SharedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SharedSecret(protocol {}, <redacted>)", self.protocol)
    }
}

impl SharedSecret {
    /// Derives the keys of `protocol` (1 or 2) from the ECDH x-coordinate `z`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] for another protocol.
    pub fn derive(protocol: u8, z: &[u8; 32]) -> Result<Self, AuthenticatorError> {
        match protocol {
            1 => {
                let digest = Sha256::digest(z);
                let mut key = Zeroizing::new([0u8; 32]);
                key.copy_from_slice(&digest);
                Ok(Self {
                    protocol,
                    hmac_key: key.clone(),
                    aes_key: key,
                })
            }
            2 => Ok(Self {
                protocol,
                hmac_key: hkdf_sha256_32(&[0u8; 32], z, b"CTAP2 HMAC key")?,
                aes_key: hkdf_sha256_32(&[0u8; 32], z, b"CTAP2 AES key")?,
            }),
            _ => Err(AuthenticatorError::Protocol),
        }
    }

    /// The protocol.
    #[must_use]
    pub fn protocol(&self) -> u8 {
        self.protocol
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
        if self.protocol == 1 {
            return aes256_cbc_encrypt(&self.aes_key, &[0; BLOCK], plaintext);
        }
        let mut out = iv.to_vec();
        out.extend(aes256_cbc_encrypt(&self.aes_key, iv, plaintext)?);
        Ok(out)
    }

    /// `decrypt(key, ciphertext)`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, AuthenticatorError> {
        if self.protocol == 1 {
            return aes256_cbc_decrypt(&self.aes_key, &[0; BLOCK], ciphertext);
        }
        if ciphertext.len() < BLOCK {
            return Err(AuthenticatorError::Protocol);
        }
        let (iv, body) = ciphertext.split_at(BLOCK);
        let iv: &[u8; BLOCK] = iv.try_into().map_err(|_| AuthenticatorError::Protocol)?;
        aes256_cbc_decrypt(&self.aes_key, iv, body)
    }

    /// The `hmac_key` view used by the authenticator side of the tests.
    #[must_use]
    pub fn hmac_key(&self) -> &[u8; 32] {
        &self.hmac_key
    }

    /// `pinHashEnc` of `pin`.
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn pin_hash_enc(&self, iv: &[u8; BLOCK], pin: &Pin) -> Result<Vec<u8>, AuthenticatorError> {
        self.encrypt(iv, pin.hash16().as_slice())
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
    let mac = hmac_sha256(token, &[message])?;
    let param = match protocol {
        1 => mac.get(..16).ok_or(AuthenticatorError::Protocol)?,
        2 => mac.as_slice(),
        _ => return Err(AuthenticatorError::Protocol),
    };
    PinUvAuthParam::new(protocol, param).ok_or(AuthenticatorError::Protocol)
}

/// The platform's ephemeral key-agreement key.
pub struct PlatformKey {
    secret: SecretKey,
}

impl std::fmt::Debug for PlatformKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PlatformKey(<redacted>)")
    }
}

impl PlatformKey {
    /// A key from 32 random bytes (an out-of-range draw is refused; draw again).
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`].
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, AuthenticatorError> {
        let secret = SecretKey::from_slice(bytes).map_err(|_| AuthenticatorError::Protocol)?;
        Ok(Self { secret })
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
        self.secret
            .public_key()
            .to_sec1_point(false)
            .as_bytes()
            .to_vec()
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
        let peer =
            PublicKey::from_sec1_bytes(peer_sec1).map_err(|_| AuthenticatorError::Protocol)?;
        let shared =
            std::ops::Mul::mul(peer.to_projective(), *self.secret.to_nonzero_scalar()).to_affine();
        let mut z = Zeroizing::new([0u8; 32]);
        z.copy_from_slice(&shared.x());
        SharedSecret::derive(protocol, &z)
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
