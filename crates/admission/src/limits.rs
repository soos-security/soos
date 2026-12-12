//! Per-peer connection and event limits (GitHub #157 DMN-04, GitHub #175 DMN-03 hardening).
//!
//! Every limit is keyed on the kernel `SO_PEERCRED` UID of the connecting process, never on
//! payload data. The PAM module runs inside root processes (gdm-session-worker, sudo, su,
//! login, polkit-agent-helper), so root peers get a reserved share of the global capacity
//! that unprivileged peers (GUI, screen lockers, `soos-admin`, any `soos`-group process)
//! can never consume. Each unprivileged UID additionally holds at most
//! `max_connections_per_uid` connections, so a single account cannot starve other users.
//!
//! UIDs inside a subordinate range of `/etc/subuid` are one shared account
//! ([`PeerAccount::Subordinate`], security review 2026-11-10, GitHub #514): a `soos` member that
//! owns such a range cannot turn each of its subordinate UIDs into a separate account.
//!
//! The limiter is pure (no I/O, no clock) and its tracking table holds at most one entry per
//! connection currently in use, so its memory is bounded by the global capacity.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soos_policy::RateLimitConfig;
use thiserror::Error;

use crate::peer_origin::RootPeerOrigin;
use crate::subordinate_ids::SubordinateIdRanges;
use crate::AdmissionConfigError;

/// Default maximum concurrent connections per unprivileged peer UID.
pub const DEFAULT_MAX_CONNECTIONS_PER_UID: usize = 2;

/// Default number of connection permits reserved for root peers (the PAM module).
pub const DEFAULT_RESERVED_ROOT_CONNECTIONS: usize = 2;

/// Default maximum requests served on one connection before the daemon closes it.
///
/// At the ~30 requests per second of the GUI preview poll this forces a reconnect about
/// every 34 seconds; the lifetime cap below usually triggers first.
pub const DEFAULT_MAX_REQUESTS_PER_CONNECTION: usize = 1024;

/// Default maximum lifetime of one connection, in milliseconds.
pub const DEFAULT_MAX_CONNECTION_LIFETIME_MS: u64 = 30_000;

/// Default `PasswordFailed` events accepted per peer UID within [`DEFAULT_EVENT_WINDOW_MS`].
pub const DEFAULT_MAX_EVENTS_PER_WINDOW: u32 = 5;

/// Default sliding window of the per-peer event quota, in milliseconds.
pub const DEFAULT_EVENT_WINDOW_MS: u64 = 10_000;

/// Maximum distinct peer UIDs tracked by the event rate limiter (bounded memory).
pub const EVENT_RATE_MAX_TRACKED_UIDS: usize = 256;

/// Extra connections per unprivileged UID admitted only for one facial `Auth` request when the
/// UID already holds `max_connections_per_uid` connections (preview clients cannot starve the
/// user-level lock screen). Root peers never need it (no per-UID cap).
pub const AUTH_RESERVED_CONNECTIONS_PER_UID: usize = 1;

/// Time an auth-reserved connection may take to deliver its **whole first frame** (4-byte
/// length prefix and body) before it is closed without an answer. PAM connects, then shows
/// "[soos] Looking for face..." through the application's PAM conversation (`on_connected`,
/// `crates/pam/src/ipc.rs`), then writes its `Auth` request: that conversation call must
/// return within this window. Kept <= 250 ms: two existing contracts close an idle over-cap
/// connection against a 500 ms deadline. Not configurable.
pub const AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS: u64 = 200;

/// Time a root peer may take to deliver the **whole first frame** of a connection before it is
/// closed without an answer (security review 2026-11-10, PAM-01, GitHub #558). The PAM module
/// writes its complete request right after `connect` and only then calls the application
/// conversation, so a setuid host whose conversation the invoker can block no longer holds an
/// admitted, empty root connection for `connection_timeout`. Later requests of a persistent
/// root connection keep `connection_timeout`. Not configurable.
pub const ROOT_FIRST_REQUEST_TIMEOUT_MS: u64 = 200;

/// Key under which every subordinate UID is counted (`(uid_t)-1`, never a real account).
pub const SUBORDINATE_BUCKET_KEY: u32 = u32::MAX;

