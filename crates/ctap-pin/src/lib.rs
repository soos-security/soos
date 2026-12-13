//! Pure platform side of the CTAP2 PIN/UV auth protocols 1 and 2 (CTAP 2.1 §6.5.6, §6.5.7;
//! GitHub #817; ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes";
//! `Docs/CTAP_PIN_CRATE.md`).
//!
//! Two callers share this math:
//! - `pam_soos.so` runs the **blind relay** of an unlock: it collects the PIN through the PAM
//!   conversation, agrees a key with the security key's key-agreement point that the daemon
//!   relays, sends only `pinHashEnc`, decrypts the PIN token and returns only the
//!   `pinUvAuthParam` of the daemon's `clientDataHash`. The daemon relays ciphertexts it cannot
//!   read, and the PIN never crosses the IPC socket in any form.
//! - `soos-hwkey-adapter` runs the same protocol in the root `soos-admin key enroll` process.
//!
//! - Key agreement: a P-256 key from caller-supplied random bytes, ECDH with the key's point
//!   (constant-time group arithmetic of `p256`), `Z` = the x-coordinate.
//! - KDF: protocol 1 `SHA-256(Z)` for both keys; protocol 2 `HKDF-SHA-256(salt = 32 zero
//!   bytes, Z, info = "CTAP2 HMAC key" | "CTAP2 AES key")`, built on `hmac`.
//! - Encrypt: AES-256-CBC without padding; protocol 1 with a zero IV, protocol 2 with a
//!   caller-supplied random IV prepended. Built on the `aes` block cipher (no `cbc` crate).
//! - Authenticate: HMAC-SHA-256 (protocol 1 keeps the first 16 bytes).
//!
//! No I/O, no clock, no randomness (callers pass random bytes), no thread, no logging, no
//! `unsafe`. The PIN, its SHA-256, `Z` (and the ECDH point it comes from), the derived keys, the
//! PIN token and every CBC block are zeroized after use (review MINOR-3 of #817); secret types
//! are redacted in `Debug`. Every error is a fixed reason without a value.

#![forbid(unsafe_code)]

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use hmac::{Hmac, Mac};
use p256::elliptic_curve::point::AffineCoordinates;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// AES block size.
pub const BLOCK: usize = 16;
/// Shortest PIN the key accepts (CTAP 2.1: 4 Unicode code points).
pub const MIN_PIN_CHARS: usize = 4;
/// Longest PIN (CTAP 2.1: 63 bytes UTF-8).
pub const MAX_PIN_BYTES: usize = 63;
/// Length of a SEC1 uncompressed P-256 point (`0x04 || x || y`).
pub const SEC1_POINT_LEN: usize = 65;
/// The only protocol of the unlock relay: PIN/UV auth protocol 2.
pub const RELAY_PROTOCOL: u8 = 2;
/// `pinHashEnc` of protocol 2: IV (16) and one encrypted block (16).
pub const PIN_HASH_ENC_LEN: usize = 32;
/// Encrypted PIN token of protocol 2: IV (16) and a 32-byte token (two blocks).
pub const TOKEN_ENC_LEN: usize = 48;
/// The PIN token of protocol 2.
pub const TOKEN_LEN: usize = 32;
/// `pinUvAuthParam` of protocol 2 (the whole HMAC-SHA-256).
pub const PIN_UV_AUTH_PARAM_LEN: usize = 32;

/// A failure of the PIN protocol. Carries no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinProtocolError {
    /// A PIN the key would refuse (too short, too long, NUL, not UTF-8).
    PinInvalid,
    /// A malformed point, size or protocol number.
    Protocol,
}

impl core::fmt::Display for PinProtocolError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::PinInvalid => "the PIN is not a valid security key PIN",
            Self::Protocol => "PIN protocol error",
        })
    }
}

impl std::error::Error for PinProtocolError {}

/// A PIN typed by the owner; zeroized on drop, redacted in `Debug`.
pub struct Pin(Zeroizing<Vec<u8>>);

