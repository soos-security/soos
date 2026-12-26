//! Single-use, expiring challenges. The daemon issues a random nonce per attempt; the
//! authenticator signs the `clientDataHash` derived from it, the user and the purpose; the
//! answer is checked against the consumed challenge, so a recorded answer never verifies twice.

use std::fmt;

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::ids::UserName;

/// Bytes of a nonce.
pub const NONCE_BYTES: usize = 32;
/// Longest challenge lifetime: the PIN prompt and the touch must fit in it.
pub const MAX_CHALLENGE_TTL_MS: u64 = 30_000;
/// Most challenges in flight; the oldest is evicted beyond it (its attempt then fails closed).
pub const MAX_OUTSTANDING_CHALLENGES: usize = 4;
/// Domain separation of the `clientDataHash`.
const CLIENT_DATA_DOMAIN: &[u8] = b"soos-hwkey-assertion-v1\0";

/// What a challenge may prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// An unlock: touch (UP) and PIN (UV) required.
    Unlock,
    /// A silent presence check: arms the removal lock and picks the key of an unlock (GitHub
    /// #928); never unlocks.
    Presence,
}

impl Purpose {
    fn tag(self) -> u8 {
        match self {
            Self::Unlock => 1,
            Self::Presence => 2,
        }
    }
}

/// A random nonce; redacted in `Debug`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Nonce([u8; NONCE_BYTES]);

impl Nonce {
    /// A nonce from random bytes.
    ///
    /// # Errors
    /// [`ChallengeError::AllZeroNonce`].
    pub fn from_bytes(bytes: [u8; NONCE_BYTES]) -> Result<Self, ChallengeError> {
        if bytes == [0; NONCE_BYTES] {
            return Err(ChallengeError::AllZeroNonce);
        }
        Ok(Self(bytes))
    }

    /// The raw bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; NONCE_BYTES] {
        &self.0
    }

    fn ct_eq(&self, other: &Self) -> bool {
        bool::from(self.0.ct_eq(&other.0))
    }
}

impl fmt::Debug for Nonce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Nonce(<redacted>)")
    }
}

/// A challenge refused; fixed English reason classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeError {
    /// An all-zero nonce.
    AllZeroNonce,
    /// A lifetime of 0 or more than [`MAX_CHALLENGE_TTL_MS`].
    InvalidLifetime,
    /// The nonce is already in flight.
    DuplicateNonce,
    /// No such challenge in flight (never issued, consumed, or evicted).
    Unknown,
    /// The challenge outlived its lifetime (it is consumed anyway).
    Expired,
}

impl fmt::Display for ChallengeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AllZeroNonce => "nonce is all zero",
            Self::InvalidLifetime => "challenge lifetime is out of bounds",
            Self::DuplicateNonce => "nonce is already in flight",
            Self::Unknown => "challenge is unknown or already used",
            Self::Expired => "challenge expired",
        })
    }
}

impl std::error::Error for ChallengeError {}

/// What the daemon sends to the authenticator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssuedChallenge {
    /// The nonce that identifies the challenge when the answer comes back.
    pub nonce: Nonce,
    /// The 32-byte `clientDataHash` of `authenticatorGetAssertion`.
    pub client_data_hash: [u8; 32],
}

/// A consumed challenge: the only input [`crate::verify_unlock`] accepts. Not `Clone`: one
/// consumed challenge verifies at most one answer (review MINOR-4 of #817).
#[derive(Debug, PartialEq, Eq)]
pub struct Challenge {
    nonce: Nonce,
    user: UserName,
    purpose: Purpose,
}

impl Challenge {
    /// The user the challenge was issued for.
    #[must_use]
    pub fn user(&self) -> &UserName {
        &self.user
    }

    /// The purpose.
    #[must_use]
    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

    /// `SHA-256(domain || purpose || len(user) || user || nonce)`.
    #[must_use]
    pub fn client_data_hash(&self) -> [u8; 32] {
        client_data_hash(&self.nonce, &self.user, self.purpose)
    }
}

fn client_data_hash(nonce: &Nonce, user: &UserName, purpose: Purpose) -> [u8; 32] {
    let name = user.as_str().as_bytes();
    let mut hasher = Sha256::new();
    hasher.update(CLIENT_DATA_DOMAIN);
    hasher.update([purpose.tag()]);
    hasher.update([u8::try_from(name.len()).unwrap_or(u8::MAX)]);
    hasher.update(name);
    hasher.update(nonce.as_bytes());
    hasher.finalize().into()
}

struct Pending {
    challenge: Challenge,
    issued_ms: u64,
    ttl_ms: u64,
}

/// The challenges in flight; bounded by [`MAX_OUTSTANDING_CHALLENGES`].
#[derive(Default)]
pub struct ChallengeBook {
    pending: Vec<Pending>,
}

impl ChallengeBook {
    /// An empty book.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Challenges in flight.
    #[must_use]
    pub fn outstanding(&self) -> usize {
        self.pending.len()
    }

    /// Records a challenge for `user` issued at `now_ms` for `ttl_ms`.
    ///
    /// # Errors
    /// [`ChallengeError::InvalidLifetime`] or [`ChallengeError::DuplicateNonce`].
    pub fn issue(
        &mut self,
        nonce: Nonce,
        user: &UserName,
        purpose: Purpose,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<IssuedChallenge, ChallengeError> {
        if ttl_ms == 0 || ttl_ms > MAX_CHALLENGE_TTL_MS {
            return Err(ChallengeError::InvalidLifetime);
        }
        self.pending
            .retain(|p| now_ms.saturating_sub(p.issued_ms) <= p.ttl_ms);
        if self.pending.iter().any(|p| p.challenge.nonce.ct_eq(&nonce)) {
            return Err(ChallengeError::DuplicateNonce);
        }
        while self.pending.len() >= MAX_OUTSTANDING_CHALLENGES {
            self.pending.remove(0);
        }
        let challenge = Challenge {
            nonce,
            user: user.clone(),
            purpose,
        };
        let issued = IssuedChallenge {
            nonce,
            client_data_hash: challenge.client_data_hash(),
        };
        self.pending.push(Pending {
            challenge,
            issued_ms: now_ms,
            ttl_ms,
        });
        Ok(issued)
    }

    /// Removes the challenge of `nonce` (always single use) and returns it if still valid at
    /// `now_ms`. A clock that stepped back counts as no time elapsed.
    ///
    /// # Errors
    /// [`ChallengeError::Unknown`] or [`ChallengeError::Expired`].
    pub fn consume(&mut self, nonce: &Nonce, now_ms: u64) -> Result<Challenge, ChallengeError> {
        let index = self
            .pending
            .iter()
            .position(|p| p.challenge.nonce.ct_eq(nonce))
            .ok_or(ChallengeError::Unknown)?;
        let pending = self.pending.remove(index);
        if now_ms.saturating_sub(pending.issued_ms) > pending.ttl_ms {
            return Err(ChallengeError::Expired);
        }
        Ok(pending.challenge)
    }
}
