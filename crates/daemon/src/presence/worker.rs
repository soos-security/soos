//! Presence worker: one tick = one decision (GitHub #323, spec §2.6 tick algorithm).
//!
//! Every step that fails ends the tick without an unlock. `UnlockSession` is reached only
//! from a consensus `Allow` followed by a fresh logind re-check of the candidate session, a
//! fresh account check and a kill-switch re-check, within `MAX_ALLOW_TO_UNLOCK_MS`.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::watch;
use tracing::{debug, info, warn};

use super::account::{AccountGuard, AccountRefusal, AccountState, UserName};
use super::config::{PresenceConfig, DEFAULT_PRESENCE_MIN_FACE_RATIO};
use super::display::{DisplayProbe, DisplayState};
use super::logind::{LogindSessionState, PresenceLogind, PresenceLogindError, SessionId};
use super::period::{Outcome as PeriodOutcome, PeriodLedger, Summary as PeriodSummary};
use super::switch::PresenceSwitch;
use super::tracker::{select_candidate, LockEntry, LockTracker};
use super::{
    presence_settle_window, reconnect_backoff, ABSENCE_ARM_CAPTURES, ACCOUNT_CHECK_TIMEOUT_MS,
    DBUS_CALL_TIMEOUT_MS, DBUS_CONNECT_TIMEOUT_MS, LOCK_POLL_INTERVAL_MS, MAX_ALLOW_TO_UNLOCK_MS,
    MAX_PRESENCE_SEAT_SESSIONS, PRESENCE_RESERVED_ATTEMPTS, PRESENCE_WAKE_SETTLE_MS,
};
use crate::backoff_store::FaceBackoffStore;
use crate::camera_trust::CameraTrust;
use crate::consensus::{
    observe_faces, run_face_consensus, run_face_consensus_gated, wake_camera, ConsensusContext,
    ConsensusRun, GatedConsensusRun, MAX_CAMERA_WAKE_WAIT_MS,
};
use crate::dead_man::DeadManRule;
use crate::error::DaemonError;
use crate::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use crate::intent_burst::{
    run_intent_burst, IntentBurstContext, IntentBurstEnd, INTENT_BURST_BUDGET_MS,
};
use crate::lock_state::{
    FaceMarker, LockStateBoard, ScanEnd, NOT_RECOGNIZED_REVEAL_FLOOR_MS, REVEAL_FLOOR_NS,
};
use crate::pipeline::{
    classify_template, current_monotonic_nanos, current_monotonic_nanos_from_clock,
    current_unix_nanos, PipelineComponents, TemplateModelBinding, DECISION_BUDGET_MS,
};
use crate::proximity::ProximityGate;
use crate::unlock_grants::UnlockGrants;
use soos_biometric_store::BiometricTemplate;
use soos_inference_ort::EyeStateEstimator;
use soos_intent::{IntentGesture, IntentOutcome, RejectReason};
use soos_policy::{
    AttentionConfig, AttentionRefusal, BackoffDecision, ConsensusDecision, FaceBackoffConfig,
};
use soos_protocol::types::{ReasonClass, UnlockMethod};
use soos_proximity::GatePath;

pub use soos_presence_core::skip_reason::SkipReason;

mod absence_lock;
mod sonar;

pub use absence_lock::AbsenceOutcome;

/// Result of a scan that started (an attempt was recorded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanOutcome {
    /// `UnlockSession` succeeded.
    Unlocked {
        /// Unlocked session.
        session: SessionId,
        /// Its owner.
        uid: u32,
    },
    /// The consensus did not reach `Allow`.
    NoMatch,
    /// A capture was classified as a presentation attack.
    SpoofVetoed,
    /// A PAM request appeared during the scan.
    Preempted,
    /// The camera did not become ready.
    CameraUnavailable,
    /// The consensus aborted (clock, inference job or vision failure).
    Aborted(ReasonClass),
    /// The re-check refused (gone, unlocked, unbound, other UID or name, other ID, error).
    SessionChanged,
    /// More than `MAX_ALLOW_TO_UNLOCK_MS` passed since the `Allow` (or the clock failed).
    AllowExpired,
    /// `UnlockSession` failed or timed out.
    UnlockFailed,
    /// The fresh account check after the `Allow` refused.
    AccountRefused(AccountRefusal),
    /// The kill switch was engaged between the start of the tick and the unlock call.
    KillSwitchEngaged,
    /// The daemon started stopping during the scan; nothing is unlocked.
    ShuttingDown,
    /// logind reported the lid closed at the re-check after the `Allow`.
    LidClosed,
    /// The consensus reached `Allow` but this lock period has not yet seen the room empty in
    /// usable light (the "absence seen" arm, GitHub #516): nothing is unlocked.
    AwaitingAbsence,
    /// The camera changed during the scan (GitHub #491); nothing is unlocked.
    CameraChanged,
    /// The consensus allowed but the double-blink intent burst did not confirm (expired, or
    /// rejected for a frame that did not match the owner, a bad eye score or a frame gap;
    /// GitHub #680): nothing is unlocked. A PAD failure during the burst is `SpoofVetoed`.
    IntentNotConfirmed,
    /// The proximity gate refused at the re-check before `UnlockSession` (GitHub #683): the
    /// owner's paired phone left during the scan; nothing is unlocked.
    ProximityRefused,
    /// The security key mode requires the key (GitHub #817): refused at the last check before
    /// `UnlockSession`; nothing is unlocked.
    KeyModeRefused,
}

/// Result of one tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceTick {
    /// No scan.
    Skipped(SkipReason),
    /// A scan started.
    Scanned(ScanOutcome),
    /// An absence watch sample of the maximum security mode ran while the owner's session was
    /// unlocked (GitHub #811); it can only lock.
    Watched(AbsenceOutcome),
}

/// The one candidate of a tick (template held only until the consensus returns).
struct Candidate {
    id: SessionId,
    entry: LockEntry,
    user_name: UserName,
    template: BiometricTemplate,
}

