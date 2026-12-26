//! The absence watch step of the presence worker: the maximum security mode (GitHub #811, ADR
//! 2026-12-12 "Presence Absence Lock (Maximum Security Mode)").
//!
//! Reached only with `[presence] absence_lock = "on"`, from the tick that would otherwise end
//! with `NoLockedSession`. It samples the camera for the owner of the unlocked seat session and,
//! once the owner has not been seen for the delay, asks logind to lock that owner's unlocked
//! seat sessions once, through `PresenceLogind::request_lock` (the dedicated lock call of the
//! logind client). This step authenticates nothing: it records no rate-limit attempt and no
//! face back-off veto, publishes nothing to the lock screen, and has no path that releases a
//! lock. Logs carry the UID, an enum cause and counts only.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use tracing::{debug, info, warn};

use super::{bounded, InFlight, PresenceTick, PresenceWorker, SkipReason};
use crate::consensus::MAX_CAMERA_WAKE_WAIT_MS;
use crate::consensus::{run_face_consensus, wake_camera, ConsensusContext, ConsensusRun};
use crate::inference::{InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS};
use crate::pipeline::{classify_template, TemplateModelBinding, DECISION_BUDGET_MS};
use crate::presence::account::{AccountGuard, UserName};
use crate::presence::config::PRESENCE_MIN_FACE_RATIO_OFF;
use crate::presence::display::DisplayProbe;
use crate::presence::logind::{LogindSessionState, PresenceLogind, SessionId};
use crate::presence::{presence_settle_window, PRESENCE_WAKE_SETTLE_MS};
use soos_policy::ConsensusDecision;
use soos_presence_core::absence_lock::{
    MissCause, WatchDecision, WatchSample, ABSENCE_LOCK_ACTION_TIMEOUT_MS,
};

/// Longest wait for the camera refusal check, which opens every camera of the machine once.
const CAMERA_REFUSAL_CHECK_TIMEOUT_MS: u64 = 1000;

/// Result of one absence watch sample (GitHub #811).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbsenceOutcome {
    /// The consensus matched the owner.
    Seen,
    /// The owner was not seen; no lock now (within the delay, or already locked once for this
    /// absence).
    Missed(MissCause),
    /// The delay passed without the owner: `sessions` unlocked seat sessions of the owner were
    /// asked to lock.
    Locked {
        /// The last miss.
        cause: MissCause,
        /// Sessions asked to lock (0 when every one was already locked or gone).
        sessions: usize,
    },
    /// The lock decision could not be carried out (logind refused, failed or timed out). It is
    /// not retried for this absence.
    LockFailed(MissCause),
}

/// The owner and the unlocked seat sessions the watch follows.
struct WatchTarget {
    uid: u32,
    /// Sorted, non-empty; the first one keys the followed period.
    sessions: Vec<SessionId>,
    user_name: Option<UserName>,
}

/// The unlocked, bound (`check_local_seat_session_of`) seat sessions of the snapshot: `Ok(None)`
/// without any, `Err(AmbiguousCandidates)` when they belong to more than one UID (the camera
/// cannot tell whose absence it sees; no watch).
fn watch_target(snapshot: &[LogindSessionState]) -> Result<Option<WatchTarget>, SkipReason> {
    let mut target: Option<WatchTarget> = None;
    for state in snapshot {
        let Some(uid) = state.record.uid else {
            continue;
        };
        if state.locked || state.record.check_local_seat_session_of(uid).is_err() {
            continue;
        }
        match target.as_mut() {
            None => {
                target = Some(WatchTarget {
                    uid,
                    sessions: vec![state.id.clone()],
                    user_name: state.user_name.clone(),
                });
            }
            Some(existing) if existing.uid == uid => existing.sessions.push(state.id.clone()),
            Some(_) => return Err(SkipReason::AmbiguousCandidates),
        }
    }
    if let Some(found) = target.as_mut() {
        found.sessions.sort();
    }
    Ok(target)
}

