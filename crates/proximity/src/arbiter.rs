//! The rate limit shared by the tap unlock and the remote unlock (GitHub #684, owner decision of
//! 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired
//! Phone" item (16)).
//!
//! [`UnlockArbiter`] is what the daemon answers `soos-remote`'s permit requests from:
//!
//! - the 2 s interval ([`MIN_TAP_ATTEMPT_INTERVAL_MS`]) between two unlock attempts of one
//!   account is shared: a tap attempt, and a tap unlock until its `UnlockSession` call returned,
//!   refuse that account's remote unlock; a remote permit refuses that account's tap answers
//!   ([`UnlockArbiter::verify_tap`]);
//! - a tap lockout refuses that account's remote unlock until it ends;
//! - a remote permit is an attempt, never a failure: nothing here can lock the tap path out from
//!   the remote side (a remote caller's failures stay with that caller in `soos-remote`).
//!
//! Accounts are UIDs: the tap path only ever constrains the account whose session it verified
//! answers for. Times are monotonic milliseconds from the caller, one clock for both paths.

use crate::tap::{
    SignatureVerifier, TapContext, TapGrant, TapRefusal, TapUnlock, MIN_TAP_ATTEMPT_INTERVAL_MS,
};

/// Accounts whose last remote permit is remembered at once. Entries older than the interval are
/// dropped first; a new account beyond it is refused, never another account's fresh entry.
pub const MAX_ARBITER_UIDS: usize = 16;

/// Longest time a granted tap counts as "unlock in flight" without
/// [`UnlockArbiter::end_tap_unlock`] (a driver stopped in the middle of its unlock): the daemon
/// pins its whole post-grant path below it.
pub const MAX_TAP_UNLOCK_IN_FLIGHT_MS: u64 = 15_000;

/// The answer to one remote unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteGate {
    /// The remote unlock may go on; it was recorded as an attempt of the account.
    Open,
    /// An unlock attempt of the account (tap or remote) less than
    /// [`MIN_TAP_ATTEMPT_INTERVAL_MS`] ago, a tap unlock in flight, or a full table.
    RateLimited,
    /// The tap path of the account is locked out.
    LockedOut,
}

/// The tap limiter as last seen by the daemon's tap driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TapMirror {
    uid: u32,
    last_attempt_mono_ms: Option<u64>,
    locked_until_mono_ms: Option<u64>,
    /// A granted tap whose `UnlockSession` call has not returned yet, since this time.
    in_flight_since_mono_ms: Option<u64>,
}

/// The shared state of both unlock paths: a mirror of the tap limiter and the newest remote
/// permit of up to [`MAX_ARBITER_UIDS`] accounts.
#[derive(Debug, Clone, Default)]
pub struct UnlockArbiter {
    tap: Option<TapMirror>,
    remote: Vec<(u32, u64)>,
}

/// Whether an attempt at `last` is less than the interval before `now` (a `last` after `now`
/// counts as no time at all: refused).
fn within_interval(last: u64, now: u64) -> bool {
    now.saturating_sub(last) < MIN_TAP_ATTEMPT_INTERVAL_MS
}

impl UnlockArbiter {
    /// An arbiter that has seen nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The tap limiter after a verification of an answer for the session of `uid`: its last
    /// attempt and the end of its current or last lockout. An unlock in flight of `uid` stays.
    pub fn note_tap(
        &mut self,
        uid: u32,
        last_attempt_mono_ms: Option<u64>,
        locked_until_mono_ms: Option<u64>,
    ) {
        let in_flight_since_mono_ms = self
            .tap
            .filter(|tap| tap.uid == uid)
            .and_then(|tap| tap.in_flight_since_mono_ms);
        self.tap = Some(TapMirror {
            uid,
            last_attempt_mono_ms,
            locked_until_mono_ms,
            in_flight_since_mono_ms,
        });
    }