/// Releases an "in flight" flag when its blocking check ends.
struct InFlight(Arc<AtomicBool>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Logs one lock-period summary: counts only, never a frame, embedding, score or user name
/// (GitHub #515). A period with a presentation-attack veto is a warning, otherwise `info`.
fn log_period_summary(summary: &PeriodSummary) {
    let PeriodSummary {
        uid,
        spoof_vetoes,
        no_matches,
        capped,
        ended,
    } = *summary;
    if spoof_vetoes > 0 {
        warn!(
            uid,
            spoof_vetoes,
            no_matches,
            capped,
            ended,
            "Presence lock period summary; the password is required once the cap is reached"
        );
    } else {
        info!(
            uid,
            spoof_vetoes, no_matches, capped, ended, "Presence lock period summary"
        );
    }
}

/// Converts milliseconds to nanoseconds, saturating.
const fn ms_to_ns(ms: u64) -> u64 {
    ms.saturating_mul(1_000_000)
}

/// `CLOCK_BOOTTIME` in nanoseconds: unlike `CLOCK_MONOTONIC` it keeps counting during
/// system suspend, so a suspend between the `Allow` and the unlock expires the `Allow`.
fn boot_nanos() -> Result<u64, DaemonError> {
    current_monotonic_nanos_from_clock(nix::time::ClockId::CLOCK_BOOTTIME)
}

/// Runs `future` under the logind call bound.
async fn bounded<T>(
    future: impl Future<Output = Result<T, PresenceLogindError>>,
) -> Result<T, PresenceLogindError> {
    match tokio::time::timeout(Duration::from_millis(DBUS_CALL_TIMEOUT_MS), future).await {
        Ok(result) => result,
        Err(_) => Err(PresenceLogindError::Timeout),
    }
}

/// Whether the machine has cameras but no usable colour one. Bounded, blocking device reads.
pub type CameraRefusedCheck = Arc<dyn Fn() -> bool + Send + Sync>;

/// The presence auto-unlock worker.
pub struct PresenceWorker<L: PresenceLogind, D: DisplayProbe, A: AccountGuard> {
    config: PresenceConfig,
    logind: L,
    display: D,
    switch: PresenceSwitch,
    account_guard: Arc<A>,
    account_check_in_flight: Arc<AtomicBool>,
    pipeline: PipelineComponents,
    inference: InferenceGate,
    expected_model: Option<String>,
    clock_fn: fn() -> Result<u64, DaemonError>,
    boot_clock_fn: fn() -> Result<u64, DaemonError>,
    tracker: LockTracker,
    consecutive_failures: u32,
    backoff_until: Option<Instant>,
    last_skip: Option<SkipReason>,
    gate_open: bool,
    logind_down: bool,
    last_spoof_warning: Option<(SessionId, u64)>,
    shutdown: Option<watch::Receiver<bool>>,
    /// Lock-screen state snapshot the scans publish into (GitHub #380).
    lock_state: LockStateBoard,
    /// Start (attempt stamp) of the last scan, anchoring the post-scan hold (GitHub #380).
    last_scan_started_ns: Option<u64>,
    /// Face authentication suspended after a camera change (GitHub #491).
    camera_trust: Arc<CameraTrust>,
    /// CLOCK_REALTIME clock of the escalating face back-off (GitHub #507); production reads
    /// `CLOCK_REALTIME`, a test hook may inject another.
    unix_clock_fn: fn() -> Result<u64, DaemonError>,
    /// Escalating per-UID presentation-attack back-off, shared with the dispatcher
    /// (GitHub #507, #515).
    face_backoff: Arc<FaceBackoffStore>,
    /// The "absence seen" arm (GitHub #516): `None` = disabled (the pre-#516 behaviour, the
    /// zero-configuration default of this struct); `Some(set)` = enabled, holding the lock
    /// periods `(session, epoch)` that have seen the room empty in usable light. Pruned to
    /// the tracked lock periods on every tick, so it is bounded by
    /// `MAX_TRACKED_LOCKED_SESSIONS`.
    absence_armed: Option<BTreeSet<(SessionId, u64)>>,
    /// Counts of non-unlocking scans per lock period: the cap and the summary (GitHub #515).
    periods: PeriodLedger,
    /// Opt-in dead-man rule of lost mode (PPHY-02 / GitHub #570, batch 9 / #486), shared with
    /// the dispatcher: evaluated with both kill-switch checks, a presence unlock restarts its
    /// countdown. `None` (the default) disables it.
    dead_man: Option<Arc<DeadManRule>>,
    /// Where an arrival unlock is noted (GitHub #921), information only.
    unlock_grants: UnlockGrants,
    /// Presence face distance gate (`[presence] min_face_ratio`, GitHub #685).
    min_face_ratio: f32,
    /// Lock period `(session, epoch)` whose "face too far" refusal was last logged, so the
    /// value-free line is written at most once per lock period (GitHub #685).
    last_too_far_notice: Option<(SessionId, u64)>,
    /// Presence attention gate (GitHub #686): `None` = off (the default).
    attention: Option<AttentionConfig>,
    /// Last attention refusal logged, per lock period: a refusal is logged once per lock
    /// period and refusal kind (only the enum, never a pose).
    last_attention_refusal: Option<(SessionId, u64, AttentionRefusal)>,
    /// Presence intent gesture (GitHub #680, `[presence] presence_intent`): `None` = off (the
    /// default, presence unchanged).
    intent: Option<IntentGesture>,
    /// Eye-state backend of the intent burst; with a gesture and no backend every scan fails
    /// closed (`Aborted(ModelUnavailable)`).
    eye_state: Option<Arc<dyn EyeStateEstimator>>,
    /// Last intent outcome logged, per lock period: logged once per lock period and outcome
    /// (only the enum, never an eye value).
    last_intent_notice: Option<(SessionId, u64, IntentOutcome)>,
    /// Proximity gate (GitHub #683, `[proximity] gate`): `None` (the default) never gates.
    proximity: Option<ProximityGate>,
    /// Absence watch of the maximum security mode (GitHub #811, `[presence] absence_lock`):
    /// `None` (the default) never samples an unlocked session.
    absence: Option<soos_presence_core::absence_lock::AbsenceWatch>,
    /// Whether the only camera of the machine is refused, asked until a camera has worked once
    /// ([`Self::with_camera_refusal_check`]); `None` afterwards.
    camera_refused: Option<CameraRefusedCheck>,
    /// Set while a `camera_refused` check runs on the blocking pool.
    camera_check_in_flight: Arc<AtomicBool>,
    /// The absence watch is held because of it (logged once).
    absence_held: bool,
    /// Experimental sonar of the absence watch (GitHub #819 PR 3, `[presence] sonar_enabled`):
    /// `None` (the default) leaves the absence watch camera-only.
    sonar: Option<sonar::SonarLink>,
    /// Whether the security key mode lets presence unlock (GitHub #817; decided in `main.rs` by
    /// the key crate's `KeyMode::allows_presence_unlock`): `true` (the default, mode `off`)
    /// changes nothing.
    key_mode_allows_presence: bool,
    /// The mode's configuration name, for the one log line (an enum name only).
    key_mode_name: &'static str,
    /// Whether the key-mode refusal was already logged (once per worker).
    key_mode_noticed: bool,
    /// Set by the absence watch step of the current tick; a tick that does not reach it
    /// forgets the followed period.
    absence_followed: bool,
}

impl<L: PresenceLogind, D: DisplayProbe, A: AccountGuard> std::fmt::Debug
    for PresenceWorker<L, D, A>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresenceWorker")
            .field("config", &self.config)
            .field("tracker", &self.tracker)
            .field("consecutive_failures", &self.consecutive_failures)
            .finish_non_exhaustive()
    }
}

impl<L: PresenceLogind, D: DisplayProbe, A: AccountGuard> PresenceWorker<L, D, A> {
    /// Builds a worker; the production clock is `CLOCK_MONOTONIC`, the clock of the shared
    /// rate limiter.
    #[must_use]
    pub fn new(
        config: PresenceConfig,
        logind: L,
        display: D,
        switch: PresenceSwitch,
        account_guard: A,
        pipeline: PipelineComponents,
        inference: InferenceGate,
    ) -> Self {
        Self {
            config,
            logind,
            display,
            switch,
            account_guard: Arc::new(account_guard),
            account_check_in_flight: Arc::new(AtomicBool::new(false)),
            pipeline,
            inference,
            expected_model: None,
            clock_fn: current_monotonic_nanos,
            boot_clock_fn: boot_nanos,
            tracker: LockTracker::default(),
            consecutive_failures: 0,
            backoff_until: None,
            last_skip: None,
            gate_open: true,
            logind_down: false,
            last_spoof_warning: None,
            shutdown: None,
            lock_state: LockStateBoard::new(),
            last_scan_started_ns: None,
            camera_trust: Arc::new(CameraTrust::new()),
            unix_clock_fn: current_unix_nanos,
            // Zero-configuration default: never touches disk (GitHub #507). `main.rs`
            // overrides it with a real, persisted store through
            // `with_face_backoff_store`/`crate::pipeline::build_face_backoff_store`.
            face_backoff: Arc::new(FaceBackoffStore::new_in_memory(FaceBackoffConfig::default())),
            absence_armed: None,
            periods: PeriodLedger::default(),
            dead_man: None,
            unlock_grants: UnlockGrants::default(),
            min_face_ratio: DEFAULT_PRESENCE_MIN_FACE_RATIO,
            last_too_far_notice: None,
            attention: None,
            last_attention_refusal: None,
            intent: None,
            eye_state: None,
            last_intent_notice: None,
            proximity: None,
            absence: None,
            camera_refused: None,
            camera_check_in_flight: Arc::new(AtomicBool::new(false)),
            absence_held: false,
            sonar: None,
            key_mode_allows_presence: true,
            key_mode_name: "off",
            key_mode_noticed: false,
            absence_followed: false,
        }
    }

