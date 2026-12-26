//! Tap to unlock with the paired phone (GitHub #684; ADR 2026-12-19 "Proximity Tap Unlock:
//! Signed Challenge From the Paired Phone"; `Docs/PROXIMITY_TAP_UNLOCK.md`).
//!
//! Off by default (`[proximity] tap_unlock = false`): [`TapUnlockDriver::from_settings`] then
//! builds nothing, so no challenge is ever written to the phone and no code below runs.
//!
//! When on, one task of the root daemon steps every [`TAP_POLL_INTERVAL_MS`]: with the phone `Near`
//! (the fresh view of the [`ProximityGate`]), lost mode not armed, the security key mode allowing a
//! remote unlock and exactly one candidate seat session that is locked, it reads the phone's answer
//! characteristic, verifies an answer with the pure [`TapUnlock`] (replay, expiry, PC id, paired
//! key, ECDSA P-256 signature, rate limit and lockout), and otherwise writes a fresh challenge
//! every [`TAP_ISSUE_INTERVAL_MS`]. A grant leads to one logind `UnlockSession` on that session
//! through the daemon's existing client (`ZbusLogind`, the call presence unlock makes and the one
//! `soos-remote` makes for its owner); never `SetLockedHint`, never another session.
//!
//! Every BlueZ and logind call is bounded. Logs carry enums and a short device fingerprint only:
//! never a nonce, a key, a signature, an address or a session id.
//!
//! After the `UnlockSession` call returned, an accepted tap is written to the
//! [`TapNoticeBoard`] when one is wired ([`TapUnlockDriver::with_notice_board`]): `soos-remote`
//! reads it to send the activity notice (ADR item (15)). The write is one `std` mutex and never
//! waits for anyone, so the notice can neither delay nor change an unlock.
//!
//! When an [`UnlockArbiterBoard`] is wired ([`TapUnlockDriver::with_unlock_arbiter`]), the
//! rate limit is shared with the remote unlock of `soos-remote` (owner decision of 2026-12-23,
//! ADR item (16)): under the board's lock, the newest remote permit of the owner's account counts
//! as an attempt of the tap path, the answer is verified and the tap limiter (last attempt,
//! lockout) is mirrored; a grant counts as "unlock in flight" until the `UnlockSession` call
//! returned. The dispatcher answers the companion's permit requests from the board. Both read
//! `CLOCK_MONOTONIC`.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use soos_protocol::types::UnlockMethod;
use soos_proximity::{
    ChallengeSignature, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, PcId,
    SignatureVerifier, TapContext, TapRefusal, TapUnlock, CHALLENGE_LEN,
    MAX_TAP_UNLOCK_IN_FLIGHT_MS, NONCE_LEN, PC_ID_LEN, RESPONSE_LEN,
};
use tokio::sync::watch;
use tracing::{info, warn};

use super::adapter::BluezError;
use super::gate::ProximityGate;
use super::locker::LockFailure;
use super::tap_notice::TapNoticeBoard;
use super::unlock_arbiter::UnlockArbiterBoard;
use crate::config::ProximitySettings;
use crate::pipeline::{current_boot_nanos, current_monotonic_nanos};
use crate::presence::account::{AccountGuard, AccountState, UserName};
use crate::presence::logind::{
    LogindSessionState, PresenceLogind, PresenceLogindError, SessionId, ZbusLogind,
};
use crate::presence::{ACCOUNT_CHECK_TIMEOUT_MS, DBUS_CONNECT_TIMEOUT_MS};
use crate::unlock_grants::UnlockGrants;

/// Period of one tap step.
pub const TAP_POLL_INTERVAL_MS: u64 = 1_000;
/// Shortest time between two challenges written to the phone (a challenge lives 5 s, so at most
/// three are open while the owner looks at the prompt).
pub const TAP_ISSUE_INTERVAL_MS: u64 = 2_000;
/// Bound of one BlueZ call of the tap path (connect, write or read).
pub const TAP_CALL_TIMEOUT_MS: u64 = 2_000;
/// Bound of the logind part of a step (connect plus listing) and of the unlock call.
pub const TAP_LOGIND_TIMEOUT_MS: u64 = 3_000;
/// Longest answer read from the phone; anything longer is refused unread by the verifier.
pub const MAX_TAP_ANSWER_LEN: usize = 512;

