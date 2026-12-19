//! Bounded, purpose/path/binding-scoped, single-use WebAuthn challenge store (architect
//! spec §4.2).
//!
//! Pools: the authenticated pools `(Tailnet, Register)`, `(Tailnet, Unlock)`,
//! `(Tailnet, CameraView)` (ADR 2026-10-07) hold at most `MAX_PENDING_CHALLENGES` entries
//! each and never evict; the server binds every
//! tailnet unlock and camera-view challenge to its caller (`ChallengeBinding::Tailnet`, review
//! PTSN-03), which bounds each allowed login to `MAX_PENDING_CHALLENGES` entries of its own and
//! the pool to `MAX_PENDING_TAILNET_CHALLENGES`; the `(Funnel, Unlock)` and
//! `(Funnel, CameraView)` pools hold at most `MAX_PENDING_CHALLENGES` entries per web session
//! and `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` in all (GitHub #607, #614);
//! the anonymous `(Funnel, Login)` pool holds at most `MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`
//! entries, at most `MAX_LOGIN_CHALLENGES_PER_HINT` per client hint, and evicts its oldest
//! entry instead of refusing (eviction can only fail a ceremony, never admit one). An entry
//! is removed on the first `take` that names its bytes, whatever the outcome. Every
//! comparison of secret bytes is constant time.

use std::fmt;
use std::time::Duration;

use subtle::ConstantTimeEq;
use tokio::time::Instant;

use crate::identity::{ClientHint, PathClass, TailnetCaller};
use crate::{
    CHALLENGE_TTL_MS, MAX_LOGIN_CHALLENGES_PER_HINT, MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES,
    MAX_PENDING_CHALLENGES, MAX_PENDING_FUNNEL_CAMERA_CHALLENGES,
    MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES, MAX_PENDING_FUNNEL_RING_CHALLENGES,
    MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES, MAX_PENDING_TAILNET_CHALLENGES,
};
use soos_web_crypto::{CHALLENGE_BYTES, USER_HANDLE_BYTES};

/// Ceremony a challenge was issued for. Never rendered as text (invariant RMC-S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChallengePurpose {
    /// Passkey registration.
    Register,
    /// Funnel login.
    Login,
    /// Remote unlock.
    Unlock,
    /// Start of a live camera view (ADR 2026-10-07); its own pools, never an unlock.
    CameraView,
    /// Start of a find-my-PC ring (GitHub #678); its own pools, never an unlock.
    Ring,
    /// Arming of lost mode (GitHub #570); its own pools, never an unlock: a lost-mode
    /// assertion cannot unlock the PC and an unlock assertion cannot arm lost mode.
    LostMode,
    /// Disarming of the intruder alarm (GitHub #743); its own pools, never an unlock.
    IntruderDisarm,
    /// Change of the intruder alarm threshold (GitHub #839); its own pools, never an unlock or
    /// a disarm.
    IntruderThreshold,
    /// One position of the PC (GitHub #679); its own pools, never an unlock.
    Locate,
}

/// What a challenge is bound to besides purpose and path. `Debug` is redacted; the derived
/// `PartialEq` exists for tests only (production compares in constant time).
#[derive(Clone, PartialEq, Eq)]
pub enum ChallengeBinding {
    /// No extra binding (tailnet unlock).
    None,
    /// Anonymous Funnel login bucket (never compared by `take`).
    Login(ClientHint),
    /// SHA-256 of the web-session token (Funnel unlock).
    WebSession([u8; 32]),
    /// SHA-256 of the normalized enrollment code (registration).
    EnrollCode([u8; 32]),
    /// One allowed tailnet login (tailnet unlock and camera view; review PTSN-03).
    Tailnet(TailnetCaller),
}

impl fmt::Debug for ChallengeBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChallengeBinding(<redacted>)")
    }
}

impl ChallengeBinding {
    /// Constant-time binding comparison; for `Login(_)` only the variant is compared; a tailnet
    /// caller (a non-secret position) matches only itself.
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) | (Self::Login(_), Self::Login(_)) => true,
            (Self::Tailnet(a), Self::Tailnet(b)) => a == b,
            (Self::WebSession(a), Self::WebSession(b))
            | (Self::EnrollCode(a), Self::EnrollCode(b)) => bool::from(a.ct_eq(b)),
            _ => false,
        }
    }
}