/// Connections held at once by all subordinate UIDs together (security review 2026-11-10,
/// DIPCC-01, GitHub #514). They never get the auth-reserved permit.
pub const SUBORDINATE_BUCKET_CONNECTIONS: usize = 1;

/// Concurrent connections one unprivileged invoker may hold through setuid-root PAM hosts
/// (`sudo`, `su -`, `polkit-agent-helper-1`), security review 2026-11-10 `PAM-01`,
/// GitHub #558. `SO_PEERCRED` reports the effective UID, so such a host is an euid-0 peer
/// and was previously bounded only by the global capacity: one local account could hold
/// every permit, the DMN-04 root reserve included, and deny face authentication to
/// everybody.
///
/// Deliberately equal to [`DEFAULT_MAX_CONNECTIONS_PER_UID`]: a setuid host must never give
/// an account more capacity than its own unprivileged account cap. Must be >= 1 so a normal
/// interactive `sudo` or `su -` face authentication always works; 2 leaves room for one
/// concurrent polkit prompt. Not configurable (ADR B, rejected alternative R4).
pub const ROOT_CONNECTIONS_PER_INVOKER: usize = 2;

/// Window within which the first frame of a connection must be complete, or `None` when the
/// outer `connection_timeout` applies: [`ROOT_FIRST_REQUEST_TIMEOUT_MS`] for root peers and
/// [`AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS`] for the auth-reserved permit.
#[must_use]
pub const fn first_request_timeout(peer_uid: u32, admission: AdmissionClass) -> Option<Duration> {
    match admission {
        AdmissionClass::AuthReserve => {
            Some(Duration::from_millis(AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS))
        }
        AdmissionClass::Regular if peer_uid == 0 => {
            Some(Duration::from_millis(ROOT_FIRST_REQUEST_TIMEOUT_MS))
        }
        AdmissionClass::Regular => None,
    }
}

/// The account a connecting peer is counted as (security review 2026-11-10, GitHub #514).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerAccount {
    /// UID 0: bounded only by the global capacity.
    Root,
    /// One unprivileged account per kernel UID.
    Account(u32),
    /// Any UID inside a subordinate range of `/etc/subuid` (or `(uid_t)-1`): one shared account.
    Subordinate,
}

impl PeerAccount {
    /// Classifies a kernel peer UID against the subordinate ranges.
    #[must_use]
    pub fn classify(peer_uid: u32, subordinate: &SubordinateIdRanges) -> Self {
        if peer_uid == 0 {
            Self::Root
        } else if peer_uid == SUBORDINATE_BUCKET_KEY || subordinate.contains(peer_uid) {
            Self::Subordinate
        } else {
            Self::Account(peer_uid)
        }
    }

    /// The account of a UID without subordinate ranges (the previous one-UID-one-account rule).
    #[must_use]
    pub const fn of_uid(peer_uid: u32) -> Self {
        if peer_uid == 0 {
            Self::Root
        } else {
            Self::Account(peer_uid)
        }
    }

    /// Key of the per-account quotas: the UID, `0` for root, [`SUBORDINATE_BUCKET_KEY`] for
    /// every subordinate UID.
    #[must_use]
    pub const fn quota_key(&self) -> u32 {
        match self {
            Self::Root => 0,
            Self::Account(uid) => *uid,
            Self::Subordinate => SUBORDINATE_BUCKET_KEY,
        }
    }
}

/// How a connection was admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionClass {
    /// Regular per-UID permit (any request).
    Regular,
    /// Auth-reserved permit: the first and only request must be `RequestKind::Auth`.
    AuthReserve,
}

/// Configuration of the `[peer_limits]` section of `daemon.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerLimitsConfig {
    /// Maximum concurrent connections of one unprivileged peer UID (root is exempt).
    pub max_connections_per_uid: usize,
    /// Permits of the global capacity usable only by root peers. Clamped at runtime so that
    /// at least one permit remains for unprivileged peers; rejected by [`Self::validate`]
    /// when it is not strictly below the capacity.
    pub reserved_root_connections: usize,
    /// Requests served on one connection before it is closed.
    pub max_requests_per_connection: usize,
    /// Maximum lifetime of one connection; checked before every request read.
    pub max_connection_lifetime: Duration,
    /// `PasswordFailed` events accepted per peer UID within `event_window` (root included).
    /// `0` drops every event.
    pub max_events_per_window: u32,
    /// Sliding window of the per-peer event quota.
    pub event_window: Duration,
}

