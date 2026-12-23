//! Tap to unlock (GitHub #684, part C of the proximity epic #681; ADR 2026-12-19 "Proximity Tap
//! Unlock: Signed Challenge From the Paired Phone"): the pure verification of the phone's answer
//! to a challenge of [`crate::challenge`].
//!
//! The PC writes a fresh 71-byte [`ProximityChallenge`] to the phone while the owner's session is
//! locked and the phone is `Near`; the owner taps "Unlock" on the phone, which signs the newest
//! live challenge with its Keystore key and serves a [`TapResponse`]. [`TapUnlock::verify`]
//! decides, and every refusal is a typed [`TapRefusal`]. Only a [`TapGrant`] may lead to an
//! unlock, and the caller still runs the unlock itself.
//!
//! Three things hold together for a grant: the explicit tap (intent, enforced by the phone's key
//! policy), the signature of the paired key over a challenge this PC issued and never accepted
//! before (possession, freshness), and the `Near` state at verification time (proximity).
//! Proximity alone never unlocks. A BLE relay can still carry a genuine tap of the owner from a
//! distance: that residual is stated in the ADR and in `Docs/PROXIMITY_TAP_UNLOCK.md`.
//!
//! The signature check is a seam ([`SignatureVerifier`]): this crate stays `std` only, and the
//! daemon verifies ECDSA P-256 with the workspace `p256`. Times are caller-supplied: Unix
//! milliseconds of the PC clock for the wire fields and monotonic milliseconds for the limiter
//! and the lifetime (both must hold). Nothing here logs, and `Debug` never shows a nonce, a key
//! or a signature.

use std::fmt;

use crate::challenge::{
    ChallengeSignature, PcId, ProximityChallenge, CHALLENGE_LEN, MAX_CHALLENGE_LIFETIME_MS,
    NONCE_LEN, SIGNATURE_LEN,
};
use crate::device::{DeviceId, DevicePublicKey, PairedDevice, PUBLIC_KEY_LEN};
use crate::machine::ProximityState;

/// Magic prefix of a [`TapResponse`] (`SOOSPR`, "soos proximity response").
pub const RESPONSE_MAGIC: [u8; 6] = *b"SOOSPR";
/// The only response version this crate accepts.
pub const RESPONSE_VERSION: u8 = 1;
/// Encoded response length: magic (6), version (1), echoed challenge (71), signer public key
/// (65), raw `r || s` signature (64).
pub const RESPONSE_LEN: usize = 207;
/// Lifetime of every challenge the PC issues (the wire maximum of the foundation ADR).
pub const TAP_CHALLENGE_LIFETIME_MS: u64 = MAX_CHALLENGE_LIFETIME_MS;
/// Challenges kept open at once; issuing one more forgets the oldest.
pub const MAX_OUTSTANDING_CHALLENGES: usize = 4;
/// Accepted or refused nonces remembered against replay (a nonce outlives its challenge here).
pub const MAX_CONSUMED_NONCES: usize = 64;
/// Challenges this PC withdrew itself (context reset, eviction) remembered so a late honest
/// answer to one is [`TapRefusal::Withdrawn`], not a suspicious [`TapRefusal::UnknownChallenge`].
pub const MAX_WITHDRAWN_CHALLENGES: usize = 16;
/// Shortest time between two verified attempts; equal to `soos-remote`'s
/// `MIN_UNLOCK_INTERVAL_MS` (pinned by an invariant test).
pub const MIN_TAP_ATTEMPT_INTERVAL_MS: u64 = 2_000;
/// Suspicious refusals (malformed, wrong PC id, unknown, replayed, unpaired key, bad signature)
/// since the last grant that lock the path out.
pub const TAP_LOCKOUT_AFTER_FAILURES: u32 = 5;
/// Length of a lockout.
pub const TAP_LOCKOUT_MS: u64 = 300_000;

