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
use std::time::Duration;

use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    Request, RequestId, RequestKind, Response, Verdict, CURRENT_VERSION, MAX_MESSAGE_SIZE,
    MAX_RESPONSE_FUTURE_SKEW_NS, REQUEST_ID_LEN,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use crate::auth::{system_random, RandomSource};
use crate::{CAMERA_DAEMON_CONNECT_TIMEOUT_MS, CAMERA_DAEMON_IO_TIMEOUT_MS, CAMERA_DAEMON_SERVICE};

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
        let mut request_id: RequestId = [0u8; REQUEST_ID_LEN];
        (self.random)(&mut request_id).map_err(|_| LostModeError::Io)?;
        let request = Request {
            version: CURRENT_VERSION,
            kind: RequestKind::LostMode,
            request_id,
            uid_hint: self.uid,
            service: CAMERA_DAEMON_SERVICE.to_string(),
            deadline_monotonic_ns: u64::MAX,
        };
        let encoded = encode_request(&request).map_err(|_| LostModeError::Protocol)?;

        let connect = async {
            let stream = UnixStream::connect(&self.socket_path)
                .await
                .map_err(|_| LostModeError::Io)?;
            let cred = stream.peer_cred().map_err(|_| LostModeError::Io)?;
            if cred.uid() != self.expected_daemon_uid {
                return Err(LostModeError::Io);
            }
            Ok(stream)
        };
        let mut stream = timeout(
            Duration::from_millis(CAMERA_DAEMON_CONNECT_TIMEOUT_MS),
            connect,
        )
        .await
        .map_err(|_| LostModeError::Io)??;

        let io = async {
            stream
                .write_all(&encoded)
                .await
                .map_err(|_| LostModeError::Io)?;
            stream.flush().await.map_err(|_| LostModeError::Io)?;
            let mut len_bytes = [0u8; 4];
            stream
                .read_exact(&mut len_bytes)
                .await
                .map_err(|_| LostModeError::Io)?;
            let declared = usize::try_from(u32::from_be_bytes(len_bytes))
                .map_err(|_| LostModeError::Protocol)?;
            if declared == 0 || declared > MAX_MESSAGE_SIZE {
                return Err(LostModeError::Protocol);
            }
            let mut buf = vec![0u8; declared.saturating_add(len_bytes.len())];
            if let Some(prefix) = buf.get_mut(..len_bytes.len()) {
                prefix.copy_from_slice(&len_bytes);
            }
            let payload = buf
                .get_mut(len_bytes.len()..)
                .ok_or(LostModeError::Protocol)?;
            stream
                .read_exact(payload)
                .await
                .map_err(|_| LostModeError::Io)?;
            Ok(buf)
        };
        let buf = timeout(Duration::from_millis(CAMERA_DAEMON_IO_TIMEOUT_MS), io)
            .await
            .map_err(|_| LostModeError::Io)??;
        interpret_reply(&buf, &request_id)
    }
}

impl LostModeSink for DaemonLostModeClient {
    fn arm(&self) -> Pin<Box<dyn Future<Output = Result<(), LostModeError>> + Send + '_>> {
        Box::pin(self.exchange())
    }
}

/// `CLOCK_MONOTONIC` in nanoseconds; 0 (rejected by `check_freshness`) on failure.
fn monotonic_now_ns() -> u64 {
    nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC)
        .ok()
        .and_then(|ts| {
            let secs = u64::try_from(ts.tv_sec()).ok()?;
            let nanos = u64::try_from(ts.tv_nsec()).ok()?;
            Some(secs.saturating_mul(1_000_000_000).saturating_add(nanos))
        })
        .unwrap_or(0)
}

/// Decodes a framed reply and maps it: bound to the request, fresh, and `Allow` (the daemon's
/// "the latch is armed" answer) is success; every other verdict is a refusal.
fn interpret_reply(buf: &[u8], request_id: &RequestId) -> Result<(), LostModeError> {
    let response = decode::<Response>(buf).map_err(|_| LostModeError::Protocol)?;
    if !response.matches_request(request_id) {
        return Err(LostModeError::Protocol);
    }
    if response
        .check_freshness(monotonic_now_ns(), MAX_RESPONSE_FUTURE_SKEW_NS)
        .is_err()
    {
        return Err(LostModeError::Protocol);
    }
    match response.verdict {
        Verdict::Allow => Ok(()),
        Verdict::Deny | Verdict::ProtocolError | Verdict::Unavailable => {
            Err(LostModeError::Refused)
        }
    }
}