    /// Sets the presence face distance gate (`[presence] min_face_ratio`, GitHub #685,
    /// validated by `PresenceFaceDistanceConfig::validate`). A scan then refuses, before PAD
    /// and the embedding, a face whose smaller box side divided by the frame width is below
    /// `ratio`; `PRESENCE_MIN_FACE_RATIO_OFF` disables the gate. Without this call the worker
    /// applies [`DEFAULT_PRESENCE_MIN_FACE_RATIO`].
    #[must_use]
    pub fn with_min_face_ratio(mut self, ratio: f32) -> Self {
        self.min_face_ratio = ratio;
        self
    }

    /// The presence face distance gate this worker applies (GitHub #685).
    #[must_use]
    pub const fn min_face_ratio(&self) -> f32 {
        self.min_face_ratio
    }

    /// Requires, when `Some`, that the owner faces the screen for the dwell time before a
    /// presence scan may unlock (GitHub #686, `[presence] attention = "head"`). The consensus
    /// budget and the scan's lock-screen reveal floor grow by the dwell. `None` (the default)
    /// keeps the behaviour of GitHub #323.
    #[must_use]
    pub fn with_attention(mut self, attention: Option<AttentionConfig>) -> Self {
        self.attention = attention;
        self
    }

    /// Extra time of a gated scan over a regular one: the attention dwell, or 0.
    fn attention_extra_ms(&self) -> u64 {
        self.attention.map_or(0, |gate| gate.dwell_ms())
    }

    /// Requires, when `gesture` is `Some`, a deliberate eye gesture after the consensus allows
    /// the owner (GitHub #680, `[presence] presence_intent = "double_blink"`): a bounded burst
    /// read by `eye_state` must confirm it before the unlock re-checks. Without a backend every
    /// scan fails closed. The scan reads `AwaitingIntent` at the locked screen, and its reveal
    /// floor and post-scan hold grow by `INTENT_BURST_BUDGET_MS`. `None` (the default) keeps
    /// the behaviour of GitHub #323.
    #[must_use]
    pub fn with_intent(
        mut self,
        gesture: Option<IntentGesture>,
        eye_state: Option<Arc<dyn EyeStateEstimator>>,
    ) -> Self {
        self.intent = gesture;
        self.eye_state = eye_state;
        self
    }

    /// Extra time of a scan that runs the intent burst: `INTENT_BURST_BUDGET_MS`, or 0.
    fn intent_extra_ms(&self) -> u64 {
        if self.intent.is_some() {
            INTENT_BURST_BUDGET_MS
        } else {
            0
        }
    }

    /// Extra time of this worker's scans over a regular one (attention dwell, intent burst).
    fn scan_extra_ms(&self) -> u64 {
        self.attention_extra_ms()
            .saturating_add(self.intent_extra_ms())
    }

    /// Requires, per lock period, that the camera has seen the room empty in usable light
    /// ([`ABSENCE_ARM_CAPTURES`] consecutive zero-face captures of a bright, structured frame)
    /// before a verified face may unlock the session (security review 2026-11-10, DPRS-02 /
    /// GitHub #516). Darkness, a covered lens or a flat frame never arms it. `main.rs` always
    /// enables it; the zero-configuration default of the struct leaves it off so that
    /// harnesses without lighting-aware frames keep their contract.
    #[must_use]
    pub fn with_absence_arm(mut self) -> Self {
        self.absence_armed = Some(BTreeSet::new());
        self
    }

    /// Refuses templates of another embedding model (same rule as dispatcher Step 8b).
    #[must_use]
    pub fn with_expected_embedding_model(mut self, id: impl Into<String>) -> Self {
        self.expected_model = Some(id.into());
        self
    }

    /// Publishes scan progress into `board` (shared with the dispatcher by `soos-daemon`;
    /// GitHub #380). Without it the worker publishes into a private board.
    #[must_use]
    pub fn with_lock_state_board(mut self, board: LockStateBoard) -> Self {
        self.lock_state = board;
        self
    }

    /// Shares `trust` with the dispatcher and the re-arm monitor (GitHub #491). Without it the
    /// worker keeps a private trust (suspended on a camera change until restart).
    #[must_use]
    pub fn with_camera_trust(mut self, trust: Arc<CameraTrust>) -> Self {
        self.camera_trust = trust;
        self
    }

    /// Replaces the monotonic clock (test hook).
    #[must_use]
    pub fn with_clock_fn(mut self, clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.clock_fn = clock_fn;
        self
    }

    /// Replaces the boot clock (test hook; production reads `CLOCK_BOOTTIME`).
    #[must_use]
    pub fn with_boot_clock_fn(mut self, boot_clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.boot_clock_fn = boot_clock_fn;
        self
    }

    /// Replaces the `CLOCK_REALTIME` clock of the escalating face back-off (test hook;
    /// GitHub #507).
    #[must_use]
    pub fn with_unix_clock_fn(mut self, unix_clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.unix_clock_fn = unix_clock_fn;
        self
    }

    /// Shares `store` (the escalating presentation-attack back-off, GitHub #507, #515) with
    /// the dispatcher. Without it the worker keeps its own, independent store over
    /// `crate::backoff_store::DEFAULT_STATE_DIR`.
    #[must_use]
    pub fn with_face_backoff_store(mut self, store: Arc<FaceBackoffStore>) -> Self {
        self.face_backoff = store;
        self
    }

    /// Shares the opt-in dead-man rule of lost mode with the dispatcher (PPHY-02 / GitHub
    /// #570, batch 9 / #486): an expired window stops presence at the kill-switch checks and
    /// arms the latch; a presence unlock restarts the countdown.
    #[must_use]
    pub fn with_dead_man_rule(mut self, rule: Arc<DeadManRule>) -> Self {
        self.dead_man = Some(rule);
        self
    }

    /// Shares the table of the last yes for each account with the dispatcher (GitHub #921).
    #[must_use]
    pub fn with_unlock_grants(mut self, grants: UnlockGrants) -> Self {
        self.unlock_grants = grants;
        self
    }

    /// Wires the proximity gate (GitHub #683): a tick whose gate refuses is skipped before the
    /// lid check, the attempt and any camera wake ([`SkipReason::ProximityGate`]), and the gate
    /// is asked again right before `UnlockSession` ([`ScanOutcome::ProximityRefused`]).
    #[must_use]
    pub fn with_proximity_gate(mut self, gate: ProximityGate) -> Self {
        self.proximity = Some(gate);
        self
    }