/// Registration state carried by a `Register` challenge; `Debug` redacted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PendingRegistration {
    /// The user handle sent as `user.id` in the options.
    pub user_handle: [u8; USER_HANDLE_BYTES],
}

impl fmt::Debug for PendingRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PendingRegistration(<redacted>)")
    }
}

/// What a successful `take` hands back; `Debug` redacted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Login, unlock, camera-view, ring, lost-mode or intruder-disarm challenge.
    Plain,
    /// Register challenge with its pending user handle.
    Register(PendingRegistration),
}

impl fmt::Debug for Taken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain => f.write_str("Taken::Plain"),
            Self::Register(_) => f.write_str("Taken::Register(<redacted>)"),
        }
    }
}

/// One pending challenge.
struct Entry {
    bytes: [u8; CHALLENGE_BYTES],
    expires: Instant,
    class: PathClass,
    purpose: ChallengePurpose,
    binding: ChallengeBinding,
    pending: Option<PendingRegistration>,
}

impl Entry {
    fn in_pool(&self, class: PathClass, purpose: ChallengePurpose) -> bool {
        self.class == class && self.purpose == purpose
    }

    fn hint(&self) -> Option<ClientHint> {
        match self.binding {
            ChallengeBinding::Login(hint) => Some(hint),
            _ => None,
        }
    }
}

/// Pending challenges, in issuance order (oldest first). At most
/// `8 × MAX_PENDING_CHALLENGES + 8 × MAX_PENDING_TAILNET_CHALLENGES +
/// 6 × MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS + MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`
/// entries: the authenticated pools (tailnet register, unlock, camera view, ring, lost mode,
/// intruder disarm and intruder threshold, Funnel lost mode), the caller-bound tailnet pools
/// (login, unlock, camera view, ring, lost mode, intruder disarm, intruder threshold, locate)
/// and the per-session Funnel pools (unlock, camera view, ring, intruder disarm, intruder
/// threshold, locate). The caller-bound tailnet entries
/// count in their `(class, purpose)` pool together with any unbound one.
#[derive(Default)]
pub struct ChallengeStore {
    entries: Vec<Entry>,
}

impl fmt::Debug for ChallengeStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChallengeStore(<redacted>)")
    }
}

/// The pool a `(class, purpose, binding)` triple belongs to.
enum Pool {
    /// Bounded by `MAX_PENDING_CHALLENGES`, never evicts.
    Authenticated,
    /// The tailnet login (GitHub #751), unlock or camera-view entries of one allowed login: at most
    /// `MAX_PENDING_CHALLENGES` of them and `MAX_PENDING_TAILNET_CHALLENGES` in the whole
    /// `(class, purpose)` pool, never evicts (review PTSN-03).
    Caller(TailnetCaller),
    /// The Funnel unlock, camera-view, ring and intruder-disarm pools (security review
    /// 2026-11-10, GitHub #607, #614): at most `MAX_PENDING_CHALLENGES` per web session and
    /// `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` in all, never evicts; one session cannot
    /// fill another's share.
    PerSession([u8; 32]),
    /// The anonymous Funnel login pool of one hint.
    Anonymous(ClientHint),
}