impl Default for PeerLimitsConfig {
    fn default() -> Self {
        Self {
            max_connections_per_uid: DEFAULT_MAX_CONNECTIONS_PER_UID,
            reserved_root_connections: DEFAULT_RESERVED_ROOT_CONNECTIONS,
            max_requests_per_connection: DEFAULT_MAX_REQUESTS_PER_CONNECTION,
            max_connection_lifetime: Duration::from_millis(DEFAULT_MAX_CONNECTION_LIFETIME_MS),
            max_events_per_window: DEFAULT_MAX_EVENTS_PER_WINDOW,
            event_window: Duration::from_millis(DEFAULT_EVENT_WINDOW_MS),
        }
    }
}

impl PeerLimitsConfig {
    /// Validates the limits against the dispatcher capacity (`max_concurrent_connections`).
    ///
    /// # Errors
    ///
    /// Returns [`AdmissionConfigError`] (mapped by the daemon to `DaemonError::Config`) when
    /// the capacity or any per-connection bound is zero, or when `reserved_root_connections`
    /// leaves no permit for unprivileged peers.
    pub fn validate(&self, max_concurrent_connections: usize) -> Result<(), AdmissionConfigError> {
        if max_concurrent_connections == 0 {
            return Err(AdmissionConfigError(
                "[dispatcher] max_concurrent_connections must be at least 1".into(),
            ));
        }
        if self.reserved_root_connections >= max_concurrent_connections {
            return Err(AdmissionConfigError(format!(
                "[peer_limits] reserved_root_connections ({}) must be lower than \
                 [dispatcher] max_concurrent_connections ({})",
                self.reserved_root_connections, max_concurrent_connections
            )));
        }
        if self.max_connections_per_uid == 0 {
            return Err(AdmissionConfigError(
                "[peer_limits] max_connections_per_uid must be at least 1".into(),
            ));
        }
        if self.max_requests_per_connection == 0 {
            return Err(AdmissionConfigError(
                "[peer_limits] max_requests_per_connection must be at least 1".into(),
            ));
        }
        if self.max_connection_lifetime.is_zero() {
            return Err(AdmissionConfigError(
                "[peer_limits] max_connection_lifetime_ms must be at least 1".into(),
            ));
        }
        if self.event_window.is_zero() {
            return Err(AdmissionConfigError(
                "[peer_limits] event_window_ms must be at least 1".into(),
            ));
        }
        Ok(())
    }

    /// Rate limiter parameters of the per-peer `PasswordFailed` event quota.
    #[must_use]
    pub fn event_rate_limit_config(&self) -> RateLimitConfig {
        let window_ns = u64::try_from(self.event_window.as_nanos()).unwrap_or(u64::MAX);
        RateLimitConfig::new_with_capacity(
            self.max_events_per_window,
            window_ns,
            EVENT_RATE_MAX_TRACKED_UIDS,
        )
    }
}

/// Reason a connection was refused by [`PeerConnectionLimiter::try_acquire`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ConnectionRejection {
    /// Every permit of the global capacity is in use.
    #[error("global connection capacity exhausted")]
    GlobalCapacity,
    /// Only permits reserved for root peers remain.
    #[error("remaining connection permits are reserved for root peers")]
    ReservedForPrivileged,
    /// The unprivileged peer UID already holds its maximum number of connections.
    #[error("per-UID connection cap reached")]
    PerUidCap,
    /// A root peer launched by an unprivileged invoker through a setuid host: that invoker
    /// already holds [`ROOT_CONNECTIONS_PER_INVOKER`] root connections (GitHub #558).
    #[error("per-invoker root connection cap reached")]
    RootInvokerCap,
}

