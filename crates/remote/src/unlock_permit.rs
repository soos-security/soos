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
        }
    }

    /// Test hook: the expected daemon peer uid.
    #[doc(hidden)]
    #[must_use]
    pub fn with_expected_daemon_uid(mut self, uid: u32) -> Self {
        self.expected_daemon_uid = uid;
        self
    }

    async fn exchange(&self) -> Result<UnlockPermit, UnlockPermitError> {
        let response = DaemonRequest {
            socket_path: &self.socket_path,
            uid: self.uid,
            expected_daemon_uid: self.expected_daemon_uid,
            random: &self.random,
            connect_timeout_ms: UNLOCK_PERMIT_CONNECT_TIMEOUT_MS,
            io_timeout_ms: UNLOCK_PERMIT_IO_TIMEOUT_MS,
        }
        .send(RequestKind::RemoteUnlockPermit)
        .await
        .map_err(|err| match err {
            ExchangeError::Io => UnlockPermitError::Io,
            ExchangeError::Protocol => UnlockPermitError::Protocol,
        })?;
        match (response.verdict, response.reason_class) {
            (Verdict::Allow, ReasonClass::PolicyRefused) => Ok(UnlockPermit::Permitted),
            (Verdict::Deny, ReasonClass::PolicyRefused) => Ok(UnlockPermit::KeyRequired),
            _ => Err(UnlockPermitError::Protocol),
        }
    }
}

impl UnlockPermitSource for DaemonUnlockPermitClient {
    fn check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<UnlockPermit, UnlockPermitError>> + Send + '_>> {
        Box::pin(self.exchange())
    }
}