fn pool_of(
    class: PathClass,
    purpose: ChallengePurpose,
    binding: &ChallengeBinding,
) -> Option<Pool> {
    match (class, purpose, binding) {
        (PathClass::Funnel, ChallengePurpose::Login, ChallengeBinding::Login(hint)) => {
            Some(Pool::Anonymous(*hint))
        }
        (
            PathClass::Tailnet,
            ChallengePurpose::Login
            | ChallengePurpose::Unlock
            | ChallengePurpose::CameraView
            | ChallengePurpose::Ring
            | ChallengePurpose::LostMode
            | ChallengePurpose::IntruderDisarm
            | ChallengePurpose::IntruderThreshold
            | ChallengePurpose::Locate,
            ChallengeBinding::Tailnet(caller),
        ) => Some(Pool::Caller(*caller)),
        (PathClass::Tailnet, ChallengePurpose::Register, ChallengeBinding::EnrollCode(_))
        | (PathClass::Tailnet, ChallengePurpose::Unlock, ChallengeBinding::None)
        | (PathClass::Tailnet, ChallengePurpose::CameraView, ChallengeBinding::None)
        | (PathClass::Tailnet, ChallengePurpose::Ring, ChallengeBinding::None)
        | (PathClass::Tailnet, ChallengePurpose::LostMode, ChallengeBinding::None)
        | (PathClass::Tailnet, ChallengePurpose::IntruderDisarm, ChallengeBinding::None)
        | (PathClass::Tailnet, ChallengePurpose::IntruderThreshold, ChallengeBinding::None)
        | (PathClass::Funnel, ChallengePurpose::LostMode, ChallengeBinding::WebSession(_)) => {
            Some(Pool::Authenticated)
        }
        (
            PathClass::Funnel,
            ChallengePurpose::Unlock
            | ChallengePurpose::CameraView
            | ChallengePurpose::Ring
            | ChallengePurpose::IntruderDisarm
            | ChallengePurpose::IntruderThreshold
            | ChallengePurpose::Locate,
            ChallengeBinding::WebSession(hash),
        ) => Some(Pool::PerSession(*hash)),
        _ => None,
    }
}

impl ChallengeStore {
    /// Empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes the first (oldest) entry matching `predicate`; true when one was removed.
    fn remove_oldest(&mut self, predicate: impl Fn(&Entry) -> bool) -> bool {
        match self.entries.iter().position(predicate) {
            Some(index) => {
                self.entries.remove(index);
                true
            }
            None => false,
        }
    }

    /// Purges expired entries of the pool, then stores `bytes` with `expires = now +
    /// CHALLENGE_TTL_MS`. `pending` must be `Some` exactly when `purpose == Register`, and
    /// the binding must fit the pool, else [`ChallengeError::Mismatch`] (nothing stored).
    /// Authenticated pools refuse when full ([`ChallengeError::PoolFull`]); the anonymous
    /// login pool first evicts the hint's oldest entry when the hint is at
    /// `MAX_LOGIN_CHALLENGES_PER_HINT`, then the pool's oldest when the pool is full. Returns
    /// the number of entries evicted (0..=2).
    ///
    /// # Errors
    ///
    /// [`ChallengeError::PoolFull`], [`ChallengeError::Mismatch`].
    pub fn issue(
        &mut self,
        now: Instant,
        class: PathClass,
        purpose: ChallengePurpose,
        binding: ChallengeBinding,
        pending: Option<PendingRegistration>,
        bytes: [u8; CHALLENGE_BYTES],
    ) -> Result<usize, ChallengeError> {
        if pending.is_some() != (purpose == ChallengePurpose::Register) {
            return Err(ChallengeError::Mismatch);
        }
        let pool = pool_of(class, purpose, &binding).ok_or(ChallengeError::Mismatch)?;
        self.entries
            .retain(|e| !(e.in_pool(class, purpose) && e.expires <= now));
        let in_pool = self
            .entries
            .iter()
            .filter(|e| e.in_pool(class, purpose))
            .count();
        let mut evicted = 0usize;
        match pool {
            Pool::Authenticated => {
                if in_pool >= MAX_PENDING_CHALLENGES {
                    return Err(ChallengeError::PoolFull);
                }
            }
            Pool::Caller(caller) => {
                let of_caller = self
                    .entries
                    .iter()
                    .filter(|e| {
                        e.in_pool(class, purpose)
                            && matches!(e.binding, ChallengeBinding::Tailnet(c) if c == caller)
                    })
                    .count();
                if of_caller >= MAX_PENDING_CHALLENGES || in_pool >= MAX_PENDING_TAILNET_CHALLENGES
                {
                    return Err(ChallengeError::PoolFull);
                }
            }
            Pool::PerSession(hash) => {
                let of_session = self
                    .entries
                    .iter()
                    .filter(|e| {
                        e.in_pool(class, purpose)
                            && matches!(
                                &e.binding,
                                ChallengeBinding::WebSession(h) if bool::from(h.ct_eq(&hash))
                            )
                    })
                    .count();
                let total = match purpose {
                    ChallengePurpose::Ring => MAX_PENDING_FUNNEL_RING_CHALLENGES,
                    ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES,
                    ChallengePurpose::IntruderThreshold => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES,
                    ChallengePurpose::CameraView => MAX_PENDING_FUNNEL_CAMERA_CHALLENGES,
                    _ => MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES,
                };
                if of_session >= MAX_PENDING_CHALLENGES || in_pool >= total {
                    return Err(ChallengeError::PoolFull);
                }
            }
            Pool::Anonymous(hint) => {
                let of_hint = self
                    .entries
                    .iter()
                    .filter(|e| e.in_pool(class, purpose) && e.hint() == Some(hint))
                    .count();
                if of_hint >= MAX_LOGIN_CHALLENGES_PER_HINT
                    && self.remove_oldest(|e| e.in_pool(class, purpose) && e.hint() == Some(hint))
                {
                    evicted = evicted.saturating_add(1);
                }
                let in_pool = self
                    .entries
                    .iter()
                    .filter(|e| e.in_pool(class, purpose))
                    .count();
                if in_pool >= MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES
                    && self.remove_oldest(|e| e.in_pool(class, purpose))
                {
                    evicted = evicted.saturating_add(1);
                }
            }
        }
        let expires = now
            .checked_add(Duration::from_millis(CHALLENGE_TTL_MS))
            .unwrap_or(now);
        self.entries.push(Entry {
            bytes,
            expires,
            class,
            purpose,
            binding,
            pending,
        });
        Ok(evicted)
    }

