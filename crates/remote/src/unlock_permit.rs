//! The daemon's permit for a remote unlock (GitHub #817, owner decision of 2026-12-19: in the
//! security key modes `key_only` and `key_and_face` the companion's remote unlock is refused
//! too; "key required" means required everywhere).
//!
//! `soos-remote` runs as the owner and cannot read `/etc/soos/daemon.toml`, so it asks the
//! daemon, which owns `[hwkey] mode`, with `RequestKind::RemoteUnlockPermit` right before
//! `UnlockSession`. Only a fresh, request-bound `Allow` permits; a fresh, bound
//! `Deny`/`PolicyRefused` means the key is required; anything else (no daemon, an older daemon
//! answering `MalformedRequest`, a non-root peer, a timeout) is an error and the unlock is
//! refused (fail closed). Bounded by [`UNLOCK_PERMIT_CONNECT_TIMEOUT_MS`] and
//! [`UNLOCK_PERMIT_IO_TIMEOUT_MS`], both inside the unlock flow deadline. No logging here.
//!
//! [`DaemonUnlockPermitClient::with_tap_gate`] (the service binary) asks with
//! `RequestKind::RemoteUnlockGate` instead (GitHub #684, owner decision of 2026-12-23, option
//! A): the same permit plus the rate limit the daemon shares between the proximity tap unlock
//! and the remote unlock, which adds [`UnlockPermit::RateLimited`] and
//! [`UnlockPermit::LockedOut`]. A daemon older than that kind closes the connection unanswered;
//! only then (the connection closed before the first byte of a reply) one `RemoteUnlockPermit`
//! request follows. That fallback cannot skip the shared limit: a daemon that knows the new
//! kind applies the same limit to `RemoteUnlockPermit`, with the same answers, which both kinds
//! map alike. Every other failure fails closed.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use soos_protocol::types::{ReasonClass, RequestKind, Verdict};

use crate::auth::{system_random, RandomSource};
use crate::daemon_request::{DaemonRequest, ExchangeError};
use crate::{UNLOCK_PERMIT_CONNECT_TIMEOUT_MS, UNLOCK_PERMIT_IO_TIMEOUT_MS};

/// The daemon's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockPermit {
    /// `[hwkey] mode` is `off` or `fallback`: the remote unlock may go on.
    Permitted,
    /// `[hwkey] mode` requires the security key: the remote unlock is refused.
    KeyRequired,
    /// An unlock attempt of this account, by a proximity tap or a remote unlock, less than 2 s
    /// ago (the rate limit shared with the tap unlock, GitHub #684): refused.
    RateLimited,
    /// The proximity tap path of this account is locked out after suspicious answers (GitHub
    /// #684): the remote unlock is refused until the lockout ends.
    LockedOut,
    /// Lost mode is armed on the PC (GitHub #908, owner decision 3 of 2026-12-23: lost mode
    /// means "password only"): the remote unlock is refused until root clears it.
    LostMode,
}

/// Why no answer was obtained. Fixed texts, no detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UnlockPermitError {
    /// Connect, read or write failure or timeout, or the daemon peer is not root.
    #[error("daemon connection failed")]
    Io,
    /// Malformed, stale or unbound reply, or an answer other than a permit or a key refusal.
    #[error("daemon protocol error")]
    Protocol,
}

/// Seam of the unlock flow (tests inject a scripted source).
pub trait UnlockPermitSource: Send + Sync {
    /// Asks the daemon whether a remote unlock is permitted now.
    fn check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<UnlockPermit, UnlockPermitError>> + Send + '_>>;
}

/// Production source: one request to the daemon socket.
pub struct DaemonUnlockPermitClient {
    socket_path: PathBuf,
    uid: u32,
    expected_daemon_uid: u32,
    random: RandomSource,
    /// Ask with `RemoteUnlockGate` (see the module documentation).
    tap_gate: bool,
}

impl DaemonUnlockPermitClient {
    /// A client of the daemon at `socket_path` asking for the own `uid`; the daemon must be
    /// root.
    #[must_use]
    pub fn new(socket_path: PathBuf, uid: u32) -> Self {
        Self {
            socket_path,
            uid,
            expected_daemon_uid: 0,
            random: system_random(),
            tap_gate: false,
        }
    }

    /// Asks with `RequestKind::RemoteUnlockGate`, which adds the rate limit shared with the
    /// proximity tap unlock (GitHub #684), falling back to `RemoteUnlockPermit` for a daemon
    /// older than that kind.
    #[must_use]
    pub fn with_tap_gate(mut self) -> Self {
        self.tap_gate = true;
        self
    }

    /// Test hook: the expected daemon peer uid.
    #[doc(hidden)]
    #[must_use]
    pub fn with_expected_daemon_uid(mut self, uid: u32) -> Self {
        self.expected_daemon_uid = uid;
        self
    }

    fn request(&self) -> DaemonRequest<'_> {
        DaemonRequest {
            socket_path: &self.socket_path,
            uid: self.uid,
            expected_daemon_uid: self.expected_daemon_uid,
            random: &self.random,
            connect_timeout_ms: UNLOCK_PERMIT_CONNECT_TIMEOUT_MS,
            io_timeout_ms: UNLOCK_PERMIT_IO_TIMEOUT_MS,
        }
    }

    /// The gate: `RemoteUnlockGate`, then `RemoteUnlockPermit` only for a daemon that closed the
    /// connection before the first byte of a reply (an older daemon).
    async fn gate(&self) -> Result<UnlockPermit, UnlockPermitError> {
        match self.request().send(RequestKind::RemoteUnlockGate).await {
            Ok(response) => permit_of(response.verdict, response.reason_class),
            Err(ExchangeError::Closed) => self.exchange().await,
            Err(ExchangeError::Io) => Err(UnlockPermitError::Io),
            Err(ExchangeError::Protocol) => Err(UnlockPermitError::Protocol),
        }
    }

    async fn exchange(&self) -> Result<UnlockPermit, UnlockPermitError> {
        let response = self
            .request()
            .send(RequestKind::RemoteUnlockPermit)
            .await
            .map_err(|err| match err {
                ExchangeError::Io | ExchangeError::Closed => UnlockPermitError::Io,
                ExchangeError::Protocol => UnlockPermitError::Protocol,
            })?;
        permit_of(response.verdict, response.reason_class)
    }
}

/// The answer of either permit kind. The last two arrive only from a daemon with
/// `[proximity] tap_unlock` on (GitHub #684); anything else is a protocol error.
fn permit_of(verdict: Verdict, reason: ReasonClass) -> Result<UnlockPermit, UnlockPermitError> {
    match (verdict, reason) {
        (Verdict::Allow, ReasonClass::PolicyRefused) => Ok(UnlockPermit::Permitted),
        (Verdict::Deny, ReasonClass::PolicyRefused) => Ok(UnlockPermit::KeyRequired),
        (Verdict::Deny, ReasonClass::RateLimited) => Ok(UnlockPermit::RateLimited),
        (Verdict::Unavailable, ReasonClass::RateLimited) => Ok(UnlockPermit::LockedOut),
        (Verdict::Unavailable, ReasonClass::PolicyRefused) => Ok(UnlockPermit::LostMode),
        _ => Err(UnlockPermitError::Protocol),
    }
}

impl UnlockPermitSource for DaemonUnlockPermitClient {
    fn check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<UnlockPermit, UnlockPermitError>> + Send + '_>> {
        if self.tap_gate {
            Box::pin(self.gate())
        } else {
            Box::pin(self.exchange())
        }
    }
}