    /// One answer of the phone for the session of `uid`, under the shared limit, as one step:
    /// the newest remote permit of `uid` counts as an attempt of the tap path
    /// ([`TapUnlock::note_external_attempt`]), then [`TapUnlock::verify`], then the tap limiter
    /// is mirrored, and a grant marks the unlock of `uid` in flight from `now_mono_ms` until
    /// [`UnlockArbiter::end_tap_unlock`].
    ///
    /// # Errors
    /// The [`TapRefusal`] of [`TapUnlock::verify`].
    #[allow(
        clippy::too_many_arguments,
        reason = "the arguments of TapUnlock::verify plus the arbiter's account"
    )]
    pub fn verify_tap(
        &mut self,
        tap: &mut TapUnlock,
        uid: u32,
        answer: &[u8],
        context: &TapContext,
        now_unix_ms: u64,
        now_mono_ms: u64,
        verifier: &impl SignatureVerifier,
    ) -> Result<TapGrant, TapRefusal> {
        if let Some(at) = self.last_remote_permit(uid) {
            tap.note_external_attempt(at);
        }
        let verdict = tap.verify(answer, context, now_unix_ms, now_mono_ms, verifier);
        self.note_tap(uid, tap.last_attempt_at(), tap.locked_until());
        if verdict.is_ok() {
            if let Some(mirror) = self.tap.as_mut() {
                mirror.in_flight_since_mono_ms = Some(now_mono_ms);
            }
        }
        verdict
    }

    /// The `UnlockSession` call of a granted tap of `uid` returned (or the grant was dropped
    /// before it) at `at_mono_ms`: the unlock is no longer in flight, and the interval of the
    /// account runs from `at_mono_ms` (or from a later attempt).
    pub fn end_tap_unlock(&mut self, uid: u32, at_mono_ms: u64) {
        if let Some(mirror) = self.tap.as_mut().filter(|tap| tap.uid == uid) {
            mirror.in_flight_since_mono_ms = None;
            mirror.last_attempt_mono_ms = Some(
                mirror
                    .last_attempt_mono_ms
                    .map_or(at_mono_ms, |last| last.max(at_mono_ms)),
            );
        }
    }

    /// The remote unlock of `uid` at `now_mono_ms`: [`RemoteGate::LockedOut`] while the tap path
    /// of `uid` is locked out; [`RemoteGate::RateLimited`] while a tap unlock of `uid` is in
    /// flight (at most [`MAX_TAP_UNLOCK_IN_FLIGHT_MS`]), within the interval after the last tap
    /// attempt or remote permit of `uid`, or when [`MAX_ARBITER_UIDS`] other accounts hold a
    /// fresh permit; otherwise [`RemoteGate::Open`], and the permit is recorded at `now_mono_ms`.
    pub fn remote_permit(&mut self, uid: u32, now_mono_ms: u64) -> RemoteGate {
        if let Some(tap) = self.tap.filter(|tap| tap.uid == uid) {
            if tap
                .locked_until_mono_ms
                .is_some_and(|until| now_mono_ms < until)
            {
                return RemoteGate::LockedOut;
            }
            if tap.in_flight_since_mono_ms.is_some_and(|since| {
                now_mono_ms.saturating_sub(since) < MAX_TAP_UNLOCK_IN_FLIGHT_MS
            }) {
                return RemoteGate::RateLimited;
            }
            if tap
                .last_attempt_mono_ms
                .is_some_and(|last| within_interval(last, now_mono_ms))
            {
                return RemoteGate::RateLimited;
            }
        }
        if self
            .last_remote_permit(uid)
            .is_some_and(|last| within_interval(last, now_mono_ms))
        {
            return RemoteGate::RateLimited;
        }
        self.remote
            .retain(|(known, at)| *known != uid && within_interval(*at, now_mono_ms));
        if self.remote.len() >= MAX_ARBITER_UIDS {
            return RemoteGate::RateLimited;
        }
        self.remote.push((uid, now_mono_ms));
        RemoteGate::Open
    }

    /// The newest remote permit of `uid` still remembered.
    #[must_use]
    pub fn last_remote_permit(&self, uid: u32) -> Option<u64> {
        self.remote
            .iter()
            .find(|(known, _)| *known == uid)
            .map(|(_, at)| *at)
    }
}