    /// Turns the absence lock of the maximum security mode on when `config` says so (GitHub
    /// #811): while the owner's seat session is unlocked, the tick that would end with
    /// `NoLockedSession` samples the camera instead and locks the owner's unlocked seat sessions
    /// once the owner has not been seen for the delay. Off (the default) leaves every tick
    /// unchanged.
    #[must_use]
    pub fn with_absence_lock(
        mut self,
        config: soos_presence_core::absence_lock::AbsenceLockConfig,
    ) -> Self {
        self.absence = config.watch();
        self
    }

    /// Holds the absence lock while `refused` says that the machine has cameras but no usable
    /// colour one (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"): there,
    /// "camera unavailable" would lock the session again after every unlock. It is asked again at
    /// every due sample, on a blocking thread, because a camera may appear after the start; a
    /// camera that is merely missing, busy or unplugged keeps locking. Once a camera has worked
    /// it is never asked again.
    #[must_use]
    pub fn with_camera_refusal_check(mut self, refused: CameraRefusedCheck) -> Self {
        self.camera_refused = Some(refused);
        self
    }

    /// Lets the experimental sonar keep the camera off on ticks of the absence watch when
    /// `config` says so (GitHub #819 PR 3): the absence watch reads the owner's latest report
    /// from `board` and the camera stays off only on a fresh `Present` within
    /// `sonar_max_unconfirmed_s` of a camera match. Off (the default) leaves every tick
    /// unchanged; it never touches the presence unlock path.
    #[must_use]
    pub fn with_sonar(
        mut self,
        config: soos_presence_core::sonar::SonarConfig,
        board: crate::sonar_report::SonarBoard,
    ) -> Self {
        self.sonar = config
            .scheduler()
            .map(|scheduler| sonar::SonarLink::new(scheduler, board));
        self
    }

    /// Wires the security key mode (GitHub #817, review of PR #864): `allows_presence_unlock`
    /// is `KeyMode::allows_presence_unlock` of the configured mode and `mode_name` its
    /// configuration name. When it is `false` (`key_only`, `key_and_face`) a tick with a locked
    /// session is skipped before the template read, the attempt and any camera wake
    /// ([`SkipReason::KeyModeRequiresKey`]), and it is asked again right before `UnlockSession`
    /// ([`ScanOutcome::KeyModeRefused`]). The lock side (the absence lock of an unlocked
    /// session) is unchanged.
    #[must_use]
    pub fn with_key_mode(mut self, allows_presence_unlock: bool, mode_name: &'static str) -> Self {
        self.key_mode_allows_presence = allows_presence_unlock;
        self.key_mode_name = mode_name;
        self
    }

    /// `true` when the security key mode forbids presence unlock; logs it once (the mode name
    /// only).
    fn key_mode_refuses(&mut self) -> bool {
        if self.key_mode_allows_presence {
            return false;
        }
        if !self.key_mode_noticed {
            self.key_mode_noticed = true;
            info!(
                key_mode = self.key_mode_name,
                "Presence auto-unlock is off while the security key mode requires the key; \
                 sessions unlock with the key (or the password)"
            );
        }
        true
    }

    /// `true` when a wired proximity gate refuses presence unlock now.
    fn proximity_refuses(&self) -> bool {
        self.proximity
            .as_ref()
            .is_some_and(|gate| !gate.check(GatePath::Presence).allows())
    }

    /// The kill switches, the lost-mode latch, or an expired dead-man rule (which arms the
    /// latch). Re-evaluated on every call.
    fn stop_engaged(&self) -> bool {
        self.switch.is_engaged() || self.dead_man.as_ref().is_some_and(|rule| rule.enforce())
    }