/// ECDSA P-256 / SHA-256 over a raw `r || s` signature, with the workspace `p256`.
#[derive(Debug, Clone, Copy, Default)]
pub struct P256Verifier;

impl SignatureVerifier for P256Verifier {
    fn verify(
        &self,
        key: &DevicePublicKey,
        message: &[u8],
        signature: &ChallengeSignature,
    ) -> bool {
        let Ok(key) = VerifyingKey::from_sec1_bytes(key.as_bytes()) else {
            return false;
        };
        let Ok(signature) = Signature::from_slice(signature.as_bytes()) else {
            return false;
        };
        key.verify(message, &signature).is_ok()
    }
}

/// `N` bytes from the OS CSPRNG (`getrandom`), never all-zero (at most four draws).
fn random<const N: usize>() -> Option<[u8; N]> {
    (0..4).find_map(|_| {
        let mut bytes = [0_u8; N];
        getrandom::fill(&mut bytes).ok()?;
        (bytes != [0_u8; N]).then_some(bytes)
    })
}

/// A challenge nonce from the OS CSPRNG; `None` when it failed (nothing is issued).
#[must_use]
pub fn random_nonce() -> Option<[u8; NONCE_LEN]> {
    random()
}

/// This PC's id for the tap path: random per daemon start (the phone identifies the PC by its
/// bond, never by this id).
#[must_use]
pub fn random_pc_id() -> Option<PcId> {
    random::<PC_ID_LEN>().map(PcId::from_bytes)
}

/// The GATT side of the tap path (production: [`super::ZbusBluez`]; tests: a double).
pub trait TapTransport: Send + Sync + 'static {
    /// Writes one challenge to the phone's challenge characteristic (write with response).
    fn write_challenge(
        &self,
        address: &IdentityAddress,
        challenge: &[u8; CHALLENGE_LEN],
    ) -> impl Future<Output = Result<(), BluezError>> + Send;

    /// Reads the phone's answer characteristic: empty when the owner has not tapped.
    fn read_answer(
        &self,
        address: &IdentityAddress,
    ) -> impl Future<Output = Result<Vec<u8>, BluezError>> + Send;
}

/// The candidate session of a tap unlock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeatLock {
    /// Exactly one local `user` seat session, and it is locked (logind's view of it).
    Locked(LogindSessionState),
    /// Exactly one, and it is not locked.
    NotLocked,
    /// None, or more than one: the phone cannot say whose session to open, so nothing is.
    Ambiguous,
}

/// The candidate session among the seat sessions: exactly one of class `user` that is not
/// remote. Several users on the seat (fast user switching) or none is [`SeatLock::Ambiguous`].
#[must_use]
pub fn select_tap_session(sessions: &[LogindSessionState]) -> SeatLock {
    let mut candidates = sessions.iter().filter(|s| {
        s.record.seat.is_some()
            && s.record.class.as_deref() == Some("user")
            && s.record.remote != Some(true)
    });
    match (candidates.next(), candidates.next()) {
        (Some(only), None) if only.locked => SeatLock::Locked(only.clone()),
        (Some(_), None) => SeatLock::NotLocked,
        _ => SeatLock::Ambiguous,
    }
}

/// The logind side of the tap path (production: [`ZbusLogind`]; tests: a double).
pub trait TapSessions: Send + Sync + 'static {
    /// The candidate session ([`select_tap_session`] over the seat sessions).
    fn seat_lock(&self) -> impl Future<Output = Result<SeatLock, LockFailure>> + Send;

    /// Fresh state of one session (`None` when it no longer exists), read right before the
    /// unlock.
    fn session(
        &self,
        id: &SessionId,
    ) -> impl Future<Output = Result<Option<LogindSessionState>, LockFailure>> + Send;

    /// `Manager.UnlockSession(id)`.
    fn unlock(&self, id: &SessionId) -> impl Future<Output = Result<(), LockFailure>> + Send;
}

