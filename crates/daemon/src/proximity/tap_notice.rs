//! The tap unlock notice of the root daemon (GitHub #684, the activity notice of a proximity tap
//! unlock; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" item
//! (14); `Docs/PROXIMITY_TAP_UNLOCK.md`).
//!
//! [`TapNoticeBoard`] is the one record the tap driver writes after an `UnlockSession` call and
//! the dispatcher reads for `RequestKind::TapUnlockNotice`, which `soos-remote` polls to send
//! the activity notice. [`TapNoticeDesk`] is the dispatcher side: the board and a per-peer-UID
//! quota. Both exist only when `[proximity] tap_unlock` is on.
//!
//! Writing and reading are one short `std` mutex each: nothing here awaits a peer, so a slow or
//! missing `soos-remote` cannot delay an unlock. The record holds a count, a time and a 32-bit
//! fingerprint of the phone's device id; nothing here logs.

use std::sync::{Arc, Mutex};

use soos_policy::{RateLimitConfig, RateLimiter};
use soos_proximity::{DeviceId, TapNoticeLedger, TapNoticeRecord};

/// Answers per peer UID per [`TAP_NOTICE_RATE_WINDOW_NS`] (`soos-remote` asks once per 5 s).
pub const TAP_NOTICE_MAX_REQUESTS_PER_SEC: u32 = 2;
/// Window of [`TAP_NOTICE_MAX_REQUESTS_PER_SEC`].
pub const TAP_NOTICE_RATE_WINDOW_NS: u64 = 1_000_000_000;
/// Peer UIDs the quota tracks at once (the least recently used one is evicted beyond it).
pub const TAP_NOTICE_MAX_TRACKED_UIDS: usize = 16;

/// The record of accepted tap unlocks, shared by the tap driver (writer) and the dispatcher
/// (reader). A poisoned lock records nothing and reads as the neutral record.
#[derive(Debug, Clone, Default)]
pub struct TapNoticeBoard {
    ledger: Arc<Mutex<TapNoticeLedger>>,
}

impl TapNoticeBoard {
    /// An empty board.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// One accepted tap unlock of the session of `uid` by `device` at `now_unix_ms`.
    pub fn record(&self, uid: u32, device: &DeviceId, now_unix_ms: u64) {
        if let Ok(mut ledger) = self.ledger.lock() {
            ledger.record(uid, device, now_unix_ms);
        }
    }

    /// The record of `uid`; the neutral record without one or on a poisoned lock.
    #[must_use]
    pub fn view(&self, uid: u32) -> TapNoticeRecord {
        self.ledger
            .lock()
            .map_or_else(|_| TapNoticeRecord::default(), |ledger| ledger.view(uid))
    }
}

/// The dispatcher side of the notice: the board and the per-peer-UID quota. Present only when
/// tap unlock is on.
#[derive(Debug)]
pub struct TapNoticeDesk {
    board: TapNoticeBoard,
    limiter: tokio::sync::Mutex<RateLimiter>,
}

impl TapNoticeDesk {
    /// A desk reading `board`.
    #[must_use]
    pub fn new(board: TapNoticeBoard) -> Self {
        Self {
            board,
            limiter: tokio::sync::Mutex::new(RateLimiter::new(RateLimitConfig::new_with_capacity(
                TAP_NOTICE_MAX_REQUESTS_PER_SEC,
                TAP_NOTICE_RATE_WINDOW_NS,
                TAP_NOTICE_MAX_TRACKED_UIDS,
            ))),
        }
    }

    /// The record of `uid_hint` for the peer `peer_uid` at `now_ns` (`CLOCK_MONOTONIC`); `None`
    /// beyond the quota of the peer. Read-only.
    pub async fn read(&self, peer_uid: u32, uid_hint: u32, now_ns: u64) -> Option<TapNoticeRecord> {
        self.limiter
            .lock()
            .await
            .check_and_record(peer_uid, now_ns)
            .ok()?;
        Some(self.board.view(uid_hint))
    }
}