impl Pin {
    /// A PIN of 4 to 63 bytes of UTF-8 without a NUL (the key enforces its own minimum too).
    /// The bytes are copied once into an allocation of the exact size.
    ///
    /// # Errors
    /// [`PinProtocolError::PinInvalid`] for a PIN the key would refuse.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PinProtocolError> {
        let Ok(text) = core::str::from_utf8(bytes) else {
            return Err(PinProtocolError::PinInvalid);
        };
        let ok = text.chars().count() >= MIN_PIN_CHARS
            && bytes.len() <= MAX_PIN_BYTES
            && !bytes.contains(&0);
        if !ok {
            return Err(PinProtocolError::PinInvalid);
        }
        let mut owned = Zeroizing::new(Vec::with_capacity(bytes.len()));
        owned.extend_from_slice(bytes);
        Ok(Self(owned))
    }

    /// The PIN bytes (UTF-8).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// `LEFT(SHA-256(pin), 16)`; the full digest is zeroized.
    #[must_use]
    pub fn hash16(&self) -> Zeroizing<[u8; BLOCK]> {
        let mut digest = Sha256::digest(self.0.as_slice());
        let mut out = Zeroizing::new([0u8; BLOCK]);
        for (dst, src) in out.iter_mut().zip(digest.iter()) {
            *dst = *src;
        }
        digest.as_mut_slice().zeroize();
        out
    }
}

impl core::fmt::Debug for Pin {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Pin(<redacted>)")
    }
}

/// HMAC-SHA-256 of the concatenated `parts`; the intermediate tag is zeroized.
fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> Result<Zeroizing<[u8; 32]>, PinProtocolError> {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(key).map_err(|_| PinProtocolError::Protocol)?;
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
/// [`PinProtocolError::Protocol`] on a MAC construction failure (never with these sizes).
pub fn hkdf_sha256_32(
    salt: &[u8],
    ikm: &[u8],
    info: &[u8],
) -> Result<Zeroizing<[u8; 32]>, PinProtocolError> {
    let prk = hmac_sha256(salt, &[ikm])?;
    hmac_sha256(prk.as_slice(), &[info, &[1u8]])
}

/// AES-256-CBC without padding (`plaintext.len()` a multiple of 16). Every intermediate block
/// is zeroized; the ciphertext is not secret.
///
/// # Errors
/// [`PinProtocolError::Protocol`] for a length that is not a whole number of blocks.
pub fn aes256_cbc_encrypt(
    key: &[u8; 32],
    iv: &[u8; BLOCK],
    plaintext: &[u8],
) -> Result<Vec<u8>, PinProtocolError> {
    if !plaintext.len().is_multiple_of(BLOCK) {
        return Err(PinProtocolError::Protocol);
    }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut previous = Zeroizing::new(*iv);
    let mut block = GenericArray::from([0u8; BLOCK]);
    let mut out = Vec::with_capacity(plaintext.len());
    for chunk in plaintext.as_chunks::<BLOCK>().0 {
        for ((b, p), c) in block.iter_mut().zip(previous.iter()).zip(chunk.iter()) {
            *b = *c ^ *p;
        }
        cipher.encrypt_block(&mut block);
        previous.copy_from_slice(&block);
        out.extend_from_slice(&block);
    }
    block.as_mut_slice().zeroize();
    Ok(out)
}

/// AES-256-CBC decryption without padding; the plaintext and every block are zeroized.
///
/// # Errors
/// [`PinProtocolError::Protocol`] for a length that is not a whole number of blocks.
pub fn aes256_cbc_decrypt(
    key: &[u8; 32],
    iv: &[u8; BLOCK],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, PinProtocolError> {
    if !ciphertext.len().is_multiple_of(BLOCK) {
        return Err(PinProtocolError::Protocol);
    }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut previous = *iv;
    let mut block = GenericArray::from([0u8; BLOCK]);
    let mut out = Zeroizing::new(Vec::with_capacity(ciphertext.len()));
    for chunk in ciphertext.as_chunks::<BLOCK>().0 {
        block.copy_from_slice(chunk);
        cipher.decrypt_block(&mut block);
        for (b, p) in block.iter_mut().zip(previous.iter()) {
            *b ^= *p;
        }
        previous = *chunk;
        out.extend_from_slice(&block);
    }
    block.as_mut_slice().zeroize();
    Ok(out)
}

/// The shared secret of one key agreement; zeroized on drop, redacted in `Debug`.
pub struct SharedSecret {
    protocol: u8,
    hmac_key: Zeroizing<[u8; 32]>,
    aes_key: Zeroizing<[u8; 32]>,
}

impl core::fmt::Debug for SharedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SharedSecret(protocol {}, <redacted>)", self.protocol)
    }
}