const MAGIC_END: usize = 6;
const VERSION_AT: usize = 6;
const CHALLENGE_START: usize = 7;
const KEY_START: usize = CHALLENGE_START + CHALLENGE_LEN;
const SIGNATURE_START: usize = KEY_START + PUBLIC_KEY_LEN;

/// Why a challenge was not issued or an answer did not unlock. Carries no nonce, key, signature
/// or address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapRefusal {
    /// `[proximity] tap_unlock` is off.
    FeatureOff,
    /// `[proximity] tap_unlock_user` is not set: no owner account, so no session may be opened.
    OwnerUnset,
    /// The candidate session belongs to another account than the configured owner.
    NotOwner,
    /// The owner's account is refused by the account guard (locked, expired, disabled, or
    /// undeterminable).
    AccountRefused,
    /// The session changed between the answer and the unlock (gone, unlocked, other user).
    SessionChanged,
    /// Lost mode is armed (#570): no proximity unlock path.
    LostMode,
    /// `[hwkey] mode` is `key_only` or `key_and_face`: the security key is required (#876).
    KeyRequired,
    /// The owner's session is not locked (or not exactly one candidate session).
    SessionNotLocked,
    /// The paired phone is not `Near` at verification time (`Away` or `Uncertain`).
    NotNear(ProximityState),
    /// Less than [`MIN_TAP_ATTEMPT_INTERVAL_MS`] since the last verified attempt.
    RateLimited,
    /// Locked out after [`TAP_LOCKOUT_AFTER_FAILURES`] suspicious refusals.
    LockedOut,
    /// The CSPRNG gave an all-zero nonce (never issued).
    ZeroNonce,
    /// The answer is not a well-formed v1 response.
    Malformed,
    /// The echoed challenge names another PC.
    WrongPcId,
    /// The echoed challenge was never issued by this PC (or was altered or forgotten).
    UnknownChallenge,
    /// The echoed challenge is one this PC withdrew itself (an honest late answer after a reset).
    Withdrawn,
    /// The nonce was already answered once.
    Replay,
    /// The challenge expired on the PC clock or on the monotonic clock.
    Expired,
    /// The answer is signed by another key than the paired phone's.
    UnpairedKey,
    /// The signature does not verify against the paired key.
    BadSignature,
    /// The same answer as the last one processed (the phone still serves it); never an attempt.
    Duplicate,
}

impl TapRefusal {
    /// Stable lowercase name for logs and status output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeatureOff => "feature_off",
            Self::OwnerUnset => "owner_unset",
            Self::NotOwner => "not_owner",
            Self::AccountRefused => "account_refused",
            Self::SessionChanged => "session_changed",
            Self::LostMode => "lost_mode",
            Self::KeyRequired => "key_required",
            Self::SessionNotLocked => "session_not_locked",
            Self::NotNear(ProximityState::Away) => "away",
            Self::NotNear(_) => "not_near",
            Self::RateLimited => "rate_limited",
            Self::LockedOut => "locked_out",
            Self::ZeroNonce => "zero_nonce",
            Self::Malformed => "malformed",
            Self::WrongPcId => "wrong_pc_id",
            Self::UnknownChallenge => "unknown_challenge",
            Self::Withdrawn => "withdrawn",
            Self::Replay => "replay",
            Self::Expired => "expired",
            Self::UnpairedKey => "unpaired_key",
            Self::BadSignature => "bad_signature",
            Self::Duplicate => "duplicate",
        }
    }

    /// Whether the refusal counts towards the lockout (an answer that an honest phone would not
    /// send). An expired honest tap and an answer to a challenge this PC withdrew itself do not
    /// count.
    #[must_use]
    pub const fn is_suspicious(self) -> bool {
        matches!(
            self,
            Self::Malformed
                | Self::WrongPcId
                | Self::UnknownChallenge
                | Self::Replay
                | Self::UnpairedKey
                | Self::BadSignature
        )
    }
}