impl TapSessions for ZbusLogind {
    async fn seat_lock(&self) -> Result<SeatLock, LockFailure> {
        match tokio::time::timeout(
            Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
            PresenceLogind::connect(self),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return Err(LockFailure::Unavailable),
            Err(_) => return Err(LockFailure::Timeout),
        }
        let sessions = self.seat_sessions().await.map_err(|err| match err {
            PresenceLogindError::Timeout => LockFailure::Timeout,
            _ => LockFailure::Unavailable,
        })?;
        Ok(select_tap_session(&sessions))
    }

    async fn session(&self, id: &SessionId) -> Result<Option<LogindSessionState>, LockFailure> {
        self.session_state(id).await.map_err(|err| match err {
            PresenceLogindError::Timeout => LockFailure::Timeout,
            _ => LockFailure::Unavailable,
        })
    }

    async fn unlock(&self, id: &SessionId) -> Result<(), LockFailure> {
        self.unlock_session(id).await.map_err(|err| match err {
            PresenceLogindError::Timeout => LockFailure::Timeout,
            _ => LockFailure::Refused,
        })
    }
}

/// What one [`TapUnlockDriver::step`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapStep {
    /// The context refuses a tap (no BlueZ call was made, open challenges forgotten).
    Idle(TapRefusal),
    /// logind could not be asked: nothing was read or written.
    SessionsUnavailable(LockFailure),
    /// No answer and no challenge due.
    Waiting,
    /// A fresh challenge was written to the phone.
    Issued,
    /// The phone's answer was refused.
    Refused(TapRefusal),
    /// A grant: `UnlockSession` was requested.
    Unlocked,
    /// A grant, but `UnlockSession` failed; the session stays as is.
    UnlockFailed(LockFailure),
    /// A BlueZ call failed (the next step retries).
    TransportFailed(BluezError),
    /// The CSPRNG failed: no challenge.
    RandomFailed,
}

/// The tap unlock task of the daemon. Exists only when `[proximity] tap_unlock` is on.
pub struct TapUnlockDriver<T, S> {
    tap: TapUnlock,
    device: PairedDevice,
    transport: T,
    sessions: S,
    gate: ProximityGate,
    lost_mode: Arc<dyn Fn() -> bool + Send + Sync>,
    remote_unlock_allowed: bool,
    owner: Option<UserName>,
    account_guard: Arc<dyn AccountGuard>,
    last_issue_mono_ms: Option<u64>,
    /// Where an accepted tap unlock is recorded for the activity notice; `None` records nothing.
    notice: Option<TapNoticeBoard>,
    /// Where an accepted tap unlock is noted as the last yes (GitHub #921), information only.
    grants: UnlockGrants,
    /// The rate limit shared with the remote unlock; `None` shares nothing.
    arbiter: Option<UnlockArbiterBoard>,
}

/// The owner's candidate session, as seen before the BLE read.
struct Candidate {
    id: SessionId,
    uid: u32,
}

async fn bounded<V, E>(
    ms: u64,
    timed_out: E,
    call: impl Future<Output = Result<V, E>>,
) -> Result<V, E> {
    tokio::time::timeout(Duration::from_millis(ms), call)
        .await
        .unwrap_or(Err(timed_out))
}

