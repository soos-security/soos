//! One short-lived, bounded request to the daemon socket, shared by the lost-mode arming
//! ([`crate::lost_mode`]), the remote unlock permit ([`crate::unlock_permit`]), the tap unlock
//! notice ([`crate::tap_notice`]) and the question of the history ([`crate::unlock_grant`]).
//!
//! One connection per request, closed when the reply is read: the first two are rare and
//! human-paced, the notice is polled every few seconds at most, the question is
//! asked once per unlock. The daemon peer must have the
//! expected uid (root in production), checked before any byte is written; connect and the
//! exchange each have their own bound. `send` returns a framed `Response` bound to the request
//! and fresh; `exchange` returns the raw frame for a kind with an answer type of its own, and
//! its caller checks the binding. No logging here (the server writes the audit lines).

use std::path::Path;
use std::time::Duration;

use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    Request, RequestId, RequestKind, Response, CURRENT_VERSION, MAX_MESSAGE_SIZE,
    MAX_RESPONSE_FUTURE_SKEW_NS, REQUEST_ID_LEN,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use crate::auth::RandomSource;
use crate::CAMERA_DAEMON_SERVICE;

/// Why no usable reply was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExchangeError {
    /// Connect, read or write failure or timeout, a CSPRNG failure, or the daemon peer does not
    /// have the expected uid.
    Io,
    /// Malformed, oversize, stale or unbound reply.
    Protocol,
    /// The daemon closed the connection before the first byte of a reply: what a daemon older
    /// than a request kind does with it (it fails to decode the request).
    Closed,
}

/// The daemon at `socket_path`, asked for the own `uid`.
pub(crate) struct DaemonRequest<'a> {
    pub socket_path: &'a Path,
    pub uid: u32,
    pub expected_daemon_uid: u32,
    pub random: &'a RandomSource,
    pub connect_timeout_ms: u64,
    pub io_timeout_ms: u64,
}

impl DaemonRequest<'_> {
    /// Sends one `kind` request and returns the fresh reply bound to it.
    pub(crate) async fn send(&self, kind: RequestKind) -> Result<Response, ExchangeError> {
        let (buf, request_id) = self.exchange(kind).await?;
        bound_fresh_reply(&buf, &request_id)
    }

    /// Sends one `kind` request and returns the reply frame (length prefix included, at most
    /// `MAX_MESSAGE_SIZE`) and the request id, for a kind that is not always answered with a
    /// `Response`. The caller decodes the frame and checks its binding to the id.
    pub(crate) async fn exchange(
        &self,
        kind: RequestKind,
    ) -> Result<(Vec<u8>, RequestId), ExchangeError> {
        let mut request_id: RequestId = [0u8; REQUEST_ID_LEN];
        (self.random)(&mut request_id).map_err(|_| ExchangeError::Io)?;
        let request = Request {
            version: CURRENT_VERSION,
            kind,
            request_id,
            uid_hint: self.uid,
            service: CAMERA_DAEMON_SERVICE.to_string(),
            deadline_monotonic_ns: u64::MAX,
        };
        let encoded = encode_request(&request).map_err(|_| ExchangeError::Protocol)?;

        let connect = async {
            let stream = UnixStream::connect(self.socket_path)
                .await
                .map_err(|_| ExchangeError::Io)?;
            let cred = stream.peer_cred().map_err(|_| ExchangeError::Io)?;
            if cred.uid() != self.expected_daemon_uid {
                return Err(ExchangeError::Io);
            }
            Ok(stream)
        };
        let mut stream = timeout(Duration::from_millis(self.connect_timeout_ms), connect)
            .await
            .map_err(|_| ExchangeError::Io)??;

        let io = async {
            stream
                .write_all(&encoded)
                .await
                .map_err(|_| ExchangeError::Io)?;
            stream.flush().await.map_err(|_| ExchangeError::Io)?;
            let mut len_bytes = [0u8; 4];
            let first = stream
                .read(&mut len_bytes)
                .await
                .map_err(|_| ExchangeError::Io)?;
            if first == 0 {
                return Err(ExchangeError::Closed);
            }
            if let Some(rest) = len_bytes.get_mut(first..) {
                stream
                    .read_exact(rest)
                    .await
                    .map_err(|_| ExchangeError::Io)?;
            }
            let declared = usize::try_from(u32::from_be_bytes(len_bytes))
                .map_err(|_| ExchangeError::Protocol)?;
            if declared == 0 || declared > MAX_MESSAGE_SIZE {
                return Err(ExchangeError::Protocol);
            }
            let mut buf = vec![0u8; declared.saturating_add(len_bytes.len())];
            if let Some(prefix) = buf.get_mut(..len_bytes.len()) {
                prefix.copy_from_slice(&len_bytes);
            }
            let payload = buf
                .get_mut(len_bytes.len()..)
                .ok_or(ExchangeError::Protocol)?;
            stream
                .read_exact(payload)
                .await
                .map_err(|_| ExchangeError::Io)?;
            Ok(buf)
        };
        let buf = timeout(Duration::from_millis(self.io_timeout_ms), io)
            .await
            .map_err(|_| ExchangeError::Io)??;
        Ok((buf, request_id))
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

/// Decodes a framed reply that must be bound to the request and fresh.
pub(crate) fn bound_fresh_reply(
    buf: &[u8],
    request_id: &RequestId,
) -> Result<Response, ExchangeError> {
    let response = decode::<Response>(buf).map_err(|_| ExchangeError::Protocol)?;
    if !response.matches_request(request_id) {
        return Err(ExchangeError::Protocol);
    }
    if response
        .check_freshness(monotonic_now_ns(), MAX_RESPONSE_FUTURE_SKEW_NS)
        .is_err()
    {
        return Err(ExchangeError::Protocol);
    }
    Ok(response)
}