impl fmt::Display for TapRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The conditions outside the answer, read by the caller right before each decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapContext {
    /// `[proximity] tap_unlock`.
    pub enabled: bool,
    /// `[proximity] tap_unlock_user` is set.
    pub owner_set: bool,
    /// Lost mode armed.
    pub lost_mode: bool,
    /// `KeyMode::allows_remote_unlock()` of `[hwkey] mode`.
    pub remote_unlock_allowed: bool,
    /// Exactly one candidate session, and it is locked.
    pub session_locked: bool,
    /// The fresh proximity state of the paired phone.
    pub state: ProximityState,
}

impl TapContext {
    /// The first refusal of the context, in a fixed order; `None` when every condition holds.
    #[must_use]
    pub const fn refusal(&self) -> Option<TapRefusal> {
        if !self.enabled {
            Some(TapRefusal::FeatureOff)
        } else if !self.owner_set {
            Some(TapRefusal::OwnerUnset)
        } else if self.lost_mode {
            Some(TapRefusal::LostMode)
        } else if !self.remote_unlock_allowed {
            Some(TapRefusal::KeyRequired)
        } else if !self.session_locked {
            Some(TapRefusal::SessionNotLocked)
        } else if !matches!(self.state, ProximityState::Near) {
            Some(TapRefusal::NotNear(self.state))
        } else {
            None
        }
    }
}

/// The phone's answer: the challenge it signed, its public key and the raw signature.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TapResponse {
    challenge: ProximityChallenge,
    public_key: DevicePublicKey,
    signature: ChallengeSignature,
}

impl TapResponse {
    /// Builds a response (the phone side; used by tests and the documented contract).
    #[must_use]
    pub const fn new(
        challenge: ProximityChallenge,
        public_key: DevicePublicKey,
        signature: ChallengeSignature,
    ) -> Self {
        Self {
            challenge,
            public_key,
            signature,
        }
    }

    /// The signed challenge.
    #[must_use]
    pub const fn challenge(&self) -> &ProximityChallenge {
        &self.challenge
    }

    /// The signer's public key.
    #[must_use]
    pub const fn public_key(&self) -> &DevicePublicKey {
        &self.public_key
    }

    /// The raw signature.
    #[must_use]
    pub const fn signature(&self) -> &ChallengeSignature {
        &self.signature
    }

    /// The [`RESPONSE_LEN`]-byte encoding.
    #[must_use]
    pub fn encode(&self) -> [u8; RESPONSE_LEN] {
        let mut out = [0_u8; RESPONSE_LEN];
        let challenge = self.challenge.encode();
        let parts: [(usize, &[u8]); 5] = [
            (0, &RESPONSE_MAGIC),
            (VERSION_AT, &[RESPONSE_VERSION]),
            (CHALLENGE_START, &challenge),
            (KEY_START, self.public_key.as_bytes()),
            (SIGNATURE_START, self.signature.as_bytes()),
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

    /// Decodes exactly [`RESPONSE_LEN`] bytes; anything else is [`TapRefusal::Malformed`].
    ///
    /// # Errors
    /// [`TapRefusal::Malformed`] for a wrong length, magic or version, an invalid echoed
    /// challenge or a public key that is not an uncompressed SEC1 point.
    pub fn decode(bytes: &[u8]) -> Result<Self, TapRefusal> {
        if bytes.len() != RESPONSE_LEN
            || bytes.get(..MAGIC_END) != Some(&RESPONSE_MAGIC[..])
            || bytes.get(VERSION_AT) != Some(&RESPONSE_VERSION)
        {
            return Err(TapRefusal::Malformed);
        }
        let challenge = bytes
            .get(CHALLENGE_START..KEY_START)
            .ok_or(TapRefusal::Malformed)
            .and_then(|b| ProximityChallenge::decode(b).map_err(|_| TapRefusal::Malformed))?;
        let public_key = bytes
            .get(KEY_START..SIGNATURE_START)
            .ok_or(TapRefusal::Malformed)
            .and_then(|b| {
                DevicePublicKey::from_sec1_uncompressed(b).map_err(|_| TapRefusal::Malformed)
            })?;
        let signature = SIGNATURE_START
            .checked_add(SIGNATURE_LEN)
            .and_then(|end| bytes.get(SIGNATURE_START..end))
            .ok_or(TapRefusal::Malformed)
            .and_then(|b| ChallengeSignature::from_slice(b).map_err(|_| TapRefusal::Malformed))?;
        Ok(Self {
            challenge,
            public_key,
            signature,
        })
    }
}

impl fmt::Debug for TapResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TapResponse")
            .field("challenge", &self.challenge)
            .finish_non_exhaustive()
    }
}

