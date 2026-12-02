//! Face authentication suspended after a camera change at runtime (security review
//! 2026-11-10 batch 14, GitHub #491; CAMV-01 #502, G302-01 #538; attack chain CH-LOCAL-04).
//!
//! The capture supervisor counts every device change after it accepted a node
//! ([`CameraManager::identity_changes`]): a re-resolution to another path, or another device
//! answering the same path. A hostile USB camera swapped in at a locked machine shows up that
//! way (unless it clones the strings of the real camera and takes its port: documented
//! residual). When the counter increases, face authentication (PAM) and presence unlock are
//! suspended for every account until that account's next unlock or login that did not use the
//! face, which logind reports: a session seen locked after the change and then unlocked, or a
//! new session (a login). While face authentication is suspended for that account, the unlock
//! came from the password, another non-face PAM factor, a `soos-remote` passkey unlock or root.
//!
//! [`CameraTrust`] is pure and clockless (no I/O under its lock); [`rearm_tick`] and
//! [`run_rearm_monitor`] read logind only while a suspension is active.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soos_camera_v4l::CameraManager;
use tokio::sync::watch;
use tracing::{info, warn};

use crate::presence::logind::{LogindSessionState, PresenceLogind, PresenceLogindError, SessionId};
use crate::presence::{reconnect_backoff, DBUS_CALL_TIMEOUT_MS, DBUS_CONNECT_TIMEOUT_MS};

/// Session ids kept in the baseline and in the locked-seen set (each); more resets both.
pub const MAX_CAMERA_TRUST_SESSIONS: usize = 64;

/// Re-armed UIDs kept per suspension; a UID past the bound stays suspended.
pub const MAX_CAMERA_TRUST_UIDS: usize = 64;

/// Period of the re-arm monitor (one camera counter read, and one logind snapshot while
/// suspended).
pub const CAMERA_TRUST_POLL_INTERVAL_MS: u64 = 1000;

#[derive(Debug, Default)]
struct TrustState {
    /// Highest camera counter seen; above 0 means a change happened.
    seen_changes: u64,
    /// Ids of every session of the first snapshot after the last change.
    baseline: Option<BTreeSet<SessionId>>,
    /// Ids of sessions seen locked since the last change (bound or not).
    locked_seen: BTreeSet<SessionId>,
    /// Accounts re-armed since the last change.
    rearmed: BTreeSet<u32>,
}

impl TrustState {
    fn sync(&mut self, identity_changes: u64) -> bool {
        if identity_changes <= self.seen_changes {
            return false;
        }
        self.seen_changes = identity_changes;
        self.baseline = None;
        self.locked_seen.clear();
        self.rearmed.clear();
        true
    }

    fn suspended(&self) -> bool {
        self.seen_changes > 0
    }
}

/// Per-account trust of the camera after a device change (see the module documentation).
#[derive(Debug, Default)]
pub struct CameraTrust {
    state: Mutex<TrustState>,
}

impl CameraTrust {
    /// A trust that has seen no camera change.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, TrustState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Folds the camera counter in. Returns `true` exactly when a new suspension starts (the
    /// counter is above the last value seen): every re-armed account, the baseline and the
    /// locked-seen sessions are cleared. A lower or equal value changes nothing (never re-arms).
    pub fn sync(&self, identity_changes: u64) -> bool {
        self.lock().sync(identity_changes)
    }

    /// Whether a camera change was seen (face authentication is suspended for every account
    /// not re-armed since).
    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.lock().suspended()
    }

    /// Folds `identity_changes` in, then: `true` when no camera change was seen, or `uid` was
    /// re-armed since the last change.
    pub fn face_allowed(&self, uid: u32, identity_changes: u64) -> bool {
        let mut state = self.lock();
        state.sync(identity_changes);
        !state.suspended() || state.rearmed.contains(&uid)
    }

    /// Folds one logind snapshot in while suspended (ignored otherwise) and returns the
    /// accounts re-armed by it.
    ///
    /// The first snapshot after a change is the baseline (every session id; no re-arm). Every
    /// snapshot records the ids of locked sessions, bound or not (an inactive session of fast
    /// user switching is locked but not bound). A session re-arms its owner when it is a bound
    /// local seat session (`check_local_seat_session_of`), unlocked, and was seen locked since
    /// the change or is absent from the baseline (a login after the change). A set over
    /// [`MAX_CAMERA_TRUST_SESSIONS`] resets the baseline and the locked-seen ids (the account
    /// stays suspended longer); an account over [`MAX_CAMERA_TRUST_UIDS`] is not recorded.
    pub fn observe_sessions(&self, snapshot: &[LogindSessionState]) -> Vec<u32> {
        let mut state = self.lock();
        if !state.suspended() {
            return Vec::new();
        }
        let mut rearmed = Vec::new();
        let Some(baseline) = state.baseline.take() else {
            let ids: BTreeSet<SessionId> = snapshot.iter().map(|s| s.id.clone()).collect();
            if ids.len() <= MAX_CAMERA_TRUST_SESSIONS {
                state.baseline = Some(ids);
                record_locked(&mut state, snapshot);
            }
            return rearmed;
        };
        for session in snapshot {
            let Some(uid) = session.record.uid else {
                continue;
            };
            let transition =
                state.locked_seen.contains(&session.id) || !baseline.contains(&session.id);
            if !session.locked
                && transition
                && session.record.check_local_seat_session_of(uid).is_ok()
                && !state.rearmed.contains(&uid)
                && state.rearmed.len() < MAX_CAMERA_TRUST_UIDS
            {
                state.rearmed.insert(uid);
                rearmed.push(uid);
            }
        }
        state.baseline = Some(baseline);
        record_locked(&mut state, snapshot);
        rearmed
    }
}

