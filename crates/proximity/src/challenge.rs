//! Wire format of the signed proximity challenge of sub-issue C (#684), fixed early so the
//! Android and Wear OS apps can implement it. Nothing in this slice verifies a signature.
//!
//! Layout (71 bytes, big-endian integers):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 6 | magic `SOOSPX` |
//! | 6 | 1 | version `1` |
//! | 7 | 32 | nonce (random, never all-zero) |
//! | 39 | 16 | PC id |
//! | 55 | 8 | issued at (Unix ms, PC clock) |
//! | 63 | 8 | expires at (Unix ms, PC clock), at most 5 s after issue |
//!
//! The device signs `SIGNING_DOMAIN || encoding` with its P-256 key; the response is the raw
//! 64-byte `r || s` signature.

use std::fmt;

/// Magic prefix.
pub const CHALLENGE_MAGIC: [u8; 6] = *b"SOOSPX";
/// Only supported version.
pub const CHALLENGE_VERSION: u8 = 1;
/// Nonce length.
pub const NONCE_LEN: usize = 32;
/// PC id length.
pub const PC_ID_LEN: usize = 16;
/// Encoded challenge length.
pub const CHALLENGE_LEN: usize = 71;
/// Raw P-256 `r || s` signature length.
pub const SIGNATURE_LEN: usize = 64;
/// Longest challenge lifetime: short, against relays (ADR 2026-12-12).
pub const MAX_CHALLENGE_LIFETIME_MS: u64 = 5_000;
/// Domain separation prefix of the signed bytes.
pub const SIGNING_DOMAIN: &[u8] = b"soos-proximity-challenge-v1\0";

const MAGIC_END: usize = 6;
const VERSION_AT: usize = 6;
const NONCE_START: usize = 7;
const PC_ID_START: usize = 39;
const ISSUED_START: usize = 55;
const EXPIRES_START: usize = 63;

/// A refused challenge or signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeError {
    /// Not exactly the expected number of bytes.
    WrongLength {
        /// Expected length.
        expected: usize,
        /// Received length.
        actual: usize,
    },
    /// The magic prefix is wrong.
    BadMagic,
    /// Unknown version.
    UnsupportedVersion(u8),
    /// The nonce is all-zero.
    ZeroNonce,
    /// `expires_at <= issued_at`.
    ExpiryNotAfterIssue,
    /// The lifetime exceeds [`MAX_CHALLENGE_LIFETIME_MS`].
    LifetimeTooLong,
}

impl fmt::Display for ChallengeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { expected, actual } => write!(
                f,
                "proximity challenge field must be {expected} bytes, got {actual}"
            ),
            Self::BadMagic => f.write_str("proximity challenge has a wrong magic prefix"),
            Self::UnsupportedVersion(v) => {
                write!(f, "proximity challenge version {v} is not supported")
            }
            Self::ZeroNonce => f.write_str("proximity challenge nonce is all-zero"),
            Self::ExpiryNotAfterIssue => {
                f.write_str("proximity challenge expires before or when it is issued")
            }
            Self::LifetimeTooLong => write!(
                f,
                "proximity challenge lifetime exceeds {MAX_CHALLENGE_LIFETIME_MS} ms"
            ),
        }
    }
}

impl std::error::Error for ChallengeError {}

/// Identifier of the PC that issues challenges (random, chosen at install).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PcId([u8; PC_ID_LEN]);

impl PcId {
    /// Wraps raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; PC_ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; PC_ID_LEN] {
        &self.0
    }
}

/// A validated challenge.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProximityChallenge {
    nonce: [u8; NONCE_LEN],
    pc_id: PcId,
    issued_at_ms: u64,
    expires_at_ms: u64,
}

impl ProximityChallenge {
    /// Builds a challenge; refuses an all-zero nonce and a lifetime outside
    /// `1..=MAX_CHALLENGE_LIFETIME_MS`.
    pub fn new(
        nonce: [u8; NONCE_LEN],
        pc_id: PcId,
        issued_at_ms: u64,
        expires_at_ms: u64,
    ) -> Result<Self, ChallengeError> {
        if nonce == [0; NONCE_LEN] {
            return Err(ChallengeError::ZeroNonce);
        }
        let lifetime = expires_at_ms
            .checked_sub(issued_at_ms)
            .filter(|l| *l > 0)
            .ok_or(ChallengeError::ExpiryNotAfterIssue)?;
        if lifetime > MAX_CHALLENGE_LIFETIME_MS {
            return Err(ChallengeError::LifetimeTooLong);
        }
        Ok(Self {
            nonce,
            pc_id,
            issued_at_ms,
            expires_at_ms,
        })
    }