/// ECDSA P-256 (SHA-256) verification over `message` with the raw `r || s` `signature`. The
/// daemon implements it with the workspace `p256`; tests may script it.
pub trait SignatureVerifier {
    /// `true` only when `signature` is a valid signature of `message` by `key`.
    fn verify(&self, key: &DevicePublicKey, message: &[u8], signature: &ChallengeSignature)
        -> bool;
}

/// A verified tap: the only value that may lead to an unlock. Names the device, nothing secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapGrant {
    device: DeviceId,
}

impl TapGrant {
    /// The paired device that answered.
    #[must_use]
    pub const fn device(&self) -> &DeviceId {
        &self.device
    }
}

/// One open challenge and the monotonic time it was issued.
#[derive(Clone, Copy)]
struct Outstanding {
    challenge: ProximityChallenge,
    issued_mono_ms: u64,
}

/// The PC side of tap to unlock for one paired phone: issues challenges, remembers the open
/// ones and the answered nonces (both bounded), rate-limits and locks out, and verifies.
pub struct TapUnlock {
    pc_id: PcId,
    device: PairedDevice,
    outstanding: Vec<Outstanding>,
    consumed: Vec<[u8; NONCE_LEN]>,
    withdrawn: Vec<ProximityChallenge>,
    last_attempt_mono_ms: Option<u64>,
    failures: u32,
    locked_until_mono_ms: Option<u64>,
    last_response: Option<[u8; RESPONSE_LEN]>,
}

impl TapUnlock {
    /// A verifier for `device`, identifying this PC as `pc_id`. Holds nothing open.
    #[must_use]
    pub fn new(pc_id: PcId, device: PairedDevice) -> Self {
        Self {
            pc_id,
            device,
            outstanding: Vec::with_capacity(MAX_OUTSTANDING_CHALLENGES),
            consumed: Vec::with_capacity(MAX_CONSUMED_NONCES),
            withdrawn: Vec::with_capacity(MAX_WITHDRAWN_CHALLENGES),
            last_attempt_mono_ms: None,
            failures: 0,
            locked_until_mono_ms: None,
            last_response: None,
        }
    }

    /// This PC's id.
    #[must_use]
    pub const fn pc_id(&self) -> &PcId {
        &self.pc_id
    }

    /// Open challenges (at most [`MAX_OUTSTANDING_CHALLENGES`]).
    #[must_use]
    pub fn outstanding(&self) -> usize {
        self.outstanding.len()
    }

    /// Remembered answered nonces (at most [`MAX_CONSUMED_NONCES`]).
    #[must_use]
    pub fn consumed(&self) -> usize {
        self.consumed.len()
    }

    /// Whether the path is locked out at `now_mono_ms`.
    #[must_use]
    pub fn locked_out_at(&self, now_mono_ms: u64) -> bool {
        self.locked_until_mono_ms
            .is_some_and(|until| now_mono_ms < until)
    }

    /// The monotonic time of the last verified attempt, or of the later external attempt noted
    /// with [`TapUnlock::note_external_attempt`].
    #[must_use]
    pub const fn last_attempt_at(&self) -> Option<u64> {
        self.last_attempt_mono_ms
    }

    /// The end of the current or last lockout.
    #[must_use]
    pub const fn locked_until(&self) -> Option<u64> {
        self.locked_until_mono_ms
    }

