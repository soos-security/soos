//! The rate limit shared by the tap unlock and the remote unlock in the root daemon (GitHub #684,
//! owner decision of 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed
//! Challenge From the Paired Phone" item (16); `Docs/PROXIMITY_TAP_UNLOCK.md` section 2).
//!
//! [`UnlockArbiterBoard`] holds the pure [`UnlockArbiter`]: the tap driver verifies each answer
//! under its lock ([`UnlockArbiter::verify_tap`]) and ends each granted unlock; the dispatcher
//! answers `RequestKind::RemoteUnlockGate` and `RequestKind::RemoteUnlockPermit` from it. It
//! exists only when `[proximity] tap_unlock` is on; off, both kinds are answered from
//! the security key mode alone, as before.
//!
//! One short `std` mutex per call and no await: neither path waits for the other. A poisoned
//! lock answers `None`, which both callers treat as a refusal (fail closed). Nothing here logs.

use std::sync::{Arc, Mutex};

use soos_proximity::{RemoteGate, UnlockArbiter};

/// The shared arbiter of the tap driver (writer of the tap side) and the dispatcher (the remote
/// side).
#[derive(Debug, Clone, Default)]
pub struct UnlockArbiterBoard {
    arbiter: Arc<Mutex<UnlockArbiter>>,
}

impl UnlockArbiterBoard {
    /// A board that has seen nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The tap limiter after a verification of an answer for the session of `uid` (see
    /// [`UnlockArbiter::note_tap`]). A poisoned lock records nothing.
    pub fn note_tap(&self, uid: u32, last_attempt_mono_ms: Option<u64>, locked_until: Option<u64>) {
        if let Ok(mut arbiter) = self.arbiter.lock() {
            arbiter.note_tap(uid, last_attempt_mono_ms, locked_until);
        }
    }

    /// The remote unlock of `uid` at `now_mono_ms` (see [`UnlockArbiter::remote_permit`]);
    /// `None` on a poisoned lock.
    #[must_use]
    pub fn remote_permit(&self, uid: u32, now_mono_ms: u64) -> Option<RemoteGate> {
        self.arbiter
            .lock()
            .ok()
            .map(|mut arbiter| arbiter.remote_permit(uid, now_mono_ms))
    }

    /// Runs `f` on the arbiter under its lock (the tap driver's one step around `verify`);
    /// `None` on a poisoned lock. `f` must not block.
    pub fn with_arbiter<R>(&self, f: impl FnOnce(&mut UnlockArbiter) -> R) -> Option<R> {
        self.arbiter.lock().ok().map(|mut arbiter| f(&mut arbiter))
    }

    /// The `UnlockSession` call of a granted tap of `uid` returned at `at_mono_ms` (see
    /// [`UnlockArbiter::end_tap_unlock`]). A poisoned lock records nothing.
    pub fn end_tap_unlock(&self, uid: u32, at_mono_ms: u64) {
        if let Ok(mut arbiter) = self.arbiter.lock() {
            arbiter.end_tap_unlock(uid, at_mono_ms);
        }
    }

    /// The newest remote permit of `uid` (`Some(None)`: none); `None` on a poisoned lock.
    #[must_use]
    pub fn last_remote_permit(&self, uid: u32) -> Option<Option<u64>> {
        self.arbiter
            .lock()
            .ok()
            .map(|arbiter| arbiter.last_remote_permit(uid))
    }
}
