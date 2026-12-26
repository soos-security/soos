//! The question "how did soos last say yes for this account?" to the daemon, for the lock and
//! unlock history of the phone page (GitHub #921; ADR 2026-12-26 "History of Locks and Unlocks in
//! Memory"; `Docs/IPC_PROTOCOL.md` section 21).
//!
//! The answer names a line of the history and opens nothing. One connection per question, bounded
//! like the tap unlock notice; the daemon must be root; the answer must be bound to the request.
//! It writes no log.

use std::path::PathBuf;

use soos_protocol::codec::decode;
use soos_protocol::types::{LastUnlockResponse, RequestKind, UnlockGrant};

use crate::auth::{system_random, RandomSource};
use crate::daemon_request::{bound_fresh_reply, DaemonRequest, ExchangeError};
use crate::journal::BoxFuture;
use crate::{TAP_NOTICE_CONNECT_TIMEOUT_MS, TAP_NOTICE_IO_TIMEOUT_MS};

/// Why the question got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UnlockGrantError {
    /// The daemon is absent, too slow, or not root.
    #[error("daemon connection failed")]
    Io,
    /// The answer is malformed, stale or not bound to the request.
    #[error("daemon protocol error")]
    Protocol,
    /// The daemon closed the connection without a word: it is older than the question, and it
    /// wrote a dated line about it.
    #[error("daemon does not know the question")]
    Closed,
}

/// Seam of the history (tests inject a scripted daemon). A source bounds its own question.
pub trait UnlockGrantSource: Send + Sync {
    /// Asks once for the own uid. `None`: no recent yes, or the daemon refuses to say.
    fn last_unlock(&self) -> BoxFuture<'_, Result<Option<UnlockGrant>, UnlockGrantError>>;
}

/// Production source: one request to the daemon socket per question.
pub struct DaemonUnlockGrantClient {
    socket_path: PathBuf,
    uid: u32,
    expected_daemon_uid: u32,
    random: RandomSource,
}

impl DaemonUnlockGrantClient {
    /// A client of the daemon at `socket_path` asking for the own `uid`; the daemon must be root.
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

    async fn exchange(&self) -> Result<Option<UnlockGrant>, ExchangeError> {
        let (frame, request_id) = DaemonRequest {
            socket_path: &self.socket_path,
            uid: self.uid,
            expected_daemon_uid: self.expected_daemon_uid,
            random: &self.random,
            connect_timeout_ms: TAP_NOTICE_CONNECT_TIMEOUT_MS,
            io_timeout_ms: TAP_NOTICE_IO_TIMEOUT_MS,
        }
        .exchange(RequestKind::LastUnlock)
        .await?;
        if let Ok(answer) = decode::<LastUnlockResponse>(&frame) {
            if answer.is_current() && answer.matches_request(&request_id) {
                return Ok(answer.grant);
            }
        }
        // Anything else must be a fresh refusal bound to this request: the daemon knows the
        // question. Its verdict is not read.
        bound_fresh_reply(&frame, &request_id).map(|_| None)
    }
}

impl UnlockGrantSource for DaemonUnlockGrantClient {
    fn last_unlock(&self) -> BoxFuture<'_, Result<Option<UnlockGrant>, UnlockGrantError>> {
        Box::pin(async move {
            self.exchange().await.map_err(|err| match err {
                ExchangeError::Io => UnlockGrantError::Io,
                ExchangeError::Protocol => UnlockGrantError::Protocol,
                ExchangeError::Closed => UnlockGrantError::Closed,
            })
        })
    }
}