    /// An unlock attempt on another path at `at_mono_ms` (a remote unlock permitted by the
    /// daemon; the shared rate limit of #684, owner decision of 2026-12-23): the last attempt
    /// becomes the later of the two, so [`TapUnlock::verify`] answers
    /// [`TapRefusal::RateLimited`] within [`MIN_TAP_ATTEMPT_INTERVAL_MS`] without consuming the
    /// answer. Never a failure: the lockout is not touched.
    pub fn note_external_attempt(&mut self, at_mono_ms: u64) {
        let later = self
            .last_attempt_mono_ms
            .map_or(at_mono_ms, |last| last.max(at_mono_ms));
        self.last_attempt_mono_ms = Some(later);
    }

    /// Forgets every open challenge (the context no longer allows a tap); each is remembered as
    /// withdrawn. Answered nonces, the limiter and the lockout are kept.
    pub fn clear_outstanding(&mut self) {
        let open = std::mem::take(&mut self.outstanding);
        for entry in open {
            self.withdraw(entry.challenge);
        }
    }

    fn withdraw(&mut self, challenge: ProximityChallenge) {
        if self.withdrawn.len() >= MAX_WITHDRAWN_CHALLENGES {
            self.withdrawn.remove(0);
        }
        self.withdrawn.push(challenge);
    }

    /// Challenges remembered as withdrawn (at most [`MAX_WITHDRAWN_CHALLENGES`]).
    #[must_use]
    pub fn withdrawn(&self) -> usize {
        self.withdrawn.len()
    }

    /// Issues a challenge with `nonce` (from the OS CSPRNG) at `now_unix_ms` / `now_mono_ms`,
    /// valid [`TAP_CHALLENGE_LIFETIME_MS`]; the oldest open one is forgotten past
    /// [`MAX_OUTSTANDING_CHALLENGES`].
    ///
    /// # Errors
    /// The context's refusal (open challenges are forgotten then), [`TapRefusal::LockedOut`],
    /// [`TapRefusal::ZeroNonce`], or [`TapRefusal::Malformed`] when the clock is so far ahead
    /// the expiry overflows.
    pub fn issue(
        &mut self,
        nonce: [u8; NONCE_LEN],
        context: &TapContext,
        now_unix_ms: u64,
        now_mono_ms: u64,
    ) -> Result<ProximityChallenge, TapRefusal> {
        if let Some(refusal) = context.refusal() {
            self.clear_outstanding();
            return Err(refusal);
        }
        if self.locked_out_at(now_mono_ms) {
            return Err(TapRefusal::LockedOut);
        }
        if nonce == [0; NONCE_LEN] {
            return Err(TapRefusal::ZeroNonce);
        }
        let expires = now_unix_ms
            .checked_add(TAP_CHALLENGE_LIFETIME_MS)
            .ok_or(TapRefusal::Malformed)?;
        let challenge = ProximityChallenge::new(nonce, self.pc_id, now_unix_ms, expires)
            .map_err(|_| TapRefusal::Malformed)?;
        if self.outstanding.len() >= MAX_OUTSTANDING_CHALLENGES {
            let oldest = self.outstanding.remove(0);
            self.withdraw(oldest.challenge);
        }
        self.outstanding.push(Outstanding {
            challenge,
            issued_mono_ms: now_mono_ms,
        });
        Ok(challenge)
    }

