//! Admission of `PasswordFailed` events (security review 2026-11-10: DIPCC-01 #514,
//! DIPC-03 #511, EVID-02 #529; refines ADR 2026-09-30 "PasswordFailed Event Trust Model").
//!
//! [`EventGate::admit`] decides, without I/O of its own, whether an event may make the daemon
//! seal an evidence snapshot, in this order:
//! 1. a remote-login PAM service ([`REMOTE_LOGIN_SERVICES`]) never captures and consumes no
//!    quota: the camera shows whoever sits at the PC, not the remote client;
//! 2. an unprivileged peer reports only for itself (unchanged trust rule);
//! 3. quota: a root peer is counted per PAM service and per target UID, so a flood of one
//!    service or one target never starves another; an unprivileged peer is counted per account
//!    ([`PeerAccount::quota_key`], one key for every subordinate UID);
//! 4. an unprivileged self-report captures only while the peer owns a local seat session (the
//!    injected predicate), so a session-less or subordinate UID never reaches the store;
//! 5. the capture reason records the sanitized service: `PasswordFailed:<service>`.

use std::collections::HashMap;

use soos_policy::{RateLimitConfig, RateLimiter};
use soos_protocol::types::{Event, EventKind};

use crate::limits::{PeerAccount, PeerLimitsConfig};

/// Evidence reason prefix of a `PasswordFailed` capture.
pub const PASSWORD_FAILED_REASON_PREFIX: &str = "PasswordFailed";

/// PAM services whose failures come from a remote client (exact, ASCII case-insensitive).
pub const REMOTE_LOGIN_SERVICES: [&str; 5] =
    ["sshd", "dropbear", "cockpit", "xrdp-sesman", "remote"];

/// Per-service root limiters kept at once; further services share one overflow limiter.
pub const MAX_EVENT_SERVICES: usize = 16;

/// Bound of the dispatcher's local-seat-session check of an admitted unprivileged event, run on
/// the blocking pool after the gate mutex is released; past it the event captures nothing.
pub const EVENT_SEAT_CHECK_TIMEOUT_MS: u64 = 250;

/// Maximum length of the service part of an evidence reason.
pub const MAX_REASON_SERVICE_LEN: usize = 64;

/// Divisor of both daily evidence caps kept free of `PasswordFailed` captures for other reasons
/// (`PadFailed`): the last `cap / 5` slots (defaults: 2 per UID, 20 in total).
pub const EVIDENCE_HEADROOM_DIVISOR: u32 = 5;

/// Why an event captures nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventDrop {
    /// Not a `PasswordFailed` event.
    NotPasswordFailed,
    /// Reported by a remote-login PAM service.
    RemoteService,
    /// An unprivileged peer reported for another UID.
    ForeignUid,
    /// The quota of this peer account (or of this root service and target) is exhausted.
    QuotaExceeded,
    /// The unprivileged peer owns no local seat session.
    NoLocalSeatSession,
}

impl EventDrop {
    /// Stable, value-free reason code for logs.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::NotPasswordFailed => "not_password_failed",
            Self::RemoteService => "remote_service",
            Self::ForeignUid => "foreign_uid",
            Self::QuotaExceeded => "quota_exceeded",
            Self::NoLocalSeatSession => "no_local_seat_session",
        }
    }
}

/// An admitted event: capture the current camera frame under `target_uid` with `reason`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventCapture {
    /// UID the snapshot is filed under.
    pub target_uid: u32,
    /// Evidence reason (`PasswordFailed:<service>`).
    pub reason: String,
}

/// Returns whether `service` is a remote-login PAM service.
#[must_use]
pub fn is_remote_login_service(service: &str) -> bool {
    REMOTE_LOGIN_SERVICES
        .iter()
        .any(|remote| remote.eq_ignore_ascii_case(service))
}

/// Evidence reason of a `PasswordFailed` capture: the prefix, `:`, then the service reduced to
/// `[A-Za-z0-9._-]` and at most [`MAX_REASON_SERVICE_LEN`] bytes (`unknown` when empty).
#[must_use]
pub fn password_failed_evidence_reason(service: &str) -> String {
    let cleaned: String = service
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(MAX_REASON_SERVICE_LEN)
        .collect();
    let service = if cleaned.is_empty() {
        "unknown"
    } else {
        cleaned.as_str()
    };
    format!("{PASSWORD_FAILED_REASON_PREFIX}:{service}")
}

/// Bounded event quotas: one limiter for unprivileged accounts, one per root PAM service (at
/// most [`MAX_EVENT_SERVICES`]) plus one shared overflow limiter.
#[derive(Debug)]
pub struct EventGate {
    config: RateLimitConfig,
    unprivileged: RateLimiter,
    root_by_service: HashMap<String, RateLimiter>,
    root_overflow: RateLimiter,
}

impl EventGate {
    /// Builds the gate from `[peer_limits] max_events_per_window` / `event_window_ms`.
    #[must_use]
    pub fn new(limits: &PeerLimitsConfig) -> Self {
        let config = limits.event_rate_limit_config();
        Self {
            unprivileged: RateLimiter::new(config),
            root_overflow: RateLimiter::new(config),
            root_by_service: HashMap::new(),
            config,
        }
    }

    /// Number of per-service root limiters currently kept.
    #[must_use]
    pub fn tracked_services(&self) -> usize {
        self.root_by_service.len()
    }

    /// Decides whether `event` from `peer` (kernel UID `peer_uid`) seals a snapshot at
    /// `now_ns`. `has_local_seat_session` is consulted only for an unprivileged peer, after
    /// its quota.
    ///
    /// # Errors
    /// The [`EventDrop`] reason when nothing may be captured.
    pub fn admit(
        &mut self,
        peer: PeerAccount,
        peer_uid: u32,
        event: &Event,
        now_ns: u64,
        has_local_seat_session: impl FnOnce(u32) -> bool,
    ) -> Result<EventCapture, EventDrop> {
        if event.kind != EventKind::PasswordFailed {
            return Err(EventDrop::NotPasswordFailed);
        }
        if is_remote_login_service(&event.service) {
            return Err(EventDrop::RemoteService);
        }
        let privileged = peer == PeerAccount::Root;
        if !privileged && event.uid.is_some_and(|claimed| claimed != peer_uid) {
            return Err(EventDrop::ForeignUid);
        }
        let target_uid = event.uid.unwrap_or(peer_uid);
        let limiter = if privileged {
            self.root_limiter(&event.service)
        } else {
            &mut self.unprivileged
        };
        let key = if privileged {
            target_uid
        } else {
            peer.quota_key()
        };
        if limiter.check_and_record(key, now_ns).is_err() {
            return Err(EventDrop::QuotaExceeded);
        }
        if !privileged && !has_local_seat_session(peer_uid) {
            return Err(EventDrop::NoLocalSeatSession);
        }
        Ok(EventCapture {
            target_uid,
            reason: password_failed_evidence_reason(&event.service),
        })
    }

    fn root_limiter(&mut self, service: &str) -> &mut RateLimiter {
        let key = password_failed_evidence_reason(service);
        if !self.root_by_service.contains_key(&key)
            && self.root_by_service.len() >= MAX_EVENT_SERVICES
        {
            return &mut self.root_overflow;
        }
        self.root_by_service
            .entry(key)
            .or_insert_with(|| RateLimiter::new(self.config))
    }
}