/// Adds the locked sessions of `snapshot` to the locked-seen set; an overflow resets the
/// baseline and the set (fail closed).
fn record_locked(state: &mut TrustState, snapshot: &[LogindSessionState]) {
    for session in snapshot.iter().filter(|s| s.locked) {
        state.locked_seen.insert(session.id.clone());
    }
    if state.locked_seen.len() > MAX_CAMERA_TRUST_SESSIONS {
        state.locked_seen.clear();
        state.baseline = None;
    }
}

/// Result of one [`rearm_tick`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RearmTick {
    /// No camera change seen; logind was not queried.
    Trusted,
    /// Suspended; the accounts re-armed by this tick's snapshot.
    Suspended {
        /// Newly re-armed UIDs.
        rearmed: Vec<u32>,
    },
    /// Suspended, and logind could not be queried (nothing re-armed).
    LogindUnavailable,
}

/// One step of the re-arm monitor: folds the camera counter in (one `warn` line when a
/// suspension starts) and, while suspended, takes one bounded logind snapshot
/// (`connect` within `DBUS_CONNECT_TIMEOUT_MS`, `seat_sessions` within `DBUS_CALL_TIMEOUT_MS`)
/// and re-arms the accounts it shows unlocked after the change (one `info` line each).
pub async fn rearm_tick<L: PresenceLogind>(
    logind: &L,
    trust: &CameraTrust,
    camera: &dyn CameraManager,
) -> RearmTick {
    if trust.sync(camera.identity_changes()) {
        warn_suspended();
    }
    if !trust.is_suspended() {
        return RearmTick::Trusted;
    }
    let connected = tokio::time::timeout(
        Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
        logind.connect(),
    )
    .await
    .unwrap_or(Err(PresenceLogindError::Timeout));
    if connected.is_err() {
        return RearmTick::LogindUnavailable;
    }
    let snapshot = tokio::time::timeout(
        Duration::from_millis(DBUS_CALL_TIMEOUT_MS),
        logind.seat_sessions(),
    )
    .await
    .unwrap_or(Err(PresenceLogindError::Timeout));
    let Ok(snapshot) = snapshot else {
        return RearmTick::LogindUnavailable;
    };
    let rearmed = trust.observe_sessions(&snapshot);
    for uid in &rearmed {
        info!(
            uid,
            "Unlock or login without the face observed after the camera change; face \
             authentication re-armed for this account"
        );
    }
    RearmTick::Suspended { rearmed }
}

/// The `warn` line of a new suspension (also used by the dispatcher and the presence worker).
pub fn warn_suspended() {
    warn!(
        "The camera changed at runtime (another device or another node after a device loss); \
         face authentication and presence unlock are suspended for every account until its \
         next password unlock or login"
    );
}

/// Runs [`rearm_tick`] every [`CAMERA_TRUST_POLL_INTERVAL_MS`] (plus the logind reconnect
/// backoff after failures) until `shutdown` turns `true`.
pub async fn run_rearm_monitor<L: PresenceLogind>(
    logind: L,
    trust: Arc<CameraTrust>,
    camera: Arc<dyn CameraManager>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut failures: u32 = 0;
    loop {
        if *shutdown.borrow() {
            break;
        }
        match rearm_tick(&logind, &trust, camera.as_ref()).await {
            RearmTick::LogindUnavailable => failures = failures.saturating_add(1),
            RearmTick::Trusted | RearmTick::Suspended { .. } => failures = 0,
        }
        let pause = Duration::from_millis(CAMERA_TRUST_POLL_INTERVAL_MS)
            .saturating_add(reconnect_backoff(failures));
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            changed = shutdown.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }
}
