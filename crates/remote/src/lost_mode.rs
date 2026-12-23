//! Remote arming of lost mode (security review 2026-11-10, PPHY-02 / GitHub #570).
//!
//! `soos-remote` runs as the owner and can neither create a file under root-owned `/run/soos`
//! nor reach `/etc/soos`. Arming therefore goes through the daemon's own socket with
//! `RequestKind::LostMode` (`soos-protocol`): the daemon accepts it from root or from a peer
//! whose `SO_PEERCRED` uid equals the declared `uid_hint`, creates its `<socket_dir>/lost-mode`
//! latch, and logs the transition. Nothing here can *clear* the latch: clearing is
//! `soos-admin lost-mode clear` as root on the machine (or a reboot), so a stolen web session, a
//! stolen phone or a stolen passkey can only ever add a restriction (never remove one).
//!
//! One short-lived connection per request (arming is rare and human-paced), bounded by
//! `CAMERA_DAEMON_CONNECT_TIMEOUT_MS` and `CAMERA_DAEMON_IO_TIMEOUT_MS`; the daemon peer must be
//! root; the reply must be bound to the request and fresh. No logging here (the server writes
//! the audit lines).

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use soos_protocol::types::{RequestKind, Verdict};

use crate::auth::{system_random, RandomSource};
use crate::daemon_request::{DaemonRequest, ExchangeError};
use crate::{CAMERA_DAEMON_CONNECT_TIMEOUT_MS, CAMERA_DAEMON_IO_TIMEOUT_MS};

/// Why lost mode could not be armed. Fixed texts, no detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LostModeError {
    /// Connect, read or write failure or timeout, or the daemon peer is not root.
    #[error("daemon connection failed")]
    Io,
    /// Malformed, oversize, stale or unbound reply.
    #[error("daemon protocol error")]
    Protocol,
    /// The daemon refused or could not arm the latch.
    #[error("daemon refused to arm lost mode")]
    Refused,
}

/// Seam of the lost-mode route (tests inject a scripted sink).
pub trait LostModeSink: Send + Sync {
    /// Arms lost mode. Idempotent: an already-armed latch is success.
    fn arm(&self) -> Pin<Box<dyn Future<Output = Result<(), LostModeError>> + Send + '_>>;
}

/// Production sink: one request to the daemon socket.
pub struct DaemonLostModeClient {
    socket_path: PathBuf,
    uid: u32,
    expected_daemon_uid: u32,
    random: RandomSource,
}

impl DaemonLostModeClient {
    /// A client of the daemon at `socket_path` arming lost mode for the own `uid`; the daemon
    /// must be root.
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

    async fn exchange(&self) -> Result<(), LostModeError> {
        let response = DaemonRequest {
            socket_path: &self.socket_path,
            uid: self.uid,
            expected_daemon_uid: self.expected_daemon_uid,
            random: &self.random,
            connect_timeout_ms: CAMERA_DAEMON_CONNECT_TIMEOUT_MS,
            io_timeout_ms: CAMERA_DAEMON_IO_TIMEOUT_MS,
        }
        .send(RequestKind::LostMode)
        .await
        .map_err(|err| match err {
            ExchangeError::Io | ExchangeError::Closed => LostModeError::Io,
            ExchangeError::Protocol => LostModeError::Protocol,
        })?;
        // A fresh, request-bound `Allow` (the daemon's "the latch is armed" answer) is
        // success; every other verdict is a refusal.
        match response.verdict {
            Verdict::Allow => Ok(()),
            Verdict::Deny | Verdict::ProtocolError | Verdict::Unavailable => {
                Err(LostModeError::Refused)
            }
        }
    }
}

impl LostModeSink for DaemonLostModeClient {
    fn arm(&self) -> Pin<Box<dyn Future<Output = Result<(), LostModeError>> + Send + '_>> {
        Box::pin(self.exchange())
    }
}
