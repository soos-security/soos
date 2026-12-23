//! The activity notice of a proximity tap unlock (GitHub #684; ADR 2026-12-19 "Proximity Tap
//! Unlock: Signed Challenge From the Paired Phone" item (15); `Docs/PROXIMITY_TAP_UNLOCK.md`).
//!
//! `soos-daemon` unlocks the owner's session after a verified tap on the paired phone. It is
//! root and has no push path; `soos-remote` runs as the owner and has one. So the companion asks
//! the daemon, on its existing socket, for the record of the accepted tap unlocks of its own uid
//! (`RequestKind::TapUnlockNotice`) and tells the owner's subscribed devices with the activity
//! notice of Web Push.
//!
//! - [`DaemonTapNoticeClient`]: one connection per poll, closed as soon as the answer is read
//!   (the daemon admits two connections per account at once), bounded by
//!   [`TAP_NOTICE_CONNECT_TIMEOUT_MS`] and [`TAP_NOTICE_IO_TIMEOUT_MS`]; the daemon peer must be
//!   root; the answer must be bound to the request. A refusal means "not served" (tap unlock is
//!   off, which is the default).
//! - `run_tap_notice`: the poll task, started only when Web Push is active. The cadence and the
//!   "once per unlock" rule are the pure `TapNoticeWatch` of `soos-push-core`.
//!
//! This path only reads: it holds no logind access and can unlock nothing, and the daemon never
//! waits for it. No logging here.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use soos_protocol::codec::decode;
use soos_protocol::types::{RequestKind, TapUnlockNoticeResponse};

use crate::auth::{system_random, RandomSource};
use crate::daemon_request::{bound_fresh_reply, DaemonRequest, ExchangeError};
use crate::push::PushRuntime;
use crate::{TAP_NOTICE_CONNECT_TIMEOUT_MS, TAP_NOTICE_IO_TIMEOUT_MS};

// The watch, the notice and its payload: defined once in `soos-push-core`.
pub use soos_push_core::{
    tap_activity_payload, tap_activity_payload_stamped, TapNoticePoll, TapNoticeReading,
    TapNoticeStep, TapNoticeWatch, TapUnlockNotice,
};

/// Why a poll gave no outcome. Fixed texts, no detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TapNoticeError {
    /// Connect, read or write failure or timeout, or the daemon peer is not root.
    #[error("daemon connection failed")]
    Io,
    /// Malformed, stale or unbound answer.
    #[error("daemon protocol error")]
    Protocol,
}

/// Seam of the poll task (tests inject a scripted source). A source bounds its own poll.
pub trait TapNoticeSource: Send + Sync {
    /// Asks the daemon once for the tap unlock record of the own uid.
    fn poll(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<TapNoticePoll, TapNoticeError>> + Send + '_>>;
}

/// Production source: one request to the daemon socket per poll.
pub struct DaemonTapNoticeClient {
    socket_path: PathBuf,
    uid: u32,
    expected_daemon_uid: u32,
    random: RandomSource,
}

impl DaemonTapNoticeClient {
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

    async fn exchange(&self) -> Result<TapNoticePoll, TapNoticeError> {
        let map = |err| match err {
            ExchangeError::Io | ExchangeError::Closed => TapNoticeError::Io,
            ExchangeError::Protocol => TapNoticeError::Protocol,
        };
        let (frame, request_id) = DaemonRequest {
            socket_path: &self.socket_path,
            uid: self.uid,
            expected_daemon_uid: self.expected_daemon_uid,
            random: &self.random,
            connect_timeout_ms: TAP_NOTICE_CONNECT_TIMEOUT_MS,
            io_timeout_ms: TAP_NOTICE_IO_TIMEOUT_MS,
        }
        .exchange(RequestKind::TapUnlockNotice)
        .await
        .map_err(map)?;
        // The record: only a current answer bound to this request.
        if let Ok(answer) = decode::<TapUnlockNoticeResponse>(&frame) {
            if !answer.is_current() || !answer.matches_request(&request_id) {
                return Err(TapNoticeError::Protocol);
            }
            return Ok(TapNoticePoll::Served(TapNoticeReading {
                sequence: answer.sequence,
                last_unix_ms: answer.last_unix_ms,
                phone: answer.phone,
            }));
        }
        // Anything else must be a fresh refusal bound to this request: the daemon knows the
        // kind and does not serve it (tap unlock off, or its quota). Its verdict is not read.
        bound_fresh_reply(&frame, &request_id).map_err(map)?;
        Ok(TapNoticePoll::NotServed)
    }
}

impl TapNoticeSource for DaemonTapNoticeClient {
    fn poll(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<TapNoticePoll, TapNoticeError>> + Send + '_>> {
        Box::pin(self.exchange())
    }
}

/// The poll task: asks `source`, queues the activity notice of each accepted tap unlock on
/// `push`, and waits the delay the watch gives (5 s while the daemon serves the record, 60 s
/// after a refusal; an error is retried at 5 s for at most a minute when the daemon served the
/// record before, else after 60 s). `started_unix_ms` is the PC wall clock when the service
/// started. Never returns.
pub(crate) async fn run_tap_notice(
    source: Arc<dyn TapNoticeSource>,
    push: Arc<PushRuntime>,
    started_unix_ms: u64,
) {
    let mut watch = TapNoticeWatch::new(started_unix_ms);
    loop {
        let poll = source.poll().await.unwrap_or(TapNoticePoll::Failed);
        let step = watch.observe(poll);
        if let Some(notice) = step.notice {
            push.note_tap_unlock(notice);
        }
        tokio::time::sleep(Duration::from_millis(step.next_poll_ms)).await;
    }
}