    /// Ticks every `LOCK_POLL_INTERVAL_MS` until `shutdown` turns `true`.
    pub async fn run(mut self, mut shutdown: watch::Receiver<bool>) {
        self.shutdown = Some(shutdown.clone());
        loop {
            if *shutdown.borrow() {
                break;
            }
            let tick = self.tick().await;
            if *shutdown.borrow() {
                break;
            }
            let pause = Duration::from_millis(LOCK_POLL_INTERVAL_MS)
                .saturating_add(self.post_scan_hold(&tick));
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }
        }
        debug!("Presence worker stopped");
    }

    /// How long the worker waits, on top of `LOCK_POLL_INTERVAL_MS`, before its next tick
    /// (GitHub #380, candid review of 2026-10-13).
    ///
    /// After a scan that did not unlock, the worker holds until that scan's start plus
    /// `NOT_RECOGNIZED_REVEAL_FLOOR_MS`, so the next scan starts at the same offset from the
    /// previous start whatever the previous end was (an early presentation-attack veto is not
    /// observable through the scan cadence at the locked screen). An unlock and a tick without a
    /// scan wait nothing more. A clock failure waits the whole floor (bounded).
    #[must_use]
    pub fn post_scan_hold(&self, tick: &PresenceTick) -> Duration {
        match tick {
            PresenceTick::Skipped(_)
            | PresenceTick::Watched(_)
            | PresenceTick::Scanned(ScanOutcome::Unlocked { .. }) => Duration::ZERO,
            PresenceTick::Scanned(_) => {
                let Some(started_ns) = self.last_scan_started_ns else {
                    return Duration::ZERO;
                };
                // GitHub #686, #680: a gated scan's floor grows by the attention dwell and the
                // intent burst.
                let extra_ms = self.scan_extra_ms();
                let floor =
                    Duration::from_millis(NOT_RECOGNIZED_REVEAL_FLOOR_MS.saturating_add(extra_ms));
                let reveal_ns = started_ns
                    .saturating_add(REVEAL_FLOOR_NS)
                    .saturating_add(extra_ms.saturating_mul(1_000_000));
                match (self.clock_fn)() {
                    Ok(now_ns) => Duration::from_nanos(reveal_ns.saturating_sub(now_ns)).min(floor),
                    Err(_) => floor,
                }
            }
        }
    }

    /// Whether the daemon asked the worker to stop.
    fn stop_requested(&self) -> bool {
        self.shutdown.as_ref().is_some_and(|rx| *rx.borrow())
    }

    /// GitHub #811: a tick that ends without reaching the absence watch step (kill switch, lost
    /// mode, logind failure, a locked session, a scan, no enrolment, no unlocked owner) forgets
    /// the followed unlocked period; the next one starts with the owner counted as seen.
    fn forget_absence(&mut self) {
        if !self.absence_followed {
            if let Some(watch) = self.absence.as_mut() {
                watch.reset();
            }
            if let Some(link) = self.sonar.as_mut() {
                link.reset();
            }
        }
    }

    /// Ends a tick without a scan (debug log on change of reason only).
    fn skip(&mut self, reason: SkipReason) -> PresenceTick {
        self.forget_absence();
        if self.last_skip != Some(reason) {
            debug!(reason = reason.as_str(), "Presence tick skipped");
            self.last_skip = Some(reason);
        }
        PresenceTick::Skipped(reason)
    }

    /// Ends a tick that started a scan.
    fn scanned(&mut self, outcome: ScanOutcome) -> PresenceTick {
        self.forget_absence();
        self.last_skip = None;
        debug!(outcome = ?outcome, "Presence scan finished");
        PresenceTick::Scanned(outcome)
    }

    /// Extends the exponential reconnect backoff by one failure.
    fn start_backoff(&mut self) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.backoff_until =
            Instant::now().checked_add(reconnect_backoff(self.consecutive_failures));
    }

    /// Records one logind snapshot failure (backoff, warn on transition only).
    fn logind_failed(&mut self, err: &PresenceLogindError) {
        self.start_backoff();
        if !self.logind_down {
            warn!(
                error = %err,
                "systemd-logind unavailable; presence auto-unlock backs off (sessions stay locked)"
            );
            self.logind_down = true;
        }
    }

    /// Records a successful logind snapshot (backoff reset).
    fn logind_succeeded(&mut self) {
        self.consecutive_failures = 0;
        self.backoff_until = None;
        if self.logind_down {
            info!("systemd-logind reachable again; presence auto-unlock resumed");
            self.logind_down = false;
        }
    }

    /// Account check on the blocking pool, bounded by `ACCOUNT_CHECK_TIMEOUT_MS`, with at
    /// most one check in flight (a still-running check makes the next one undeterminable).
    async fn check_account(&self, user: &UserName, uid: u32) -> AccountState {
        let undeterminable = AccountState::Refused(AccountRefusal::Undeterminable);
        if self.account_check_in_flight.swap(true, Ordering::SeqCst) {
            return undeterminable;
        }
        let in_flight = InFlight(Arc::clone(&self.account_check_in_flight));
        let guard = Arc::clone(&self.account_guard);
        let user = user.clone();
        let job = tokio::task::spawn_blocking(move || {
            let _in_flight = in_flight;
            guard.check(&user, uid)
        });
        match tokio::time::timeout(Duration::from_millis(ACCOUNT_CHECK_TIMEOUT_MS), job).await {
            Ok(Ok(state)) => state,
            Ok(Err(_)) | Err(_) => undeterminable,
        }
    }

    /// Logs lid/screen gate transitions at info (value-free).
    fn note_gate(
        &mut self,
        open: bool,
        lid: &Result<bool, PresenceLogindError>,
        screen: DisplayState,
    ) {
        if open == self.gate_open {
            return;
        }
        self.gate_open = open;
        let lid_closed = match lid {
            Ok(true) => "true",
            Ok(false) => "false",
            Err(_) => "unknown",
        };
        if open {
            info!(
                lid_closed,
                display_state = screen.as_str(),
                "Presence scan gate open"
            );
        } else {
            info!(
                lid_closed,
                display_state = screen.as_str(),
                "Presence scan gated by the lid or the screen state"
            );
        }
    }

    /// Step 7: store, model binding and account guard for every due session, then D5.
    async fn select(
        &mut self,
        due: Vec<(SessionId, LockEntry)>,
        snapshot: &[LogindSessionState],
    ) -> Result<Candidate, SkipReason> {
        let mut last_drop = SkipReason::NoCandidate;
        let mut kept: Vec<Candidate> = Vec::new();
        for (id, entry) in due {
            // GitHub #516: the per-user opt-in is checked before the template is read or
            // decrypted. A user enrolled before the feature has no marker and keeps presence.
            if !self.pipeline.biometric_store.presence_enabled(entry.uid) {
                last_drop = SkipReason::PresenceNotEnabled;
                continue;
            }
            let template = match self.pipeline.biometric_store.get(entry.uid) {
                Ok(Some(template)) => template,
                Ok(None) => {
                    last_drop = SkipReason::NotEnrolled;
                    continue;
                }
                Err(_) => {
                    last_drop = SkipReason::TemplateStoreError;
                    continue;
                }
            };
            if let Some(expected) = self.expected_model.as_deref() {
                let binding = classify_template(
                    expected,
                    self.pipeline.vision.embedding_dimension(),
                    &template.model_id,
                    template.embedding.len(),
                );
                if binding == TemplateModelBinding::Foreign {
                    last_drop = SkipReason::ForeignTemplate;
                    continue;
                }
            }
            let Some(user_name) = snapshot
                .iter()
                .find(|state| state.id == id)
                .and_then(|state| state.user_name.clone())
            else {
                last_drop = SkipReason::AccountRefused;
                continue;
            };
            // GitHub #499 (BSTO-01): a template recorded for another account than the
            // session owner (UID reused after an account deletion) is never scanned.
            if template
                .account
                .as_deref()
                .is_some_and(|recorded| recorded != user_name.as_str())
            {
                last_drop = SkipReason::AccountRefused;
                continue;
            }
            if self.check_account(&user_name, entry.uid).await != AccountState::Usable {
                last_drop = SkipReason::AccountRefused;
                continue;
            }
            kept.push(Candidate {
                id,
                entry,
                user_name,
                template,
            });
        }
        if kept.is_empty() {
            return Err(last_drop);
        }
        let ids: Vec<(SessionId, LockEntry)> = kept
            .iter()
            .map(|candidate| (candidate.id.clone(), candidate.entry.clone()))
            .collect();
        select_candidate(ids)?;
        kept.pop().ok_or(SkipReason::NoCandidate)
    }

    /// One deterministic iteration.
    pub async fn tick(&mut self) -> PresenceTick {
        // GitHub #811: only the absence watch step sets it again (see `forget_absence`).
        self.absence_followed = false;
        // 1. Kill switch first (before any clock, D-Bus, store or camera access).
        if self.stop_engaged() {
            self.tracker.clear();
            return self.skip(SkipReason::KillSwitch);
        }
        // Also while the session is locked: a camera that worked once is never "refused" again.
        self.note_working_camera();
        // 2. Reconnect backoff.
        if self
            .backoff_until
            .is_some_and(|until| Instant::now() < until)
        {
            return self.skip(SkipReason::Backoff);
        }
        // 3. Clock.
        let Ok(now_ns) = (self.clock_fn)() else {
            return self.skip(SkipReason::ClockUnavailable);
        };
        // 3b. Enrollment probe, before any D-Bus traffic (connection included): while the
        // store holds no template, logind is not polled. Re-evaluated every tick, so a new
        // enrollment is picked up within one tick. The tracker is cleared because sessions
        // are not observed while skipping (the grace restarts after the next enrollment).
        match self.pipeline.biometric_store.has_enrolled_template() {
            Ok(true) => {}
            Ok(false) => {
                self.tracker.clear();
                return self.skip(SkipReason::NotEnrolled);
            }
            Err(_) => {
                self.tracker.clear();
                return self.skip(SkipReason::TemplateStoreError);
            }
        }
        // 4a. Connection, under its own bound and outside the call bound.
        let connected = match tokio::time::timeout(
            Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
            self.logind.connect(),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(PresenceLogindError::Timeout),
        };
        if let Err(err) = connected {
            self.logind_failed(&err);
            self.tracker.clear();
            return self.skip(SkipReason::LogindUnavailable);
        }
        // 4b. logind snapshot.
        let snapshot = match bounded(self.logind.seat_sessions()).await {
            Ok(snapshot) => snapshot,
            Err(err) => {
                self.logind_failed(&err);
                self.tracker.clear();
                let reason = if err == PresenceLogindError::TooManySessions {
                    SkipReason::TooManySessions
                } else {
                    SkipReason::LogindUnavailable
                };
                return self.skip(reason);
            }
        };
        self.logind_succeeded();
        if snapshot.len() > MAX_PRESENCE_SEAT_SESSIONS {
            self.tracker.clear();
            return self.skip(SkipReason::TooManySessions);
        }
        // 5. Lock periods.
        if let Err(reason) = self.tracker.observe(now_ns, &snapshot) {
            return self.skip(reason);
        }
        if let Some(armed) = self.absence_armed.as_mut() {
            let tracker = &self.tracker;
            armed.retain(|(id, epoch)| tracker.get(id).is_some_and(|entry| entry.epoch == *epoch));
        }
        // Lock periods that ended report their final counts and are forgotten (GitHub #515).
        let ended = {
            let tracker = &self.tracker;
            self.periods
                .retain_live(|id, epoch| tracker.get(id).is_some_and(|entry| entry.epoch == epoch))
        };
        for summary in ended {
            log_period_summary(&summary);
        }
        for id in self.tracker.expire_unconfirmed_unlocks(now_ns) {
            warn!(
                session_id = id.as_str(),
                "The screen locker ignored UnlockSession; this lock period is no longer scanned"
            );
        }
        if self.tracker.is_empty() {
            // GitHub #811: with the absence lock on, the owner's unlocked session is watched.
            // Off, this tick ends exactly as before.
            if self.absence.is_some() {
                return self.absence_watch(&snapshot).await;
            }
            return self.skip(SkipReason::NoLockedSession);
        }
        // 5b. Security key mode (GitHub #817): a mode that requires the key never lets presence
        // unlock; before any template read, attempt or camera wake.
        if self.key_mode_refuses() {
            return self.skip(SkipReason::KeyModeRequiresKey);
        }
        // 6. Grace and scan interval.
        let due = self
            .tracker
            .due(now_ns, self.config.lock_grace, self.config.scan_interval);
        // A lock period that reached the spoof-veto cap is not scanned again (GitHub #515),
        // before any template read, camera wake or attempt.
        let due_before_cap = due.len();
        let due: Vec<(SessionId, LockEntry)> = due
            .into_iter()
            .filter(|(id, entry)| !self.periods.is_capped(id, entry.epoch))
            .collect();
        if due.is_empty() && due_before_cap > 0 {
            return self.skip(SkipReason::PeriodVetoCap);
        }
        if due.is_empty() {
            let reason = if self.tracker.any_in_grace(now_ns, self.config.lock_grace) {
                SkipReason::InGrace
            } else {
                SkipReason::NotDue
            };
            return self.skip(reason);
        }
        // 7. Enrollment, model binding, account guard, exactly one candidate.
        let candidate = match self.select(due, &snapshot).await {
            Ok(candidate) => candidate,
            Err(reason) => return self.skip(reason),
        };
        // 7b. Face authentication suspended after a camera change (GitHub #491): no attempt,
        // no camera wake, until the owner's next unlock or login without the face.
        let camera_epoch = self.pipeline.camera.identity_changes();
        if self.camera_trust.sync(camera_epoch) {
            crate::camera_trust::warn_suspended();
        }
        if !self
            .camera_trust
            .face_allowed(candidate.entry.uid, camera_epoch)
        {
            return self.skip(SkipReason::CameraTrustSuspended);
        }
        // 7c. Proximity gate (GitHub #683): the owner's paired phone must be near. Before the
        // lid check, the attempt and any camera wake.
        if self.proximity_refuses() {
            return self.skip(SkipReason::ProximityGate);
        }
        // 8. Lid and screen gating ("when detectable").
        let lid = bounded(self.logind.lid_closed()).await;
        let screen = self.display.display_state();
        let gated = if lid == Ok(true) {
            Some(SkipReason::LidClosed)
        } else if screen == DisplayState::Off {
            Some(SkipReason::DisplayOff)
        } else {
            None
        };
        self.note_gate(gated.is_none(), &lid, screen);
        if let Some(reason) = gated {
            return self.skip(reason);
        }
        // 9. PAM priority.
        if self.inference.interactive_demand() > 0 {
            return self.skip(SkipReason::InteractiveDemand);
        }
        if self.stop_requested() {
            return self.skip(SkipReason::ShuttingDown);
        }
        // 9b. Escalating presentation-attack back-off (GitHub #507, #515): a scan that
        // cannot run must not consume the shared window. Counts spoof vetoes only
        // (caveat G202-01): an empty room, a passer-by or the owner's own non-match can
        // never arm it.
        // An unreadable `CLOCK_REALTIME` skips the tick (fail closed): read as `0`, every
        // recorded cool-down would look long expired.
        let Ok(unix_now_ns) = (self.unix_clock_fn)() else {
            return self.skip(SkipReason::ClockUnavailable);
        };
        if let BackoffDecision::CoolingDown { .. } =
            self.face_backoff.check(candidate.entry.uid, unix_now_ns)
        {
            return self.skip(SkipReason::FaceBackoff);
        }
        // 10. One attempt in the shared limiter, keeping the PAM reserve, stamped with a
        // clock read taken under the policy write lock, right before recording.
        let policy = Arc::clone(&self.pipeline.policy);
        let mut engine = policy.write().await;
        let attempt_ns = match (self.clock_fn)() {
            Ok(ns) if ns >= now_ns => ns,
            // Clock error, or a reading older than step 3: no attempt, no scan.
            Ok(_) | Err(_) => {
                drop(engine);
                return self.skip(SkipReason::ClockUnavailable);
            }
        };
        let recorded = engine.record_attempt_with_reserve(
            candidate.entry.uid,
            attempt_ns,
            PRESENCE_RESERVED_ATTEMPTS,
        );
        drop(engine);
        if recorded.is_err() {
            return self.skip(SkipReason::RateLimited);
        }
        self.tracker.mark_scan_started(&candidate.id, attempt_ns);
        self.last_scan_started_ns = Some(attempt_ns);
        // GitHub #680: an intent scan reads "Blink twice to unlock" from its start, whatever
        // the face check decides (the prompt never reveals a match).
        let published = if self.intent.is_some() {
            self.lock_state
                .begin_intent_scan(candidate.entry.uid, attempt_ns, self.scan_extra_ms())
        } else {
            self.lock_state.begin_scan_with_extra_floor(
                candidate.entry.uid,
                attempt_ns,
                self.scan_extra_ms(),
            )
        };
        let target_uid = candidate.entry.uid;
        let period_key = (candidate.id.clone(), candidate.entry.epoch);
        // GitHub #840: the captures of this scan stamp its face-in-view bit.
        let outcome = self
            .scan(candidate, camera_epoch, published.face_marker())
            .await;
        // GitHub #515: count the non-unlocking outcomes of this lock period. Only a
        // presentation-attack veto counts toward the cap, never a non-match (caveat G202-01).
        let counted = match &outcome {
            ScanOutcome::SpoofVetoed => Some(PeriodOutcome::SpoofVetoed),
            // GitHub #680: an unconfirmed gesture counts like a non-match, never toward the cap.
            ScanOutcome::NoMatch | ScanOutcome::IntentNotConfirmed => Some(PeriodOutcome::NoMatch),
            _ => None,
        };
        if let Some(counted) = counted {
            let at_ns = (self.clock_fn)().unwrap_or(attempt_ns);
            if let Some(summary) =
                self.periods
                    .record(&period_key.0, period_key.1, target_uid, counted, at_ns)
            {
                log_period_summary(&summary);
            }
        }
        if outcome == ScanOutcome::SpoofVetoed {
            // GitHub #507, #515: a presentation-attack veto on the presence path arms the
            // same escalating back-off as the PAM path, on the blocking pool.
            let store = Arc::clone(&self.face_backoff);
            // Never earlier than the gate's instant; the gate's instant when the read fails,
            // so a failed read never stamps the veto at `0` (it would decay at once).
            let veto_ns = (self.unix_clock_fn)().map_or(unix_now_ns, |now| now.max(unix_now_ns));
            drop(tokio::task::spawn_blocking(move || {
                store.record_veto(target_uid, veto_ns);
            }));
        }
        // Lock-screen state (GitHub #380): only an unlock is `Recognized`; a preempted or
        // stopped scan is abandoned; every other outcome collapses into `NotRecognized`.
        let end = match &outcome {
            ScanOutcome::Unlocked { .. } => Some(ScanEnd::Recognized),
            ScanOutcome::Preempted | ScanOutcome::ShuttingDown => None,
            ScanOutcome::NoMatch
            | ScanOutcome::SpoofVetoed
            | ScanOutcome::CameraUnavailable
            | ScanOutcome::Aborted(_)
            | ScanOutcome::SessionChanged
            | ScanOutcome::AllowExpired
            | ScanOutcome::UnlockFailed
            | ScanOutcome::AccountRefused(_)
            | ScanOutcome::KillSwitchEngaged
            | ScanOutcome::LidClosed
            | ScanOutcome::AwaitingAbsence
            | ScanOutcome::CameraChanged
            | ScanOutcome::IntentNotConfirmed
            | ScanOutcome::ProximityRefused
            | ScanOutcome::KeyModeRefused => Some(ScanEnd::NotRecognized),
        };
        match end {
            Some(end) => published.finish(end, (self.clock_fn)().ok()),
            None => drop(published),
        }
        self.scanned(outcome)
    }

    /// Logs once per lock period and refusal kind that the attention gate held back a face
    /// the PAD consensus allowed (GitHub #686). Only the refusal enum is logged, never a pose.
    fn note_attention_refusal(
        &mut self,
        id: &SessionId,
        epoch: u64,
        uid: u32,
        refusal: AttentionRefusal,
    ) {
        let key = (id.clone(), epoch, refusal);
        if self.last_attention_refusal.as_ref() != Some(&key) {
            info!(
                uid,
                session_id = id.as_str(),
                refusal = ?refusal,
                "Presence match held back: the attention gate did not confirm the owner faces \
                 the screen"
            );
            self.last_attention_refusal = Some(key);
        }
    }

    /// Logs once per lock period and outcome that the double-blink intent burst did not confirm
    /// a face the consensus allowed (GitHub #680). Only the outcome enum is logged, never an eye
    /// value, a frame or a score.
    fn note_intent(&mut self, id: &SessionId, epoch: u64, uid: u32, outcome: IntentOutcome) {
        let key = (id.clone(), epoch, outcome);
        if self.last_intent_notice.as_ref() != Some(&key) {
            info!(
                uid,
                session_id = id.as_str(),
                outcome = ?outcome,
                "Presence match held back: the double-blink intent gesture was not confirmed"
            );
            self.last_intent_notice = Some(key);
        }
    }

    /// Arms the lock period `(id, epoch)` once `absence_streak` consecutive captures showed an
    /// empty scene in usable light ([`ABSENCE_ARM_CAPTURES`]); a no-op when the arm is
    /// disabled. A dark, bright or flat frame never reaches here as absence (it ends the
    /// streak in the consensus loop).
    /// Logs, at most once per lock period and without any face size or ratio, that a scan
    /// saw a face too far from the screen for presence unlock (GitHub #685).
    fn note_too_far(&mut self, id: &SessionId, epoch: u64, uid: u32) {
        let key = (id.clone(), epoch);
        if self.last_too_far_notice.as_ref() == Some(&key) {
            return;
        }
        info!(
            uid,
            session_id = id.as_str(),
            refusal = "face_too_far",
            "Presence scan saw a face too far from the screen; the session stays locked"
        );
        self.last_too_far_notice = Some(key);
    }

    fn note_absence(&mut self, id: &SessionId, epoch: u64, absence_streak: u32) {
        if absence_streak < ABSENCE_ARM_CAPTURES {
            return;
        }
        if let Some(armed) = self.absence_armed.as_mut() {
            if armed.insert((id.clone(), epoch)) {
                info!(
                    session_id = id.as_str(),
                    "Presence saw the room empty in usable light; this lock period may now \
                     unlock on a verified face"
                );
            }
        }
    }

    /// Steps 11–14 of one scan.
    async fn scan(
        &mut self,
        candidate: Candidate,
        camera_epoch: u64,
        face_marker: FaceMarker,
    ) -> ScanOutcome {
        let Candidate {
            id,
            entry,
            user_name,
            template,
        } = candidate;
        let uid = entry.uid;

        // GitHub #680: an intent gesture without an eye-state backend can never be confirmed;
        // fail closed before the camera wakes (the daemon warned about it at start-up).
        if self.intent.is_some() && self.eye_state.is_none() {
            debug!(
                uid,
                "Presence intent gesture configured without an eye-state model; not unlocking"
            );
            return ScanOutcome::Aborted(ReasonClass::ModelUnavailable);
        }

        // 11. Camera wake. Whether this scan wakes the camera is sampled before
        // `notify_activity` (GitHub #329): a woken sensor needs its auto-exposure to settle.
        let woke = !self.pipeline.camera.is_ready();
        self.pipeline.camera.notify_activity();
        if !wake_camera(
            &self.pipeline.camera,
            Duration::from_millis(MAX_CAMERA_WAKE_WAIT_MS),
        )
        .await
        {
            return ScanOutcome::CameraUnavailable;
        }

        // 12. The unchanged consensus at background priority.
        let thresholds = *self.pipeline.policy.read().await.thresholds();
        let Ok(start_ns) = (self.clock_fn)() else {
            return ScanOutcome::Aborted(ReasonClass::InternalError);
        };
        // Captures stamped before the settle bound are never evaluated (GitHub #329, #331): the
        // bound is `PRESENCE_WAKE_SETTLE_MS` after this scan's wake or after the camera stream
        // start, whichever is later (a stream started shortly before by a PAM request is
        // covered too). The decision budget starts at the end of the settle, so the settle
        // never eats it. A camera streaming for longer than the settle keeps the plain window.
        let stream_started_ns = self.pipeline.camera.stream_started_mono_ns();
        let settle =
            presence_settle_window(woke, start_ns, stream_started_ns, PRESENCE_WAKE_SETTLE_MS);
        if settle.wait_ms > 0 {
            let cause = if woke {
                "presence_wake"
            } else {
                "stream_start"
            };
            debug!(
                settle_ms = settle.wait_ms,
                cause, "Camera settling; captures before the settle are not evaluated"
            );
        }
        let deadline = RequestDeadline::compute(
            settle.not_before_ns.max(start_ns),
            0,
            Instant::now(),
            Duration::from_millis(
                DECISION_BUDGET_MS
                    .saturating_add(RESPONSE_WRITE_MARGIN_MS)
                    .saturating_add(settle.wait_ms)
                    // GitHub #686: room for the attention dwell (0 without the gate).
                    .saturating_add(self.attention_extra_ms()),
            ),
        )
        .with_not_before(settle.not_before_ns);
        let run = {
            let ctx = ConsensusContext {
                camera: &self.pipeline.camera,
                vision: &self.pipeline.vision,
                inference: &self.inference,
                thresholds,
                clock: self.clock_fn,
                boot_clock: self.boot_clock_fn,
                priority: InferencePriority::Background,
                uid,
                min_face_ratio: self.min_face_ratio,
            };
            match self.attention {
                // Without the gate (the default) the consensus is exactly GitHub #323's.
                None => GatedConsensusRun {
                    run: observe_faces(
                        face_marker,
                        run_face_consensus(&ctx, template.embedding.as_slice(), deadline),
                    )
                    .await,
                    attention_refusal: None,
                },
                Some(gate) => {
                    observe_faces(
                        face_marker,
                        run_face_consensus_gated(
                            &ctx,
                            template.embedding.as_slice(),
                            deadline,
                            Some(gate),
                        ),
                    )
                    .await
                }
            }
        };
        if let Some(refusal) = run.attention_refusal {
            self.note_attention_refusal(&id, entry.epoch, uid, refusal);
        }
        let run = run.run;
        let frames_evaluated = match run {
            ConsensusRun::Preempted => return ScanOutcome::Preempted,
            ConsensusRun::Aborted { reason, .. } => return ScanOutcome::Aborted(reason),
            ConsensusRun::Decided {
                decision: ConsensusDecision::SpoofVetoed,
                ..
            } => {
                let key = (id.clone(), entry.epoch);
                if self.last_spoof_warning.as_ref() != Some(&key) {
                    warn!(
                        uid,
                        session_id = id.as_str(),
                        "Presence scan vetoed by presentation attack detection; the session stays locked"
                    );
                    self.last_spoof_warning = Some(key);
                }
                return ScanOutcome::SpoofVetoed;
            }
            ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(_),
                absence_streak,
                too_far_captures,
                ..
            } => {
                // An empty room seen in usable light arms this lock period (GitHub #516).
                self.note_absence(&id, entry.epoch, absence_streak);
                if too_far_captures > 0 {
                    self.note_too_far(&id, entry.epoch, uid);
                }
                return ScanOutcome::NoMatch;
            }
            ConsensusRun::Decided {
                decision: ConsensusDecision::Allow,
                frames_evaluated,
                absence_streak,
                ..
            } => {
                self.note_absence(&id, entry.epoch, absence_streak);
                // The "absence seen" arm: a verified face unlocks only after this lock period
                // has seen the room empty in usable light (this scan included). Without the
                // arm enabled (`None`) nothing is required.
                if self
                    .absence_armed
                    .as_ref()
                    .is_some_and(|armed| !armed.contains(&(id.clone(), entry.epoch)))
                {
                    debug!(
                        session_id = id.as_str(),
                        "Presence match held back: this lock period has not seen the room empty \
                         in usable light yet"
                    );
                    return ScanOutcome::AwaitingAbsence;
                }
                frames_evaluated
            }
        };

        // 12b. The double-blink intent burst (GitHub #680), only with a gesture configured:
        // every frame must be the same owner, pass PAD and show the gesture.
        if let (Some(gesture), Some(eye_state)) = (self.intent, self.eye_state.clone()) {
            let ctx = IntentBurstContext {
                camera: &self.pipeline.camera,
                vision: &self.pipeline.vision,
                inference: &self.inference,
                eye_state: &eye_state,
                thresholds,
                clock: self.clock_fn,
                uid,
                min_face_ratio: self.min_face_ratio,
            };
            let end = run_intent_burst(&ctx, template.embedding.as_slice(), gesture).await;
            match end {
                IntentBurstEnd::Confirmed => {}
                IntentBurstEnd::Preempted => return ScanOutcome::Preempted,
                IntentBurstEnd::Aborted(reason) => return ScanOutcome::Aborted(reason),
                IntentBurstEnd::NotConfirmed(IntentOutcome::Rejected(RejectReason::PadFailed)) => {
                    // A presentation attack during the burst is a veto, like one during the
                    // consensus (same back-off and cap, GitHub #507, #515).
                    let key = (id.clone(), entry.epoch);
                    if self.last_spoof_warning.as_ref() != Some(&key) {
                        warn!(
                            uid,
                            session_id = id.as_str(),
                            "Presence intent burst vetoed by presentation attack detection; the \
                             session stays locked"
                        );
                        self.last_spoof_warning = Some(key);
                    }
                    return ScanOutcome::SpoofVetoed;
                }
                IntentBurstEnd::NotConfirmed(outcome) => {
                    self.note_intent(&id, entry.epoch, uid, outcome);
                    return ScanOutcome::IntentNotConfirmed;
                }
            }
        }
        // The template (zeroized on drop) is not needed past the consensus and the burst.
        drop(template);

        // 13. Fresh, single-use re-check of the candidate after the Allow.
        let Ok(allow_ns) = (self.clock_fn)() else {
            return ScanOutcome::AllowExpired;
        };
        let Ok(allow_boot_ns) = (self.boot_clock_fn)() else {
            return ScanOutcome::AllowExpired;
        };
        let fresh = match bounded(self.logind.session_state(&id)).await {
            Ok(Some(fresh)) => fresh,
            Ok(None) | Err(_) => return ScanOutcome::SessionChanged,
        };
        if fresh.id != id {
            return ScanOutcome::SessionChanged;
        }
        if !fresh.locked {
            return ScanOutcome::SessionChanged;
        }
        if fresh.record.check_local_seat_session_of(uid).is_err() {
            return ScanOutcome::SessionChanged;
        }
        if fresh.user_name.as_ref() != Some(&user_name) {
            return ScanOutcome::SessionChanged;
        }
        if let AccountState::Refused(refusal) = self.check_account(&user_name, uid).await {
            info!(
                uid,
                refusal = refusal.as_str(),
                "Presence unlock refused by the account guard; the session stays locked"
            );
            return ScanOutcome::AccountRefused(refusal);
        }
        // The lid may have closed during the scan; only a closed lid refuses (an error or
        // a timeout does not, same rule as the gate).
        if bounded(self.logind.lid_closed()).await == Ok(true) {
            return ScanOutcome::LidClosed;
        }
        if self.stop_engaged() {
            self.tracker.clear();
            return ScanOutcome::KillSwitchEngaged;
        }
        if self.stop_requested() {
            return ScanOutcome::ShuttingDown;
        }
        // The phone may have left during the scan (GitHub #683).
        if self.proximity_refuses() {
            return ScanOutcome::ProximityRefused;
        }
        // The last check before the unlock: a mode that requires the key never lets the face
        // alone unlock (GitHub #817).
        if self.key_mode_refuses() {
            return ScanOutcome::KeyModeRefused;
        }
        // The captures may come from another device if the camera changed (GitHub #491).
        if self.pipeline.camera.identity_changes() != camera_epoch {
            warn!(
                uid,
                session_id = id.as_str(),
                "The camera changed during the presence scan; the session stays locked"
            );
            return ScanOutcome::CameraChanged;
        }
        let Ok(unlock_ns) = (self.clock_fn)() else {
            return ScanOutcome::AllowExpired;
        };
        let Ok(unlock_boot_ns) = (self.boot_clock_fn)() else {
            return ScanOutcome::AllowExpired;
        };
        // The window holds on both clocks: monotonic, and boot time (suspend included).
        let window = ms_to_ns(MAX_ALLOW_TO_UNLOCK_MS);
        for elapsed in [
            unlock_ns.checked_sub(allow_ns),
            unlock_boot_ns.checked_sub(allow_boot_ns),
        ] {
            match elapsed {
                Some(elapsed) if elapsed <= window => {}
                Some(_) | None => return ScanOutcome::AllowExpired,
            }
        }

        // 14. The single UnlockSession call (no retry).
        match bounded(self.logind.unlock_session(&id)).await {
            Ok(()) => {
                self.tracker.mark_unlock_requested(&id, unlock_ns);
                self.unlock_grants
                    .record(uid, UnlockMethod::Arrival, unlock_boot_ns);
                if let Some(ref rule) = self.dead_man {
                    rule.record_success();
                }
                info!(
                    session_id = id.as_str(),
                    uid,
                    captures_evaluated = frames_evaluated,
                    "Presence verified the session owner; locked session unlocked through logind"
                );
                ScanOutcome::Unlocked { session: id, uid }
            }
            Err(err) => {
                warn!(
                    session_id = id.as_str(),
                    uid,
                    error = %err,
                    "UnlockSession failed; the session stays locked"
                );
                self.start_backoff();
                ScanOutcome::UnlockFailed
            }
        }
    }
}