#[derive(Debug, Default)]
struct LimiterState {
    total: usize,
    unprivileged: usize,
    per_uid: HashMap<u32, usize>,
    /// Auth-reserved permits per unprivileged UID (at most
    /// [`AUTH_RESERVED_CONNECTIONS_PER_UID`] each).
    reserved_per_uid: HashMap<u32, usize>,
    /// Regular root permits per **invoking** account (GitHub #558). At most
    /// `capacity / ROOT_CONNECTIONS_PER_INVOKER` live entries, each released on permit drop,
    /// so the map stays bounded by the global capacity like every other table here. A
    /// separate map (not `per_uid`) because a setuid invoker's root permits must never count
    /// against that same account's regular, unprivileged per-UID quota.
    root_per_invoker: HashMap<u32, usize>,
}

/// Which counters a live permit holds; selects the map [`Drop`] decrements. Chosen over a
/// `key: Option<u32>` pair (the spec's other sanctioned representation) so `Drop` can match
/// on it exhaustively, with no wildcard arm: a bucket added later fails to compile here
/// instead of silently skipping a decrement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PermitBucket {
    /// Root peer with real UID 0 or unknown: the global `total` only.
    RootGlobal,
    /// Root peer launched by a setuid host: `total` + `root_per_invoker[invoker]`.
    RootInvoker(u32),
    /// Unprivileged regular permit: `total` + `unprivileged` + `per_uid[key]`.
    Unprivileged(u32),
    /// Unprivileged auth-reserved permit: `total` + `unprivileged` + `reserved_per_uid[key]`.
    AuthReserve(u32),
}

/// Decrements `map[key]` by one, removing the entry once it reaches zero (no unbounded
/// growth: a stale zero-count entry never lingers).
fn release_counted(map: &mut HashMap<u32, usize>, key: u32) {
    let remaining = map.get(&key).copied().unwrap_or(0).saturating_sub(1);
    if remaining == 0 {
        map.remove(&key);
    } else {
        map.insert(key, remaining);
    }
}

#[derive(Debug)]
struct LimiterShared {
    capacity: usize,
    unprivileged_capacity: usize,
    per_uid_cap: usize,
    state: Mutex<LimiterState>,
}

impl LimiterShared {
    fn lock(&self) -> MutexGuard<'_, LimiterState> {
        // The state holds plain counters; a poisoned lock never leaves them inconsistent
        // because every update below is completed without intermediate panics.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Bounded connection admission keyed on the kernel peer UID.
#[derive(Debug, Clone)]
pub struct PeerConnectionLimiter {
    shared: Arc<LimiterShared>,
}

impl PeerConnectionLimiter {
    /// Builds a limiter for `capacity` concurrent connections.
    ///
    /// `reserved_root_connections` is clamped to `capacity - 1` (and to zero for a capacity
    /// of one) so that unprivileged peers keep at least one permit.
    #[must_use]
    pub fn new(capacity: usize, limits: &PeerLimitsConfig) -> Self {
        let max_reserved = capacity.saturating_sub(1);
        let reserved = limits.reserved_root_connections.min(max_reserved);
        Self {
            shared: Arc::new(LimiterShared {
                capacity,
                unprivileged_capacity: capacity.saturating_sub(reserved),
                per_uid_cap: limits.max_connections_per_uid,
                state: Mutex::new(LimiterState::default()),
            }),
        }
    }

    /// Tries to admit one connection of `peer_uid` counted as [`PeerAccount::of_uid`]; the
    /// permit is released on drop.
    ///
    /// # Errors
    ///
    /// Returns the [`ConnectionRejection`] reason when the peer must be refused.
    pub fn try_acquire(&self, peer_uid: u32) -> Result<PeerConnectionPermit, ConnectionRejection> {
        self.try_acquire_account(PeerAccount::of_uid(peer_uid))
    }