    /// Finds the entry whose bytes equal `bytes` (constant time per entry, every entry
    /// compared), removes it whatever the outcome, then checks expiry, class, purpose and
    /// binding (for `Login(_)` only the variant, never the hint).
    ///
    /// # Errors
    ///
    /// [`ChallengeError::Unknown`], [`ChallengeError::Expired`], [`ChallengeError::Mismatch`].
    pub fn take(
        &mut self,
        now: Instant,
        class: PathClass,
        purpose: ChallengePurpose,
        binding: &ChallengeBinding,
        bytes: &[u8; CHALLENGE_BYTES],
    ) -> Result<Taken, ChallengeError> {
        let mut found: Option<usize> = None;
        for (index, entry) in self.entries.iter().enumerate() {
            let equal = bool::from(entry.bytes.ct_eq(bytes));
            if equal && found.is_none() {
                found = Some(index);
            }
        }
        let index = found.ok_or(ChallengeError::Unknown)?;
        let entry = self.entries.remove(index);
        if now >= entry.expires {
            return Err(ChallengeError::Expired);
        }
        if entry.class != class || entry.purpose != purpose || !entry.binding.matches(binding) {
            return Err(ChallengeError::Mismatch);
        }
        Ok(match entry.pending {
            Some(pending) => Taken::Register(pending),
            None => Taken::Plain,
        })
    }

    /// Entries stored in a pool (test hook; purges nothing).
    #[must_use]
    pub fn pending(&self, class: PathClass, purpose: ChallengePurpose) -> usize {
        self.entries
            .iter()
            .filter(|e| e.in_pool(class, purpose))
            .count()
    }

    /// Anonymous login entries of one hint (test hook; purges nothing).
    #[must_use]
    pub fn pending_for_hint(&self, hint: ClientHint) -> usize {
        self.entries
            .iter()
            .filter(|e| e.in_pool(PathClass::Funnel, ChallengePurpose::Login))
            .filter(|e| e.hint() == Some(hint))
            .count()
    }
}

/// Challenge refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChallengeError {
    /// `429 too_many_challenges`.
    #[error("challenge pool full")]
    PoolFull,
    /// `403 passkey_rejected`.
    #[error("challenge unknown")]
    Unknown,
    /// `403 passkey_rejected`.
    #[error("challenge expired")]
    Expired,
    /// `403 passkey_rejected`.
    #[error("challenge mismatch")]
    Mismatch,
}
