//! Intake of the sonar verdict reports of the experimental ultrasonic presence sensing (GitHub
//! #819 PR 3, ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 3";
//! `Docs/IPC_PROTOCOL.md` §16).
//!
//! The user-level helper `soos-sonar-helper` of the session owner sends one-way
//! `SonarReport`s on the daemon socket. The dispatcher admits one only when the sonar is on
//! (`[presence] sonar_enabled = true`), from an unprivileged, non-subordinate peer whose kernel
//! `SO_PEERCRED` UID owns a local seat session, within a per-UID quota, with a sequence number
//! strictly greater than the previous one on the connection; anything else drops the
//! connection. An admitted report is kept in the [`SonarBoard`] under the peer's UID with its
//! `CLOCK_BOOTTIME` receive time; the presence worker's absence watch reads only the report of
//! the UID it watches.
//!
//! Restrict-only: a report can only let the camera stay off on a tick of the absence watch,
//! within `[presence] sonar_max_unconfirmed_s`. This module records a verdict and nothing else;
//! it names no session-control call and never answers the peer.

use std::sync::{Arc, Mutex};

use soos_policy::{RateLimitConfig, RateLimiter};
use soos_presence_core::sonar::{SonarInbox, SonarObservation, SonarVerdict};
use soos_protocol::sonar::{SonarReport, SonarVerdict as WireVerdict};

/// Reports admitted per peer UID per [`SONAR_RATE_WINDOW_NS`] (the helper sends at most about
/// four per second: one per verdict change, at least 250 ms apart, and a 1 s repeat).
pub const SONAR_MAX_REPORTS_PER_SEC: u32 = 8;
/// Window of [`SONAR_MAX_REPORTS_PER_SEC`].
pub const SONAR_RATE_WINDOW_NS: u64 = 1_000_000_000;
/// UIDs the sonar quota tracks (least recently used evicted).
pub const SONAR_MAX_TRACKED_UIDS: usize = 16;
/// Bound of the local seat session check of a reporting UID (blocking pool).
pub const SONAR_SESSION_CHECK_TIMEOUT_MS: u64 = 250;

/// The verdict class the daemon keeps; the unknown cause is dropped (never logged).
#[must_use]
pub const fn keep_verdict(verdict: WireVerdict) -> SonarVerdict {
    match verdict {
        WireVerdict::Present => SonarVerdict::Present,
        WireVerdict::Absent => SonarVerdict::Absent,
        WireVerdict::Approaching => SonarVerdict::Approaching,
        WireVerdict::Leaving => SonarVerdict::Leaving,
        WireVerdict::Unknown(_) => SonarVerdict::Unknown,
    }
}

/// The latest admitted report per UID, shared by the dispatcher (writer) and the presence
/// worker (reader). A poisoned lock reads as "no report" (camera-only) and records nothing.
#[derive(Debug, Clone, Default)]
pub struct SonarBoard {
    inbox: Arc<Mutex<SonarInbox>>,
}

impl SonarBoard {
    /// An empty board.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `verdict`, received at `received_ns` (`CLOCK_BOOTTIME`), as the latest of `uid`.
    pub fn record(&self, uid: u32, verdict: SonarVerdict, received_ns: u64) {
        if let Ok(mut inbox) = self.inbox.lock() {
            inbox.record(
                uid,
                SonarObservation {
                    verdict,
                    received_ns,
                },
            );
        }
    }

    /// The latest report of `uid`; `None` without one or on a poisoned lock.
    #[must_use]
    pub fn latest(&self, uid: u32) -> Option<SonarObservation> {
        self.inbox.lock().ok().and_then(|inbox| inbox.latest(uid))
    }
}

/// Why a report was not admitted. Every refusal drops the connection without an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarRefusal {
    /// `[presence] sonar_enabled` is off.
    Disabled,
    /// Root or a subordinate account: the helper runs as the session owner only.
    PeerNotAllowed,
    /// The monotonic or boot clock failed.
    Clock,
    /// The per-UID quota is exceeded.
    RateLimited,
    /// The peer UID owns no local seat session (or the check failed or expired).
    NoLocalSession,
    /// The sequence number did not grow on this connection.
    Sequence,
}

impl SonarRefusal {
    /// Stable log spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::PeerNotAllowed => "peer_not_allowed",
            Self::Clock => "clock",
            Self::RateLimited => "rate_limited",
            Self::NoLocalSession => "no_local_session",
            Self::Sequence => "sequence",
        }
    }
}

/// The dispatcher side of the sonar: the board and the per-UID quota. Present only when the
/// sonar is on.
#[derive(Debug)]
pub struct SonarIntake {
    board: SonarBoard,
    limiter: tokio::sync::Mutex<RateLimiter>,
}

impl SonarIntake {
    /// An intake writing into `board`.
    #[must_use]
    pub fn new(board: SonarBoard) -> Self {
        Self {
            board,
            limiter: tokio::sync::Mutex::new(RateLimiter::new(RateLimitConfig::new_with_capacity(
                SONAR_MAX_REPORTS_PER_SEC,
                SONAR_RATE_WINDOW_NS,
                SONAR_MAX_TRACKED_UIDS,
            ))),
        }
    }

    /// The shared board.
    #[must_use]
    pub const fn board(&self) -> &SonarBoard {
        &self.board
    }

    /// The quota of `uid` at `now_ns` (`CLOCK_MONOTONIC`).
    pub(crate) async fn within_quota(&self, uid: u32, now_ns: u64) -> bool {
        self.limiter
            .lock()
            .await
            .check_and_record(uid, now_ns)
            .is_ok()
    }
}

/// The per-connection sequence rule: the first report of a connection is any, each later one
/// strictly greater. Returns whether `report` is admitted, and remembers it when it is.
pub fn advance_sequence(last: &mut Option<u32>, report: &SonarReport) -> bool {
    match *last {
        Some(previous) if report.seq <= previous => false,
        _ => {
            *last = Some(report.seq);
            true
        }
    }
}
