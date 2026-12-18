//! The plain-stick rotating pad (convenience mode, in the style of `pam_usb`).
//!
//! A plain USB stick has no secure element: `dd` copies it. The stick holds one random pad;
//! the PC keeps only its digest. Every successful use writes a fresh pad to the stick and
//! retires the old digest into a bounded history. A copy is therefore detected the first time
//! a *retired* pad is presented, that is after one rotation — never before. A detected copy
//! marks the key compromised until it is re-enrolled. This is why the plain stick is accepted
//! only together with the face ([`crate::KeyPolicy`]).
//!
//! A verified pad ([`PadProof`]) is not a factor yet: only [`CommittedStick`], returned by
//! [`crate::CredentialStore::commit_stick`] once the next pad is confirmed on the stick, reaches
//! [`crate::decide`]. A stick is therefore never accepted without a rotation, so a copy cannot
//! be used again and again without ever being detected (GitHub #817 PR 4).

use std::fmt;

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::hex;
use crate::ids::{KeyId, UserName};
use crate::mode::KeyFactor;

/// Retired digests kept for clone detection.
pub const PAD_HISTORY: usize = 16;
/// First line of the pad file on the stick.
pub const PAD_FILE_HEADER: &str = "soos-hwkey-pad v1";
/// Largest pad file accepted.
pub const MAX_PAD_FILE_LEN: usize = 256;
/// Domain separation of the pad digest.
const PAD_DOMAIN: &[u8] = b"soos-hwkey-pad-v1\0";

/// A plain-stick check refused; fixed English reason classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadError {
    /// No plain stick with this key id for this user.
    UnknownKey,
    /// The key was revoked.
    Revoked,
    /// A copy was detected earlier; re-enrol the stick.
    Compromised,
    /// A retired pad was presented: the stick was copied. The key is now compromised.
    CloneDetected,
    /// The pad matches nothing (garbage or another stick); nothing changes.
    Mismatch,
    /// The pad file is not canonical.
    Malformed,
    /// No rotation waits for confirmation.
    NoPendingRotation,
    /// The pending rotation is not the one this proof started (another attempt rotated the
    /// stick meanwhile); nothing is confirmed.
    Superseded,
}

impl fmt::Display for PadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownKey => "no such plain stick for this user",
            Self::Revoked => "plain stick was revoked",
            Self::Compromised => "plain stick is compromised; enrol it again",
            Self::CloneDetected => "plain stick copy detected; the key is now compromised",
            Self::Mismatch => "plain stick pad does not match",
            Self::Malformed => "plain stick pad file is malformed",
            Self::NoPendingRotation => "no plain stick rotation is pending",
            Self::Superseded => "plain stick rotation was superseded by another attempt",
        })
    }
}

impl std::error::Error for PadError {}

/// 32 random pad bytes; redacted in `Debug` and wiped when dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct PadSecret([u8; 32]);

impl Drop for PadSecret {
    fn drop(&mut self) {
        self.0.fill(0);
        // Keeps the wipe from being optimised away (the crate takes no `zeroize` dependency).
        std::hint::black_box(&self.0);
    }
}

impl PadSecret {
    /// A pad from random bytes.
    ///
    /// # Errors
    /// [`PadError::Malformed`] for an all-zero pad.
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, PadError> {
        if bytes == [0; 32] {
            return Err(PadError::Malformed);
        }
        Ok(Self(bytes))
    }
}

impl fmt::Debug for PadSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PadSecret(<redacted>)")
    }
}

/// The content of the pad file on the stick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickPad {
    key_id: KeyId,
    generation: u64,
    secret: PadSecret,
}

impl StickPad {
    /// A pad file content.
    #[must_use]
    pub fn new(key_id: KeyId, generation: u64, secret: PadSecret) -> Self {
        Self {
            key_id,
            generation,
            secret,
        }
    }

    /// The key it belongs to.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The rotation generation.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn digest(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(PAD_DOMAIN);
        hasher.update(self.key_id.as_bytes());
        hasher.update(self.generation.to_be_bytes());
        hasher.update(self.secret.0);
        hasher.finalize().into()
    }
}

/// The canonical pad file: header, key id, generation, pad, one per line.
#[must_use]
pub fn encode_stick_pad(pad: &StickPad) -> String {
    format!(
        "{PAD_FILE_HEADER}\n{}\n{}\n{}\n",
        pad.key_id.to_hex(),
        pad.generation,
        hex::encode(&pad.secret.0)
    )
}

/// Decodes a canonical pad file (anything else is refused).
///
/// # Errors
/// [`PadError::Malformed`].
pub fn decode_stick_pad(bytes: &[u8]) -> Result<StickPad, PadError> {
    if bytes.len() > MAX_PAD_FILE_LEN {
        return Err(PadError::Malformed);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| PadError::Malformed)?;
    let mut lines = text.split('\n');
    let (Some(PAD_FILE_HEADER), Some(id), Some(generation), Some(secret), Some(""), None) = (
        lines.next(),
        lines.next(),
        lines.next(),
        lines.next(),
        lines.next(),
        lines.next(),
    ) else {
        return Err(PadError::Malformed);
    };
    let key_id = KeyId::parse(id).map_err(|_| PadError::Malformed)?;
    let generation = parse_canonical_u64(generation).ok_or(PadError::Malformed)?;
    let secret = PadSecret::from_bytes(hex::decode_array(secret).ok_or(PadError::Malformed)?)?;
    let pad = StickPad::new(key_id, generation, secret);
    if encode_stick_pad(&pad).as_bytes() != bytes {
        return Err(PadError::Malformed);
    }
    Ok(pad)
}