    /// Tries to admit one connection of `account`; the permit is released on drop. Root is
    /// bounded by the global capacity only; an unprivileged account by the unprivileged
    /// capacity and its own cap (`max_connections_per_uid`, or
    /// [`SUBORDINATE_BUCKET_CONNECTIONS`] for all subordinate UIDs together).
    ///
    /// # Errors
    ///
    /// Returns the [`ConnectionRejection`] reason when the peer must be refused.
    pub fn try_acquire_account(
        &self,
        account: PeerAccount,
    ) -> Result<PeerConnectionPermit, ConnectionRejection> {
        let shared = &self.shared;
        let mut state = shared.lock();
        let bucket = match account {
            PeerAccount::Root => {
                if state.total >= shared.capacity {
                    return Err(ConnectionRejection::GlobalCapacity);
                }
                PermitBucket::RootGlobal
            }
            PeerAccount::Account(_) | PeerAccount::Subordinate => {
                // Checked before the global capacity: once the reserve is fully occupied by
                // privileged (root/setuid) permits, an unprivileged peer is refused
                // ReservedForPrivileged even if that happens to leave the global capacity at
                // its limit too (GitHub #558: a setuid invoker filling the whole reserve at
                // its own per-invoker cap must read the same as a genuine root peer doing
                // so, not as a generic capacity exhaustion).
                if state.unprivileged >= shared.unprivileged_capacity {
                    return Err(ConnectionRejection::ReservedForPrivileged);
                }
                if state.total >= shared.capacity {
                    return Err(ConnectionRejection::GlobalCapacity);
                }
                let key = account.quota_key();
                let cap = if account == PeerAccount::Subordinate {
                    SUBORDINATE_BUCKET_CONNECTIONS
                } else {
                    shared.per_uid_cap
                };
                let held = state.per_uid.get(&key).copied().unwrap_or(0);
                if held >= cap {
                    return Err(ConnectionRejection::PerUidCap);
                }
                state.per_uid.insert(key, held.saturating_add(1));
                state.unprivileged = state.unprivileged.saturating_add(1);
                PermitBucket::Unprivileged(key)
            }
        };
        state.total = state.total.saturating_add(1);
        drop(state);
        Ok(PeerConnectionPermit {
            shared: Arc::clone(&self.shared),
            peer_uid: account.quota_key(),
            bucket,
            class: AdmissionClass::Regular,
        })
    }

    /// Admits one regular connection of a root peer (`SO_PEERCRED` euid 0), bounding a
    /// setuid host against its invoking account (GitHub #558).
    ///
    /// Checked in order: the global capacity, then — for [`RootPeerOrigin::Setuid`] only —
    /// [`ROOT_CONNECTIONS_PER_INVOKER`] for that invoker. [`RootPeerOrigin::Root`] and
    /// [`RootPeerOrigin::Unknown`] behave exactly as `try_acquire_account(PeerAccount::Root)`
    /// did before this change: no per-account key, the reserved root permits reachable,
    /// `state.unprivileged` untouched. Nothing changes on refusal.
    ///
    /// # Errors
    /// [`ConnectionRejection::GlobalCapacity`] or [`ConnectionRejection::RootInvokerCap`].
    pub fn try_acquire_root(
        &self,
        origin: RootPeerOrigin,
    ) -> Result<PeerConnectionPermit, ConnectionRejection> {
        let shared = &self.shared;
        let mut state = shared.lock();
        if state.total >= shared.capacity {
            return Err(ConnectionRejection::GlobalCapacity);
        }
        let bucket = match origin.invoker() {
            Some(invoker) => {
                let held = state.root_per_invoker.get(&invoker).copied().unwrap_or(0);
                if held >= ROOT_CONNECTIONS_PER_INVOKER {
                    return Err(ConnectionRejection::RootInvokerCap);
                }
                state
                    .root_per_invoker
                    .insert(invoker, held.saturating_add(1));
                PermitBucket::RootInvoker(invoker)
            }
            None => PermitBucket::RootGlobal,
        };
        state.total = state.total.saturating_add(1);
        drop(state);
        Ok(PeerConnectionPermit {
            shared: Arc::clone(&self.shared),
            peer_uid: 0,
            bucket,
            class: AdmissionClass::Regular,
        })
    }

    /// Admits one auth-reserved connection of an unprivileged `peer_uid` counted as
    /// [`PeerAccount::of_uid`] (ADR 2026-10-12, S-3); see [`Self::try_acquire_auth_reserve_account`].
    ///
    /// # Errors
    ///
    /// As [`Self::try_acquire_auth_reserve_account`].
    pub fn try_acquire_auth_reserve(
        &self,
        peer_uid: u32,
    ) -> Result<PeerConnectionPermit, ConnectionRejection> {
        self.try_acquire_auth_reserve_account(PeerAccount::of_uid(peer_uid))
    }