    /// Nonce.
    #[must_use]
    pub const fn nonce(&self) -> &[u8; NONCE_LEN] {
        &self.nonce
    }

    /// Issuing PC.
    #[must_use]
    pub const fn pc_id(&self) -> &PcId {
        &self.pc_id
    }

    /// Issue time (Unix ms).
    #[must_use]
    pub const fn issued_at_ms(&self) -> u64 {
        self.issued_at_ms
    }

    /// Expiry time (Unix ms), exclusive.
    #[must_use]
    pub const fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }

    /// `true` when `issued_at <= now < expires_at`.
    #[must_use]
    pub const fn is_live_at(&self, now_ms: u64) -> bool {
        self.issued_at_ms <= now_ms && now_ms < self.expires_at_ms
    }

    /// The 71-byte encoding.
    #[must_use]
    pub fn encode(&self) -> [u8; CHALLENGE_LEN] {
        let mut out = [0_u8; CHALLENGE_LEN];
        let parts: [(usize, &[u8]); 6] = [
            (0, &CHALLENGE_MAGIC),
            (VERSION_AT, &[CHALLENGE_VERSION]),
            (NONCE_START, &self.nonce),
            (PC_ID_START, &self.pc_id.0),
            (ISSUED_START, &self.issued_at_ms.to_be_bytes()),
            (EXPIRES_START, &self.expires_at_ms.to_be_bytes()),
        ];
        for (start, bytes) in parts {
            if let Some(dest) = start
                .checked_add(bytes.len())
                .and_then(|end| out.get_mut(start..end))
            {
                dest.copy_from_slice(bytes);
            }
        }
        out
    }

    /// Decodes and validates exactly [`CHALLENGE_LEN`] bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ChallengeError> {
        let bytes: &[u8; CHALLENGE_LEN] =
            bytes.try_into().map_err(|_| ChallengeError::WrongLength {
                expected: CHALLENGE_LEN,
                actual: bytes.len(),
            })?;
        if bytes.get(..MAGIC_END) != Some(&CHALLENGE_MAGIC[..]) {
            return Err(ChallengeError::BadMagic);
        }
        let version = bytes.get(VERSION_AT).copied().unwrap_or(0);
        if version != CHALLENGE_VERSION {
            return Err(ChallengeError::UnsupportedVersion(version));
        }
        let nonce: [u8; NONCE_LEN] = field(bytes, NONCE_START)?;
        let pc_id: [u8; PC_ID_LEN] = field(bytes, PC_ID_START)?;
        let issued = u64::from_be_bytes(field(bytes, ISSUED_START)?);
        let expires = u64::from_be_bytes(field(bytes, EXPIRES_START)?);
        Self::new(nonce, PcId(pc_id), issued, expires)
    }

    /// The bytes the device signs: [`SIGNING_DOMAIN`] followed by the encoding.
    #[must_use]
    pub fn signing_input(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SIGNING_DOMAIN.len().saturating_add(CHALLENGE_LEN));
        out.extend_from_slice(SIGNING_DOMAIN);
        out.extend_from_slice(&self.encode());
        out
    }
}

fn field<const N: usize>(
    bytes: &[u8; CHALLENGE_LEN],
    start: usize,
) -> Result<[u8; N], ChallengeError> {
    start
        .checked_add(N)
        .and_then(|end| bytes.get(start..end))
        .and_then(|s| <[u8; N]>::try_from(s).ok())
        .ok_or(ChallengeError::WrongLength {
            expected: CHALLENGE_LEN,
            actual: CHALLENGE_LEN,
        })
}

impl fmt::Debug for ProximityChallenge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProximityChallenge")
            .field("issued_at_ms", &self.issued_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

/// Raw P-256 `r || s` signature of a challenge, exact length only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ChallengeSignature([u8; SIGNATURE_LEN]);

impl ChallengeSignature {
    /// Accepts exactly [`SIGNATURE_LEN`] bytes.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, ChallengeError> {
        bytes
            .try_into()
            .map(Self)
            .map_err(|_| ChallengeError::WrongLength {
                expected: SIGNATURE_LEN,
                actual: bytes.len(),
            })
    }

    /// Raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; SIGNATURE_LEN] {
        &self.0
    }
}

impl fmt::Debug for ChallengeSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChallengeSignature(<redacted>)")
    }
}