/// A decimal `u64` without sign or leading zero.
pub(crate) fn parse_canonical_u64(text: &str) -> Option<u64> {
    let value: u64 = text.parse().ok()?;
    (value.to_string() == text).then_some(value)
}

/// Proof that a pad of the plain stick of `user` matched. Not a factor by itself: commit it
/// with [`crate::CredentialStore::commit_stick`] once the next pad is on the stick. It carries
/// the digest of the pad this attempt asked to write, so it confirms only its own rotation,
/// never one another attempt started meanwhile (review MAJOR-1 of #817 PR 4).
#[derive(Clone, PartialEq, Eq)]
pub struct PadProof {
    key_id: KeyId,
    user: UserName,
    pending: [u8; 32],
}

impl fmt::Debug for PadProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PadProof")
            .field("key_id", &self.key_id)
            .field("user", &self.user)
            .field("pending", &"<redacted>")
            .finish()
    }
}

impl PadProof {
    /// The stick's key id.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The user.
    #[must_use]
    pub fn user(&self) -> &UserName {
        &self.user
    }
}

/// A plain-stick use whose rotation is confirmed on the stick: the only stick input
/// [`crate::decide`] accepts, a weak factor it takes only together with a face match. Only
/// [`crate::CredentialStore::commit_stick`] builds it.
#[derive(Debug, PartialEq, Eq)]
pub struct CommittedStick {
    key_id: KeyId,
    user: UserName,
}

impl CommittedStick {
    /// The stick's key id.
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
        KeyFactor::plain_stick(&self.user)
    }
}

/// The committed proof of `proof`; used by [`crate::CredentialStore::commit_stick`].
pub(crate) fn committed(proof: &PadProof) -> CommittedStick {
    CommittedStick {
        key_id: proof.key_id,
        user: proof.user.clone(),
    }
}

/// The PC side of a plain stick (stored in its record).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PadState {
    pub(crate) generation: u64,
    pub(crate) current: [u8; 32],
    pub(crate) pending: Option<[u8; 32]>,
    pub(crate) history: Vec<[u8; 32]>,
    pub(crate) compromised: bool,
}

/// How a presented pad matched.
enum Matched {
    Current,
    Pending,
}

fn contains(list: &[[u8; 32]], digest: &[u8; 32]) -> bool {
    list.iter()
        .fold(false, |found, d| found | bool::from(d.ct_eq(digest)))
}

impl PadState {
    /// The state of a stick enrolled with `first` at generation 0.
    pub(crate) fn enroll(first: &StickPad) -> Self {
        Self {
            generation: first.generation,
            current: first.digest(),
            pending: None,
            history: Vec::new(),
            compromised: false,
        }
    }

    fn retire(&mut self, digest: [u8; 32]) {
        if self.history.len() >= PAD_HISTORY {
            self.history.remove(0);
        }
        self.history.push(digest);
    }

    /// Checks `presented`; marks the state compromised on a retired pad.
    fn check(&mut self, presented: &StickPad) -> Result<Matched, PadError> {
        if self.compromised {
            return Err(PadError::Compromised);
        }
        let digest = presented.digest();
        if presented.generation == self.generation && bool::from(digest.ct_eq(&self.current)) {
            return Ok(Matched::Current);
        }
        if let Some(pending) = self.pending {
            if Some(presented.generation) == self.generation.checked_add(1)
                && bool::from(digest.ct_eq(&pending))
            {
                return Ok(Matched::Pending);
            }
        }
        if contains(&self.history, &digest) {
            self.compromised = true;
            return Err(PadError::CloneDetected);
        }
        Err(PadError::Mismatch)
    }

    /// Promotes the pending pad: the current one is retired.
    fn promote(&mut self) -> Result<(), PadError> {
        let pending = self.pending.take().ok_or(PadError::NoPendingRotation)?;
        let next = self.generation.checked_add(1).ok_or(PadError::Malformed)?;
        let old = std::mem::replace(&mut self.current, pending);
        self.retire(old);
        self.generation = next;
        Ok(())
    }

    /// Verifies `presented` and starts the next rotation with `next`; returns the pad to write.
    pub(crate) fn verify_and_rotate(
        &mut self,
        key_id: KeyId,
        presented: &StickPad,
        next: PadSecret,
    ) -> Result<StickPad, PadError> {
        if let Matched::Pending = self.check(presented)? {
            self.promote()?;
        }
        // A pending pad that is replaced may have reached a stick: retire it too.
        if let Some(abandoned) = self.pending.take() {
            self.retire(abandoned);
        }
        let generation = self.generation.checked_add(1).ok_or(PadError::Malformed)?;
        let pad = StickPad::new(key_id, generation, next);
        self.pending = Some(pad.digest());
        Ok(pad)
    }

    /// The new pad reached the stick, without a proof (test support only; review of #817 PR 4:
    /// production confirms through [`Self::confirm_proof`]).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn confirm(&mut self) -> Result<(), PadError> {
        if self.compromised {
            return Err(PadError::Compromised);
        }
        self.promote()
    }

    /// The pad of `proof` reached the stick: confirms only when the pending rotation is the
    /// one `proof` started.
    pub(crate) fn confirm_proof(&mut self, proof: &PadProof) -> Result<(), PadError> {
        if self.compromised {
            return Err(PadError::Compromised);
        }
        let pending = self.pending.ok_or(PadError::NoPendingRotation)?;
        if !bool::from(pending.ct_eq(&proof.pending)) {
            return Err(PadError::Superseded);
        }
        self.promote()
    }
}

/// The proof of a verified pad whose next pad is `written`; used by
/// [`crate::CredentialStore::verify_stick`].
pub(crate) fn proof(key_id: KeyId, user: &UserName, written: &StickPad) -> PadProof {
    PadProof {
        key_id,
        user: user.clone(),
        pending: written.digest(),
    }
}