    /// Verifies the phone's `answer` at `now_unix_ms` / `now_mono_ms`.
    ///
    /// Order: duplicate of the last processed answer (ignored, not an attempt); the context
    /// (feature, lost mode, key mode, session, `Near`); lockout; rate limit (from here on the
    /// answer is one attempt); decoding; PC id; replay; issued by this PC; expiry on both
    /// clocks; the paired key; the signature. A known nonce is consumed by its first attempt,
    /// whatever the outcome. Suspicious refusals count towards the lockout; a grant resets it.
    ///
    /// # Errors
    /// One [`TapRefusal`]; nothing is unlocked.
    pub fn verify(
        &mut self,
        answer: &[u8],
        context: &TapContext,
        now_unix_ms: u64,
        now_mono_ms: u64,
        verifier: &impl SignatureVerifier,
    ) -> Result<TapGrant, TapRefusal> {
        if self
            .last_response
            .as_ref()
            .is_some_and(|last| last.as_slice() == answer)
        {
            return Err(TapRefusal::Duplicate);
        }
        if let Some(refusal) = context.refusal() {
            self.clear_outstanding();
            return Err(refusal);
        }
        if self.locked_out_at(now_mono_ms) {
            return Err(TapRefusal::LockedOut);
        }
        if self
            .last_attempt_mono_ms
            .is_some_and(|last| now_mono_ms.saturating_sub(last) < MIN_TAP_ATTEMPT_INTERVAL_MS)
        {
            return Err(TapRefusal::RateLimited);
        }
        self.last_attempt_mono_ms = Some(now_mono_ms);
        if let Ok(bytes) = <[u8; RESPONSE_LEN]>::try_from(answer) {
            self.last_response = Some(bytes);
        }
        let outcome = self.check(answer, now_unix_ms, now_mono_ms, verifier);
        match outcome {
            Ok(_) => self.failures = 0,
            Err(refusal) if refusal.is_suspicious() => {
                self.failures = self.failures.saturating_add(1);
                if self.failures >= TAP_LOCKOUT_AFTER_FAILURES {
                    self.failures = 0;
                    self.locked_until_mono_ms = now_mono_ms.checked_add(TAP_LOCKOUT_MS);
                    self.clear_outstanding();
                }
            }
            Err(_) => {}
        }
        outcome
    }

    fn check(
        &mut self,
        answer: &[u8],
        now_unix_ms: u64,
        now_mono_ms: u64,
        verifier: &impl SignatureVerifier,
    ) -> Result<TapGrant, TapRefusal> {
        let response = TapResponse::decode(answer)?;
        let challenge = response.challenge();
        if challenge.pc_id() != &self.pc_id {
            return Err(TapRefusal::WrongPcId);
        }
        let nonce = *challenge.nonce();
        if self.consumed.contains(&nonce) {
            return Err(TapRefusal::Replay);
        }
        let Some(index) = self
            .outstanding
            .iter()
            .position(|open| open.challenge.nonce() == &nonce)
        else {
            // An exact challenge this PC withdrew itself: honest, late, never suspicious.
            if let Some(at) = self.withdrawn.iter().position(|w| w == challenge) {
                self.withdrawn.remove(at);
                self.remember(nonce);
                return Err(TapRefusal::Withdrawn);
            }
            return Err(TapRefusal::UnknownChallenge);
        };
        let open = self.outstanding.remove(index);
        self.remember(nonce);
        if open.challenge != *challenge {
            return Err(TapRefusal::UnknownChallenge);
        }
        let mono_live = now_mono_ms.saturating_sub(open.issued_mono_ms) < TAP_CHALLENGE_LIFETIME_MS;
        if !mono_live || !challenge.is_live_at(now_unix_ms) {
            return Err(TapRefusal::Expired);
        }
        if response.public_key() != self.device.public_key() {
            return Err(TapRefusal::UnpairedKey);
        }
        if !verifier.verify(
            self.device.public_key(),
            &challenge.signing_input(),
            response.signature(),
        ) {
            return Err(TapRefusal::BadSignature);
        }
        Ok(TapGrant {
            device: *self.device.id(),
        })
    }

    fn remember(&mut self, nonce: [u8; NONCE_LEN]) {
        if self.consumed.len() >= MAX_CONSUMED_NONCES {
            self.consumed.remove(0);
        }
        self.consumed.push(nonce);
    }
}

impl fmt::Debug for TapUnlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TapUnlock")
            .field("outstanding", &self.outstanding.len())
            .field("consumed", &self.consumed.len())
            .field("failures", &self.failures)
            .field("locked_until_mono_ms", &self.locked_until_mono_ms)
            .finish_non_exhaustive()
    }
}