impl<T: TapTransport, S: TapSessions> TapUnlockDriver<T, S> {
    /// The driver when `settings.tap_unlock` is on; `None` (nothing built, nothing reachable)
    /// when it is off or the CSPRNG cannot draw a PC id. The owner is
    /// `settings.tap_unlock_user`; without one every step refuses (`OwnerUnset`). The account
    /// guard is the one presence unlock uses.
    #[allow(
        clippy::too_many_arguments,
        reason = "one constructor wiring every independent input of the driver"
    )]
    pub fn from_settings(
        settings: &ProximitySettings,
        device: PairedDevice,
        transport: T,
        sessions: S,
        gate: ProximityGate,
        lost_mode: Arc<dyn Fn() -> bool + Send + Sync>,
        remote_unlock_allowed: bool,
        account_guard: Arc<dyn AccountGuard>,
    ) -> Option<Self> {
        if !settings.tap_unlock {
            return None;
        }
        let pc_id = random_pc_id()?;
        Some(Self {
            tap: TapUnlock::new(pc_id, device),
            device,
            transport,
            sessions,
            gate,
            lost_mode,
            remote_unlock_allowed,
            owner: settings.tap_unlock_user.clone(),
            account_guard,
            last_issue_mono_ms: None,
            notice: None,
            grants: UnlockGrants::default(),
            arbiter: None,
        })
    }

    /// Records every accepted tap unlock into `board`, which the dispatcher answers
    /// `RequestKind::TapUnlockNotice` from (the activity notice of `soos-remote`).
    #[must_use]
    pub fn with_notice_board(mut self, board: TapNoticeBoard) -> Self {
        self.notice = Some(board);
        self
    }

    /// Shares the table of the last yes for each account with the dispatcher (GitHub #921).
    #[must_use]
    pub fn with_unlock_grants(mut self, grants: UnlockGrants) -> Self {
        self.grants = grants;
        self
    }

    /// Shares the rate limit with the remote unlock through `board`, which the dispatcher
    /// answers `RequestKind::RemoteUnlockGate` from (owner decision of 2026-12-23).
    #[must_use]
    pub fn with_unlock_arbiter(mut self, board: UnlockArbiterBoard) -> Self {
        self.arbiter = Some(board);
        self
    }

    /// The pure verifier state (open challenges, lockout).
    #[must_use]
    pub const fn tap(&self) -> &TapUnlock {
        &self.tap
    }

    fn context(&self, session_locked: bool) -> TapContext {
        TapContext {
            enabled: true,
            owner_set: self.owner.is_some(),
            lost_mode: (self.lost_mode)(),
            remote_unlock_allowed: self.remote_unlock_allowed,
            session_locked,
            state: self.gate.inputs().state,
        }
    }

    /// One step at `now_unix_ms` (PC wall clock) and `now_mono_ms` (monotonic).
    pub async fn step(&mut self, now_unix_ms: u64, now_mono_ms: u64) -> TapStep {
        let started = tokio::time::Instant::now();
        // The context without I/O first: away, lost mode or key mode makes no call at all.
        if let Some(refusal) = self.context(true).refusal() {
            self.tap.clear_outstanding();
            return TapStep::Idle(refusal);
        }
        let session = match bounded(
            TAP_LOGIND_TIMEOUT_MS,
            LockFailure::Timeout,
            self.sessions.seat_lock(),
        )
        .await
        {
            Ok(SeatLock::Locked(state)) => match self.owners(&state) {
                Some(candidate) => candidate,
                None => {
                    // Another account's session: no BLE call, nothing is unlocked.
                    self.tap.clear_outstanding();
                    return TapStep::Idle(TapRefusal::NotOwner);
                }
            },
            Ok(SeatLock::NotLocked | SeatLock::Ambiguous) => {
                self.tap.clear_outstanding();
                return TapStep::Idle(TapRefusal::SessionNotLocked);
            }
            Err(failure) => {
                self.tap.clear_outstanding();
                return TapStep::SessionsUnavailable(failure);
            }
        };
        let address = *self.device.identity_address();
        let answer = match bounded(
            TAP_CALL_TIMEOUT_MS,
            BluezError::Timeout,
            self.transport.read_answer(&address),
        )
        .await
        {
            Ok(answer) => answer,
            Err(error) => return TapStep::TransportFailed(error),
        };
        if !answer.is_empty() {
            // Re-read the context: the state may have changed during the calls above.
            let context = self.context(true);
            // The shared rate limit (owner decision of 2026-12-23): with a board, the remote
            // permits of the owner's account count as attempts of this path, and the verdict is
            // mirrored for the remote unlock, in one step under the board's lock. A poisoned
            // board refuses the answer (fail closed).
            let verdict = match self.arbiter.clone() {
                Some(board) => board
                    .with_arbiter(|arbiter| {
                        arbiter.verify_tap(
                            &mut self.tap,
                            session.uid,
                            &answer,
                            &context,
                            now_unix_ms,
                            now_mono_ms,
                            &P256Verifier,
                        )
                    })
                    .unwrap_or(Err(TapRefusal::RateLimited)),
                None => self
                    .tap
                    .verify(&answer, &context, now_unix_ms, now_mono_ms, &P256Verifier),
            };
            match verdict {
                Ok(grant) => {
                    let step = match self.confirm(&session).await {
                        Ok(()) => self.unlock(&session, grant.device(), now_unix_ms).await,
                        Err(refusal) => {
                            audit_refusal(refusal);
                            TapStep::Refused(refusal)
                        }
                    };
                    // The unlock is no longer in flight; the shared interval of the account runs
                    // from now (the step's clock plus the time the calls took).
                    if let Some(board) = self.arbiter.as_ref() {
                        let took = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                        board.end_tap_unlock(session.uid, now_mono_ms.saturating_add(took));
                    }
                    return step;
                }
                Err(TapRefusal::Duplicate) => {}
                Err(refusal) => {
                    audit_refusal(refusal);
                    return TapStep::Refused(refusal);
                }
            }
        }
        self.issue(&address, now_unix_ms, now_mono_ms).await
    }

    /// The candidate when `state` is the owner's session with a known UID.
    fn owners(&self, state: &LogindSessionState) -> Option<Candidate> {
        let owner = self.owner.as_ref()?;
        if state.user_name.as_ref() != Some(owner) {
            return None;
        }
        Some(Candidate {
            id: state.id.clone(),
            uid: state.record.uid?,
        })
    }

    /// After a grant, right before `UnlockSession`: the owner's account is usable (the account
    /// guard of presence unlock, bounded, on the blocking pool), and logind still shows the same
    /// session, locked, of the same owner and UID.
    async fn confirm(&self, candidate: &Candidate) -> Result<(), TapRefusal> {
        let owner = self.owner.clone().ok_or(TapRefusal::OwnerUnset)?;
        let guard = Arc::clone(&self.account_guard);
        let uid = candidate.uid;
        let user = owner.clone();
        let job = tokio::task::spawn_blocking(move || guard.check(&user, uid));
        match tokio::time::timeout(Duration::from_millis(ACCOUNT_CHECK_TIMEOUT_MS), job).await {
            Ok(Ok(AccountState::Usable)) => {}
            Ok(Ok(AccountState::Refused(_)) | Err(_)) | Err(_) => {
                return Err(TapRefusal::AccountRefused)
            }
        }
        let fresh = bounded(
            TAP_LOGIND_TIMEOUT_MS,
            LockFailure::Timeout,
            self.sessions.session(&candidate.id),
        )
        .await;
        match fresh {
            Ok(Some(state))
                if state.locked
                    && state.user_name.as_ref() == Some(&owner)
                    && state.record.uid == Some(candidate.uid) =>
            {
                Ok(())
            }
            Ok(_) | Err(_) => Err(TapRefusal::SessionChanged),
        }
    }

    async fn issue(
        &mut self,
        address: &IdentityAddress,
        now_unix_ms: u64,
        now_mono_ms: u64,
    ) -> TapStep {
        if self
            .last_issue_mono_ms
            .is_some_and(|last| now_mono_ms.saturating_sub(last) < TAP_ISSUE_INTERVAL_MS)
        {
            return TapStep::Waiting;
        }
        let Some(nonce) = random_nonce() else {
            warn!("Proximity tap unlock: the random source failed; no challenge issued");
            return TapStep::RandomFailed;
        };
        let context = self.context(true);
        let challenge = match self.tap.issue(nonce, &context, now_unix_ms, now_mono_ms) {
            Ok(challenge) => challenge,
            Err(refusal) => return TapStep::Idle(refusal),
        };
        self.last_issue_mono_ms = Some(now_mono_ms);
        match bounded(
            TAP_CALL_TIMEOUT_MS,
            BluezError::Timeout,
            self.transport.write_challenge(address, &challenge.encode()),
        )
        .await
        {
            Ok(()) => TapStep::Issued,
            Err(error) => TapStep::TransportFailed(error),
        }
    }

    async fn unlock(&self, candidate: &Candidate, phone: &DeviceId, now_unix_ms: u64) -> TapStep {
        let phone_hex = phone.to_hex();
        let fingerprint = phone_hex.get(..8).unwrap_or_default();
        info!(
            phone_id = fingerprint,
            "Proximity tap unlock accepted: the paired phone signed a fresh challenge of this PC \
             while near; UnlockSession requested"
        );
        let asked_at = current_boot_nanos();
        let outcome = bounded(
            TAP_LOGIND_TIMEOUT_MS,
            LockFailure::Timeout,
            self.sessions.unlock(&candidate.id),
        )
        .await;
        // The activity notice (ADR item (15)): only now that the call returned, and also after a
        // timeout, because logind may still have executed it (the rule of an unconfirmed remote
        // unlock, GitHub #612). A refused or unavailable call unlocked nothing.
        if matches!(outcome, Ok(()) | Err(LockFailure::Timeout)) {
            if let Some(board) = self.notice.as_ref() {
                board.record(candidate.uid, phone, now_unix_ms);
            }
            if let Ok(at) = asked_at {
                self.grants.record(candidate.uid, UnlockMethod::Tap, at);
            }
        }
        match outcome {
            Ok(()) => TapStep::Unlocked,
            Err(failure) => {
                warn!(
                    error = %failure,
                    "Proximity tap unlock: UnlockSession failed; the session stays locked"
                );
                TapStep::UnlockFailed(failure)
            }
        }
    }

    /// Steps every [`TAP_POLL_INTERVAL_MS`] until `shutdown` turns `true` (or its sender is
    /// dropped).
    pub async fn run(mut self, mut shutdown: watch::Receiver<bool>) {
        let mut ticker = tokio::time::interval(Duration::from_millis(TAP_POLL_INTERVAL_MS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }
            if *shutdown.borrow() {
                break;
            }
            // `CLOCK_MONOTONIC`, the clock of the dispatcher, so the rate limit shared with the
            // remote unlock compares times of one clock; a failed read skips the step.
            let Ok(now_mono_ns) = current_monotonic_nanos() else {
                continue;
            };
            let now_mono_ms = now_mono_ns / 1_000_000;
            let Some(now_unix_ms) = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|d| u64::try_from(d.as_millis()).ok())
            else {
                continue;
            };
            let _ = self.step(now_unix_ms, now_mono_ms).await;
        }
    }
}

