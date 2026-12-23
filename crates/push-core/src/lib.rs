//! Tokio-free Web Push domain of the soos remote companion (GitHub #671, the push extraction of
//! the split of the companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and
//! 5; ADR 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`"): the `0600`
//! subscription store, the pure coalescing scheduler, the Declarative Web Push payloads and
//! their fixed vocabulary, the activity, alarm and back-online notices, the transport seam and
//! the `GET /api/push` view types; and the Tokio-free offline history behind the back-online
//! notice: the NetworkManager reading classifier, the run marker, the pure tracker, the
//! `remote-network.json` store and the `GET /api/offline` view types (ADR 2026-12-12 "Offline
//! History and Lock-Screen Resolution Join the Tokio-Free Crates").
//!
//! Every item lived in `soos-remote` (`push.rs`, `offline.rs`, `config::PushPreviews` and the
//! crate constants) before the move and is re-exported there at its former path. The companion
//! keeps the effectful glue: the Unix-socket client of `soos-push-sender`, the push runtime
//! shared with the server, the dispatcher task, the store-lock retry loop on the blocking pool,
//! the route handlers, the audit events, and the NetworkManager poller, the kernel clocks and
//! the offline runtime. Nothing
//! here logs, spawns a task or a process, or opens a socket, and nothing uses tokio.
//!
//! This file is the single source of the moved constants (spec rule 3).

#![forbid(unsafe_code)]

pub mod offline;
pub mod push;
// The activity notice of a proximity tap unlock (GitHub #684). Private on purpose: the public
// modules and the top-level items of `push.rs` are a closed list (invariant SPL20), so the new
// items are re-exported from the crate root instead.
mod tap_notice;

pub use tap_notice::{
    tap_activity_payload, tap_activity_payload_stamped, TapNoticePoll, TapNoticeReading,
    TapNoticeStep, TapNoticeWatch, TapUnlockNotice,
};

// ---------------------------------------------------------------------------------------
// Web Push store and scheduler bounds (architect spec `AI/architect_spec_remote_web_push.md`
// §3.1).
// ---------------------------------------------------------------------------------------

/// Stored push subscriptions; a further distinct endpoint is refused, never evicted.
pub const MAX_PUSH_SUBSCRIPTIONS: usize = 4;
/// Largest push store file.
pub const MAX_PUSH_STORE_BYTES: usize = 16_384;
/// The first send after a quiet period waits this long.
pub const PUSH_COALESCE_MS: u64 = 3000;
/// Spacing between two alert notifications.
pub const PUSH_MIN_INTERVAL_MS: u64 = 30_000;
/// Alert notifications per rolling hour.
pub const PUSH_MAX_PER_HOUR: u32 = 20;

/// Largest message sequence number (GitHub #568): JavaScript's `Number.MAX_SAFE_INTEGER`, so
/// the service worker compares every sequence number exactly. A stored larger value is
/// malformed; a subscription at the bound is never stamped again.
pub const MAX_PUSH_SEQUENCE: u64 = 9_007_199_254_740_991;
/// Bytes of a delivery receipt tag (truncated HMAC-SHA-256, GitHub #568).
pub const PUSH_RECEIPT_TAG_BYTES: usize = 16;
/// Characters of a delivery receipt tag in unpadded base64url.
pub const PUSH_RECEIPT_TAG_CHARS: usize = 22;

const _: () = assert!(MAX_PUSH_SEQUENCE == (1u64 << 53) - 1);
const _: () = assert!(PUSH_RECEIPT_TAG_CHARS == (PUSH_RECEIPT_TAG_BYTES * 4).div_ceil(3));
// Four subscriptions of the longest endpoint with keys and sequence numbers, the VAPID key and
// the receipt key fit the store bound.
const _: () = assert!(
    MAX_PUSH_SUBSCRIPTIONS * (soos_push_protocol::MAX_PUSH_ENDPOINT_BYTES + 256) + 512
        <= MAX_PUSH_STORE_BYTES
);
const _: () = assert!(PUSH_COALESCE_MS < PUSH_MIN_INTERVAL_MS);
const _: () = assert!(PUSH_MAX_PER_HOUR as u64 * PUSH_MIN_INTERVAL_MS <= 3_600_000);

// ---------------------------------------------------------------------------------------
// Tap unlock notice cadence (GitHub #684, ADR 2026-12-19 "Proximity Tap Unlock: Signed
// Challenge From the Paired Phone" item (15)).
// ---------------------------------------------------------------------------------------

/// Delay between two polls of the daemon's tap unlock record while the daemon serves it.
pub const TAP_NOTICE_POLL_INTERVAL_MS: u64 = 5_000;
/// Delay before the next poll when the daemon answers a refusal (tap unlock off, the
/// default), never served the record, or stopped answering.
pub const TAP_NOTICE_IDLE_POLL_INTERVAL_MS: u64 = 60_000;
/// Polls without a usable answer in a row that keep the short delay after the daemon served
/// the record (one minute of retries: a busy connection slot or a daemon restart passes).
pub const TAP_NOTICE_FAST_RETRIES: u32 = 12;

const _: () = assert!(TAP_NOTICE_POLL_INTERVAL_MS < TAP_NOTICE_IDLE_POLL_INTERVAL_MS);
const _: () = assert!(
    TAP_NOTICE_FAST_RETRIES as u64 * TAP_NOTICE_POLL_INTERVAL_MS
        <= TAP_NOTICE_IDLE_POLL_INTERVAL_MS
);

// ---------------------------------------------------------------------------------------
// Offline history bounds (ADR 2026-10-13 "Offline History and Back-Online Push Notifications
// in `soos-remote`", architect spec `AI/architect_spec_remote_offline_alerts.md` §3).
// ---------------------------------------------------------------------------------------

/// Largest offline history file; larger → `store_failed`.
pub const MAX_NETWORK_STORE_BYTES: usize = 8192;
/// Recorded intervals kept; the oldest is evicted.
pub const MAX_OFFLINE_INTERVALS: usize = 32;
/// Shortest recorded interval, also the smallest suspend recorded as `sleep`.
pub const OFFLINE_MIN_INTERVAL_MS: u64 = 30_000;
/// Consecutive `unknown` steps after which a held back-online notice is released (hosts
/// without a readable NetworkManager).
pub const OFFLINE_UNMONITORED_RELEASE_TICKS: u32 = 12;

// 192 bytes bound one serialized interval with four 20-digit numbers.
const _: () = assert!(MAX_OFFLINE_INTERVALS * 192 + 256 <= MAX_NETWORK_STORE_BYTES);