impl<L: PresenceLogind, D: DisplayProbe, A: AccountGuard> PresenceWorker<L, D, A> {
    /// The absence watch step (GitHub #811). Returns `Skipped` when no sample runs.
    pub(super) async fn absence_watch(&mut self, snapshot: &[LogindSessionState]) -> PresenceTick {
        let target = match watch_target(snapshot) {
            Ok(Some(target)) => target,
            Ok(None) => return self.skip(SkipReason::NoLockedSession),
            Err(reason) => return self.skip(reason),
        };
        let Ok(now_ns) = (self.clock_fn)() else {
            return self.skip(SkipReason::ClockUnavailable);
        };
        let interval = self.config.scan_interval;
        let Some(watch) = self.absence.as_mut() else {
            return self.skip(SkipReason::NoLockedSession);
        };
        let Some(key) = target.sessions.first() else {
            return self.skip(SkipReason::NoLockedSession);
        };
        let new_period = watch.follow(key, target.uid, now_ns);
        if new_period {
            debug!(
                uid = target.uid,
                "Absence lock: watching the unlocked session"
            );
        }
        self.absence_followed = true;
        if !watch.sample_due(now_ns, interval) {
            return self.skip(SkipReason::NotDue);
        }
        // GitHub #819 PR 3: a new period clears the sonar confirmation; the sonar itself is
        // consulted inside `absence_sample`, after every non-camera check.
        if new_period {
            if let Some(link) = self.sonar.as_mut() {
                link.reset();
            }
        }
        if self.only_camera_is_refused().await {
            // Nothing can see the owner: the delay restarts, the session is not locked.
            if let Some(watch) = self.absence.as_mut() {
                let _ = watch.record(now_ns, WatchSample::Seen);
            }
            return self.skip(SkipReason::NoLockedSession);
        }
        let sample = match self.absence_sample(&target).await {
            Ok(sample) => sample,
            // No sample this tick (PAM priority, shutdown) or no watch (no usable template).
            Err((reason, keep)) => {
                self.absence_followed = keep;
                return self.skip(reason);
            }
        };
        let Ok(at_ns) = (self.clock_fn)() else {
            return self.skip(SkipReason::ClockUnavailable);
        };
        if let Some(link) = self.sonar.as_mut() {
            link.record_camera(self.boot_clock_fn, sample);
        }
        let Some(watch) = self.absence.as_mut() else {
            return self.skip(SkipReason::NoLockedSession);
        };
        let outcome = match watch.record(at_ns, sample) {
            WatchDecision::Keep => match sample {
                WatchSample::Seen => AbsenceOutcome::Seen,
                WatchSample::Missed(cause) => AbsenceOutcome::Missed(cause),
            },
            WatchDecision::Rearmed => {
                info!(
                    uid = target.uid,
                    "Absence lock: the owner is in front of the camera again; the lock is armed"
                );
                AbsenceOutcome::Seen
            }
            WatchDecision::Lock(cause) => self.absence_lock(&target, cause).await,
        };
        self.last_skip = None;
        PresenceTick::Watched(outcome)
    }

    /// Drops the refusal check for good once a camera works
    /// ([`Self::with_camera_refusal_check`]).
    pub(super) fn note_working_camera(&mut self) {
        if self.camera_refused.is_some() && self.pipeline.camera.health().is_operational() {
            self.camera_refused = None;
            if std::mem::take(&mut self.absence_held) {
                info!("Absence lock: a colour camera works; the watch starts");
            }
        }
    }

    /// Whether the watch is held because the machine has no usable colour camera. Bounded, with
    /// one check in flight at most; a late or failed check does not hold it (fail closed).
    async fn only_camera_is_refused(&mut self) -> bool {
        let Some(check) = self.camera_refused.clone() else {
            return false;
        };
        let refused = if self.camera_check_in_flight.swap(true, Ordering::SeqCst) {
            false
        } else {
            let in_flight = InFlight(Arc::clone(&self.camera_check_in_flight));
            let job = tokio::task::spawn_blocking(move || {
                let _in_flight = in_flight;
                check()
            });
            let limit = Duration::from_millis(CAMERA_REFUSAL_CHECK_TIMEOUT_MS);
            matches!(tokio::time::timeout(limit, job).await, Ok(Ok(true)))
        };
        if refused && !self.absence_held {
            warn!(
                "[presence] absence_lock is on but there is no usable colour camera: the session \
                 is NOT locked when you leave, until a colour camera works"
            );
        }
        self.absence_held = refused;
        refused
    }