impl SharedSecret {
    /// Derives the keys of `protocol` (1 or 2) from the ECDH x-coordinate `z`.
    ///
    /// # Errors
    /// [`PinProtocolError::Protocol`] for another protocol.
    pub fn derive(protocol: u8, z: &[u8; 32]) -> Result<Self, PinProtocolError> {
        match protocol {
            1 => {
                let mut digest = Sha256::digest(z);
                let mut key = Zeroizing::new([0u8; 32]);
                key.copy_from_slice(&digest);
                digest.as_mut_slice().zeroize();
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
            _ => Err(PinProtocolError::Protocol),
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
    /// [`PinProtocolError::Protocol`].
    pub fn encrypt(&self, iv: &[u8; BLOCK], plaintext: &[u8]) -> Result<Vec<u8>, PinProtocolError> {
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
    /// [`PinProtocolError::Protocol`].
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, PinProtocolError> {
        if self.protocol == 1 {
            return aes256_cbc_decrypt(&self.aes_key, &[0; BLOCK], ciphertext);
        }
        if ciphertext.len() < BLOCK {
            return Err(PinProtocolError::Protocol);
        }
        let (iv, body) = ciphertext.split_at(BLOCK);
        let iv: &[u8; BLOCK] = iv.try_into().map_err(|_| PinProtocolError::Protocol)?;
        aes256_cbc_decrypt(&self.aes_key, iv, body)
    }

    /// The HMAC key (the authenticator side of the tests).
    #[must_use]
    pub fn hmac_key(&self) -> &[u8; 32] {
        &self.hmac_key
    }

    /// `pinHashEnc` of `pin`.
    ///
    /// # Errors
    /// [`PinProtocolError::Protocol`].
    pub fn pin_hash_enc(&self, iv: &[u8; BLOCK], pin: &Pin) -> Result<Vec<u8>, PinProtocolError> {
        self.encrypt(iv, pin.hash16().as_slice())
    }
}

/// `authenticate(token, message)` of `protocol`: the `pinUvAuthParam` bytes (16 for protocol 1,
/// 32 for protocol 2).
///
/// # Errors
/// [`PinProtocolError::Protocol`] for an unknown protocol.
pub fn authenticate(
    protocol: u8,
    token: &[u8],
    message: &[u8],
) -> Result<Zeroizing<Vec<u8>>, PinProtocolError> {
    let mac = hmac_sha256(token, &[message])?;
    let param = match protocol {
        1 => mac.get(..16).ok_or(PinProtocolError::Protocol)?,
        2 => mac.as_slice(),
        _ => return Err(PinProtocolError::Protocol),
    };
    Ok(Zeroizing::new(param.to_vec()))
}

/// The platform's ephemeral key-agreement key; the scalar is zeroized on drop.
pub struct PlatformKey {
    secret: SecretKey,
}

impl core::fmt::Debug for PlatformKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("PlatformKey(<redacted>)")
    }
}

impl PlatformKey {
    /// A key from 32 random bytes (an out-of-range draw is refused; draw again).
    ///
    /// # Errors
    /// [`PinProtocolError::Protocol`].
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, PinProtocolError> {
        let secret = SecretKey::from_slice(bytes).map_err(|_| PinProtocolError::Protocol)?;
        Ok(Self { secret })
    }

    /// The SEC1 uncompressed public point sent to the key.
    #[must_use]
    pub fn public_sec1(&self) -> [u8; SEC1_POINT_LEN] {
        let point = self.secret.public_key().to_sec1_point(false);
        let mut out = [0u8; SEC1_POINT_LEN];
        for (dst, src) in out.iter_mut().zip(point.as_bytes().iter()) {
            *dst = *src;
        }
        out
    }

    /// ECDH with the key's point and the protocol's KDF. `Z` and the shared point's
    /// coordinates are zeroized.
    ///
    /// # Errors
    /// [`PinProtocolError::Protocol`] for a point off the curve or an unknown protocol.
    pub fn agree(&self, protocol: u8, peer_sec1: &[u8]) -> Result<SharedSecret, PinProtocolError> {
        let peer = PublicKey::from_sec1_bytes(peer_sec1).map_err(|_| PinProtocolError::Protocol)?;
        let mut shared =
            core::ops::Mul::mul(peer.to_projective(), *self.secret.to_nonzero_scalar()).to_affine();
        let mut x = shared.x();
        let mut z = Zeroizing::new([0u8; 32]);
        z.copy_from_slice(&x);
        x.as_mut_slice().zeroize();
        shared.zeroize();
        SharedSecret::derive(protocol, &z)
    }
}

/// The PAM side of one protocol-2 relay step: agrees a key with `key_agreement` (the security
/// key's point the daemon relayed) using `platform_secret` (32 random bytes) and encrypts the
/// PIN hash under `iv`. Returns the platform public point, the shared secret (kept by the caller
/// to decrypt the token) and `pinHashEnc`.
///
/// # Errors
/// [`PinProtocolError::Protocol`] for an out-of-range scalar, a point off the curve or a size
/// mismatch.
pub fn relay_pin_hash(
    platform_secret: &[u8; 32],
    iv: &[u8; BLOCK],
    key_agreement: &[u8; SEC1_POINT_LEN],
    pin: &Pin,
) -> Result<([u8; SEC1_POINT_LEN], SharedSecret, [u8; PIN_HASH_ENC_LEN]), PinProtocolError> {
    let platform = PlatformKey::from_bytes(platform_secret)?;
    let shared = platform.agree(RELAY_PROTOCOL, key_agreement)?;
    let encrypted = shared.pin_hash_enc(iv, pin)?;
    let pin_hash_enc: [u8; PIN_HASH_ENC_LEN] = encrypted
        .as_slice()
        .try_into()
        .map_err(|_| PinProtocolError::Protocol)?;
    Ok((platform.public_sec1(), shared, pin_hash_enc))
}

/// The PAM side of the last relay step: decrypts the protocol-2 PIN token and returns the
/// `pinUvAuthParam` of `client_data_hash`. The token is zeroized.
///
/// # Errors
/// [`PinProtocolError::Protocol`] for a token of the wrong size.
pub fn relay_pin_uv_auth_param(
    shared: &SharedSecret,
    token_enc: &[u8; TOKEN_ENC_LEN],
    client_data_hash: &[u8; 32],
) -> Result<Zeroizing<[u8; PIN_UV_AUTH_PARAM_LEN]>, PinProtocolError> {
    if shared.protocol() != RELAY_PROTOCOL {
        return Err(PinProtocolError::Protocol);
    }
    let token = shared.decrypt(token_enc)?;
    if token.len() != TOKEN_LEN {
        return Err(PinProtocolError::Protocol);
    }
    let param = authenticate(RELAY_PROTOCOL, &token, client_data_hash)?;
    let mut out = Zeroizing::new([0u8; PIN_UV_AUTH_PARAM_LEN]);
    if param.len() != PIN_UV_AUTH_PARAM_LEN {
        return Err(PinProtocolError::Protocol);
    }
    out.copy_from_slice(&param);
    Ok(out)
}