    /// Admits one auth-reserved connection of an unprivileged `account` (ADR 2026-10-12,
    /// S-3); the permit is released on drop. Checked in order: the global capacity, the
    /// unprivileged capacity, then the account's reserved permits. Nothing changes on refusal.
    ///
    /// # Errors
    ///
    /// [`ConnectionRejection::GlobalCapacity`], [`ConnectionRejection::ReservedForPrivileged`],
    /// or [`ConnectionRejection::PerUidCap`] when the account already holds
    /// [`AUTH_RESERVED_CONNECTIONS_PER_UID`] reserved permits, for root (no per-UID cap, never
    /// reserved) and for subordinate UIDs (never reserved, GitHub #514).
    pub fn try_acquire_auth_reserve_account(
        &self,
        account: PeerAccount,
    ) -> Result<PeerConnectionPermit, ConnectionRejection> {
        let shared = &self.shared;
        let mut state = shared.lock();
        if state.total >= shared.capacity {
            return Err(ConnectionRejection::GlobalCapacity);
        }
        let PeerAccount::Account(peer_uid) = account else {
            return Err(ConnectionRejection::PerUidCap);
        };
        if state.unprivileged >= shared.unprivileged_capacity {
            return Err(ConnectionRejection::ReservedForPrivileged);
        }
        let held = state.reserved_per_uid.get(&peer_uid).copied().unwrap_or(0);
        if held >= AUTH_RESERVED_CONNECTIONS_PER_UID {
            return Err(ConnectionRejection::PerUidCap);
        }
        state
            .reserved_per_uid
            .insert(peer_uid, held.saturating_add(1));
        state.unprivileged = state.unprivileged.saturating_add(1);
        state.total = state.total.saturating_add(1);
        drop(state);
        Ok(PeerConnectionPermit {
            shared: Arc::clone(&self.shared),
            peer_uid,
            bucket: PermitBucket::AuthReserve(peer_uid),
            class: AdmissionClass::AuthReserve,
        })
    }

    /// Number of permits currently in use.
    #[must_use]
    pub fn in_use(&self) -> usize {
        self.shared.lock().total
    }

    /// Number of permits currently free (root view: reserved permits included).
    #[must_use]
    pub fn available(&self) -> usize {
        self.shared.capacity.saturating_sub(self.in_use())
    }

    /// Number of distinct unprivileged UIDs currently holding at least one regular or
    /// auth-reserved permit.
    #[must_use]
    pub fn tracked_uids(&self) -> usize {
        let state = self.shared.lock();
        let reserved_only = state
            .reserved_per_uid
            .keys()
            .filter(|uid| !state.per_uid.contains_key(uid))
            .count();
        state.per_uid.len().saturating_add(reserved_only)
    }
}

/// RAII connection permit returned by [`PeerConnectionLimiter::try_acquire`].
#[derive(Debug)]
pub struct PeerConnectionPermit {
    shared: Arc<LimiterShared>,
    peer_uid: u32,
    /// Which counters this permit holds; released by an exhaustive match in [`Drop`].
    bucket: PermitBucket,
    class: AdmissionClass,
}

impl PeerConnectionPermit {
    /// Kernel peer UID this permit was granted to ([`SUBORDINATE_BUCKET_KEY`] for the shared
    /// subordinate account).
    #[must_use]
    pub const fn peer_uid(&self) -> u32 {
        self.peer_uid
    }

    /// How this connection was admitted.
    #[must_use]
    pub const fn class(&self) -> AdmissionClass {
        self.class
    }
}

impl Drop for PeerConnectionPermit {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.total = state.total.saturating_sub(1);
        // Exhaustive match, no wildcard arm: a bucket added later fails to compile here
        // instead of silently skipping a decrement.
        match self.bucket {
            PermitBucket::RootGlobal => {}
            PermitBucket::RootInvoker(invoker) => {
                release_counted(&mut state.root_per_invoker, invoker);
            }
            PermitBucket::Unprivileged(key) => {
                state.unprivileged = state.unprivileged.saturating_sub(1);
                release_counted(&mut state.per_uid, key);
            }
            PermitBucket::AuthReserve(key) => {
                state.unprivileged = state.unprivileged.saturating_sub(1);
                release_counted(&mut state.reserved_per_uid, key);
            }
        }
    }
}