    /// One camera sample for the owner. `Err((reason, keep_period))` when no sample runs.
    async fn absence_sample(
        &mut self,
        target: &WatchTarget,
    ) -> Result<WatchSample, (SkipReason, bool)> {
        let uid = target.uid;
        // The per-user presence opt-in (GitHub #516) also covers the watch: a user who has not
        // opted in is never sampled (checked before the template is read or decrypted).
        if !self.pipeline.biometric_store.presence_enabled(uid) {
            return Err((SkipReason::PresenceNotEnabled, false));
        }
        // The owner's template; without a usable one there is nothing to match, so no watch
        // (a store error is a failed sample: fail closed).
        let template = match self.pipeline.biometric_store.get(uid) {
            Ok(Some(template)) => template,
            Ok(None) => return Err((SkipReason::NotEnrolled, false)),
            Err(_) => return Ok(WatchSample::Missed(MissCause::Error)),
        };
        if let Some(expected) = self.expected_model.as_deref() {
            let binding = classify_template(
                expected,
                self.pipeline.vision.embedding_dimension(),
                &template.model_id,
                template.embedding.len(),
            );
            if binding == TemplateModelBinding::Foreign {
                return Err((SkipReason::ForeignTemplate, false));
            }
        }
        if let Some(recorded) = template.account.as_deref() {
            if target.user_name.as_ref().map(UserName::as_str) != Some(recorded) {
                return Err((SkipReason::AccountRefused, false));
            }
        }
        // A closed lid: the camera faces the keyboard and is not woken; it counts as absence.
        // An error or a timeout does not (same rule as the scan gate).
        if bounded(self.logind.lid_closed()).await == Ok(true) {
            return Ok(WatchSample::Missed(MissCause::LidClosed));
        }
        // PAM priority: no sample, the period is kept (the delay keeps running).
        if self.inference.interactive_demand() > 0 {
            return Err((SkipReason::InteractiveDemand, true));
        }
        if self.stop_requested() {
            return Err((SkipReason::ShuttingDown, true));
        }
        // Captures of a camera that changed are not trusted (GitHub #491).
        let camera_epoch = self.pipeline.camera.identity_changes();
        if self.camera_trust.sync(camera_epoch) {
            crate::camera_trust::warn_suspended();
        }
        if !self.camera_trust.face_allowed(uid, camera_epoch) {
            return Ok(WatchSample::Missed(MissCause::CameraUntrusted));
        }
        // GitHub #819 PR 3: the experimental sonar may only replace the camera capture itself,
        // after every check above (opt-in, template, account, closed lid, PAM priority, camera
        // trust) ran as without it. Nothing is recorded in the watch; the period is kept.
        if let Some(link) = self.sonar.as_mut() {
            if !link.camera_needed(self.boot_clock_fn, uid) {
                return Err((SkipReason::SonarCameraOff, true));
            }
        }
        let woke = !self.pipeline.camera.is_ready();
        self.pipeline.camera.notify_activity();
        if !wake_camera(
            &self.pipeline.camera,
            Duration::from_millis(MAX_CAMERA_WAKE_WAIT_MS),
        )
        .await
        {
            return Ok(WatchSample::Missed(MissCause::CameraUnavailable));
        }
        let thresholds = *self.pipeline.policy.read().await.thresholds();
        let Ok(start_ns) = (self.clock_fn)() else {
            return Ok(WatchSample::Missed(MissCause::Error));
        };
        let settle = presence_settle_window(
            woke,
            start_ns,
            self.pipeline.camera.stream_started_mono_ns(),
            PRESENCE_WAKE_SETTLE_MS,
        );
        let deadline = RequestDeadline::compute(
            settle.not_before_ns.max(start_ns),
            0,
            std::time::Instant::now(),
            Duration::from_millis(
                DECISION_BUDGET_MS
                    .saturating_add(RESPONSE_WRITE_MARGIN_MS)
                    .saturating_add(settle.wait_ms),
            ),
        )
        .with_not_before(settle.not_before_ns);
        let ctx = ConsensusContext {
            camera: &self.pipeline.camera,
            vision: &self.pipeline.vision,
            inference: &self.inference,
            thresholds,
            clock: self.clock_fn,
            boot_clock: self.boot_clock_fn,
            priority: InferencePriority::Background,
            uid,
            // The owner's face anywhere in the frame counts as present: the distance gate
            // guards unlocking, and a far owner is still in the frame.
            min_face_ratio: PRESENCE_MIN_FACE_RATIO_OFF,
        };
        let run = run_face_consensus(&ctx, template.embedding.as_slice(), deadline).await;
        drop(template);
        let sample = match run {
            ConsensusRun::Preempted => return Err((SkipReason::InteractiveDemand, true)),
            ConsensusRun::Aborted { .. } => WatchSample::Missed(MissCause::Error),
            ConsensusRun::Decided {
                decision: ConsensusDecision::Allow,
                ..
            } => WatchSample::Seen,
            ConsensusRun::Decided {
                decision: ConsensusDecision::SpoofVetoed,
                ..
            } => WatchSample::Missed(MissCause::PresentationAttack),
            ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(_),
                ..
            } => WatchSample::Missed(MissCause::Absent),
        };
        if self.pipeline.camera.identity_changes() != camera_epoch {
            return Ok(WatchSample::Missed(MissCause::CameraUntrusted));
        }
        Ok(sample)
    }

    /// Asks logind to lock every target session that a fresh re-check still shows unlocked and
    /// owned by the owner, the whole action bounded by `ABSENCE_LOCK_ACTION_TIMEOUT_MS`. Never
    /// retried for this absence.
    async fn absence_lock(&mut self, target: &WatchTarget, cause: MissCause) -> AbsenceOutcome {
        let uid = target.uid;
        let action = async {
            let mut asked = 0_usize;
            let mut failed = 0_usize;
            for id in &target.sessions {
                match bounded(self.logind.session_state(id)).await {
                    Ok(Some(fresh))
                        if fresh.id == *id && !fresh.locked && fresh.record.uid == Some(uid) => {}
                    // Gone, already locked (for example by the walk-away lock) or another
                    // owner: nothing to lock.
                    Ok(_) => continue,
                    Err(_) => {
                        failed = failed.saturating_add(1);
                        continue;
                    }
                }
                match bounded(self.logind.request_lock(id)).await {
                    Ok(()) => asked = asked.saturating_add(1),
                    Err(_) => failed = failed.saturating_add(1),
                }
            }
            (asked, failed)
        };
        let result = tokio::time::timeout(
            Duration::from_millis(ABSENCE_LOCK_ACTION_TIMEOUT_MS),
            action,
        )
        .await;
        match result {
            Ok((0, 0)) => {
                info!(
                    uid,
                    cause = cause.as_str(),
                    "Absence lock: the owner was not seen for the configured delay; every seat \
                     session of the owner was already locked or gone, nothing to lock"
                );
                AbsenceOutcome::Locked { cause, sessions: 0 }
            }
            Ok((asked, 0)) => {
                warn!(
                    uid,
                    cause = cause.as_str(),
                    sessions = asked,
                    "Absence lock: the owner was not seen in front of the camera for the \
                     configured delay; the owner's unlocked seat sessions were asked to lock"
                );
                AbsenceOutcome::Locked {
                    cause,
                    sessions: asked,
                }
            }
            Ok((asked, failed)) if asked > 0 => {
                warn!(
                    uid,
                    cause = cause.as_str(),
                    sessions = asked,
                    failed,
                    "Absence lock: the owner was not seen for the configured delay; some of the \
                     owner's seat sessions were asked to lock, logind failed for the others; not \
                     retried until the owner is seen again"
                );
                AbsenceOutcome::Locked {
                    cause,
                    sessions: asked,
                }
            }
            Ok(_) | Err(_) => {
                warn!(
                    uid,
                    cause = cause.as_str(),
                    "Absence lock: logind did not lock the owner's session; not retried until \
                     the owner is seen again"
                );
                AbsenceOutcome::LockFailed(cause)
            }
        }
    }
}
