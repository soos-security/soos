//! The walk-away lock action (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"):
//! logind `Manager.LockSession` on every seat session that is not locked yet, through the
//! daemon's existing logind client on the pinned system bus (`ZbusLogind`, the same call
//! `POST /api/lock` of `soos-remote` makes). It only ever locks; it never unlocks.

use std::future::Future;
use std::time::Duration;

use crate::presence::logind::{PresenceLogind, PresenceLogindError, ZbusLogind};
use crate::presence::DBUS_CONNECT_TIMEOUT_MS;

/// Why the walk-away lock did not lock anything. Carries no session id or bus message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LockFailure {
    /// logind could not be reached or listed.
    #[error("logind unavailable")]
    Unavailable,
    /// The lock action missed its deadline.
    #[error("lock action timed out")]
    Timeout,
    /// Every `LockSession` call failed.
    #[error("logind refused to lock")]
    Refused,
}

/// Mockable lock action of the walk-away lock.
pub trait SessionLocker: Send + Sync + 'static {
    /// Locks every seat session that is not locked; answers how many were asked to lock
    /// (`Ok(0)` when every seat session was already locked).
    fn lock_seat_sessions(&self) -> impl Future<Output = Result<usize, LockFailure>> + Send;
}

/// The logind method of the walk-away lock: the only `LockSession` literal of the daemon.
const LOCK_METHOD: &str = "LockSession";

impl SessionLocker for ZbusLogind {
    async fn lock_seat_sessions(&self) -> Result<usize, LockFailure> {
        match tokio::time::timeout(
            Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
            self.connect(),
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
        let mut asked = 0_usize;
        let mut failed = false;
        for session in sessions.iter().filter(|s| !s.locked) {
            match self.manager_session_call(LOCK_METHOD, &session.id).await {
                Ok(()) => asked = asked.saturating_add(1),
                Err(_) => failed = true,
            }
        }
        if failed && asked == 0 {
            return Err(LockFailure::Refused);
        }
        Ok(asked)
    }
}