/// One log line per refused answer: the refusal name only.
fn audit_refusal(refusal: TapRefusal) {
    if refusal.is_suspicious()
        || matches!(
            refusal,
            TapRefusal::LockedOut | TapRefusal::AccountRefused | TapRefusal::SessionChanged
        )
    {
        warn!(
            refusal = refusal.as_str(),
            "Proximity tap unlock refused an answer of the phone; the session stays locked"
        );
    } else {
        info!(
            refusal = refusal.as_str(),
            "Proximity tap unlock refused an answer of the phone; the session stays locked"
        );
    }
}

/// The whole path after a grant (account check, logind re-read, `UnlockSession`) ends well
/// within the time a granted tap counts as "unlock in flight" for the shared rate limit, even
/// with a step clock read before the logind listing and the BlueZ read of the step.
const _: () = assert!(
    ACCOUNT_CHECK_TIMEOUT_MS + 3 * TAP_LOGIND_TIMEOUT_MS + 2 * TAP_CALL_TIMEOUT_MS
        < MAX_TAP_UNLOCK_IN_FLIGHT_MS
);

/// [`RESPONSE_LEN`] is well below [`MAX_TAP_ANSWER_LEN`] (ATT long read limit).
const _: () = assert!(RESPONSE_LEN <= MAX_TAP_ANSWER_LEN);

impl<T, S> std::fmt::Debug for TapUnlockDriver<T, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TapUnlockDriver")
            .field("tap", &self.tap)
            .field("remote_unlock_allowed", &self.remote_unlock_allowed)
            .field("owner_set", &self.owner.is_some())
            .field("notice", &self.notice.is_some())
            .field("arbiter", &self.arbiter.is_some())
            .finish_non_exhaustive()
    }
}
