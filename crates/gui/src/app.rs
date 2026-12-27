//! Main interactive GUI application implementing `eframe::App`.

#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "GUI coordinate calculations, texture scaling, and progress percentage presentation"
)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwapOption;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use soos_biometric_store::BiometricTemplate;
use soos_camera_v4l::{CameraManager, CameraStatus};
use soos_enrollment_cli::audit;
use soos_enrollment_cli::guided_enrollment::{EnrollmentStep, EnrollmentStepFeedback};
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_vision::VisionPipeline;

use crate::brand;
use crate::camera_source::{
    CameraSourceBackend, CameraSourceSupervisor, HandoverExecutor, HandoverSlot, SwitchableCamera,
};
use crate::camera_status::{camera_status_banner, render_status_banner};
use crate::daemon_control::{DaemonMonitor, DaemonState, SystemctlProbe, DAEMON_POLL_INTERVAL};
use crate::daemon_pause::{CloseChoice, CloseStep, DaemonPauseGuard};
use crate::enrollment_target::{
    require_primary_name, resolve_enrollment_target, system_name_of, system_uid_of,
    EnrollmentTarget, EnrollmentTargetError,
};
use crate::feature_control::{
    FeatureAction, FeatureOutcome, FeaturePaths, FeatureRunner, FeatureRunnerError,
    SystemFeatureExecutor, SystemProgramRunner,
};
use crate::header;
use crate::hwkey_status::{shown_hwkey_rows, HwkeyPoll};
use crate::intruder_switch::{
    probe_intruder_in, probe_intruder_threshold, row_subtitle, threshold_line,
    validated_runtime_dir, wall_clock_unix_ms, IntruderSnapshot, ThresholdInfo, ROW_TITLE,
};
use crate::lock_eyes_switch::{self, probe_lock_eyes, row_detail, switch_on};
use crate::motion::{self, portal::PortalReader, MotionControl, MotionPrefs};
use crate::onboarding::{
    should_show_tour, tour_state_path, Feature, FeatureSnapshot, Tour, TourLoad, TourStore,
};
use crate::onboarding_view::{show_tour, TourEvent, TourView};
use crate::privileged::{PkexecExecutor, PrivilegedAction, PrivilegedOutcome, TaskRunner};
use crate::profiles_load::{save_needs_confirmation, ProfilesLoadGate};
use crate::proximity_status::{shown_rows, ProximityPoll, RowTone, PROXIMITY_RUNTIME_DIR};
use crate::remote_view::{remote_view_notice, RemoteViewMonitor};
use crate::reveal::{self, RevealDriver, RevealLayout, RevealPhase};
use crate::sonar_status::{shown_sonar_row, SonarPoll};
use crate::state::{EnrollmentGuiState, LatestFrameData, ProfilesGuiState};
use crate::store_mode::GuiStore;
use crate::store_tasks::{StoreTask, StoreTaskOutcome, StoreTaskRunner};
use crate::theme;
use crate::widgets::{self, BannerKind};
use crate::worker::{spawn_vision_worker, GuiEnrollmentFeedback, WorkerSharedInput};

/// Synthetic README capture scenes (dev-only `readme-capture` feature, GitHub #381).
#[cfg(feature = "readme-capture")]
pub mod capture;

/// Application navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    /// Real-time live camera feed with authentic ONNX model overlays.
    LiveInspection,
    /// Apple FaceID-style guided multi-step enrollment flow.
    GuidedEnrollment,
    /// Management of enrolled biometric templates (view, match test, delete).
    Profiles,
}

/// The primary SOOS GUI application state.
pub struct SoosApp {
    current_tab: AppTab,
    /// Store backing this session (system, Polkit-only or explicit developer store).
    store: GuiStore,
    /// Persistent developer-mode warning shown on every frame (GitHub #156).
    store_banner: Option<String>,
    camera: Arc<dyn CameraManager>,
    pipeline: Arc<VisionPipeline>,
    /// Why the selected profile cannot be live-matched (template of another embedding model,
    /// GitHub #278), shown instead of a score.
    match_reference_note: Option<String>,
    latest_frame_slot: Arc<ArcSwapOption<LatestFrameData>>,
    worker_input: Arc<WorkerSharedInput>,
    worker_running: Arc<AtomicBool>,
    _worker_thread: Option<std::thread::JoinHandle<()>>,

    // Visual display state
    video_texture: Option<egui::TextureHandle>,
    aligned_crop_texture: Option<egui::TextureHandle>,
    last_rendered_seq: u64,

    // Toggles for live overlays
    show_bbox: bool,
    show_landmarks: bool,
    show_pad_crop: bool,
    show_pose_stats: bool,
    show_crop_inset: bool,

    // Sub-states
    enrollment: EnrollmentGuiState,
    profiles: ProfilesGuiState,

    /// Camera ownership notice shown instead of the feed (GitHub #150).
    camera_notice: Option<String>,

    // Background daemon-state polling and privileged (pkexec) operations (GitHub #154)
    daemon_monitor: Option<DaemonMonitor>,
    tasks: TaskRunner,
    /// Direct-mode template store mutations, off the UI thread (GitHub #291); `None` in
    /// Polkit mode.
    store_tasks: Option<StoreTaskRunner>,
    /// Username shown in the success message of the store enrollment in flight, captured when
    /// the task is submitted (the username field may be edited while the save runs).
    pending_store_username: Option<String>,
    /// Whether the pending direct store write replaces a listed template (audit record).
    pending_store_replaced: bool,
    daemon_message: Option<(String, bool)>,
    /// Remembers a daemon pause made by this session and holds the window close while it
    /// lasts (GitHub #550, GUI-05).
    pause_guard: DaemonPauseGuard,
    last_camera_status: Option<CameraStatus>,

    // Runtime camera-source switching driven by the daemon state (GitHub #154 / #150)
    camera_source: Option<CameraSourceSupervisor>,
    switchable_camera: Option<Arc<SwitchableCamera>>,
    handover_slot: HandoverSlot,
    last_source_generation: u64,

    // First-run onboarding tour and feature switches (GitHub #379)
    tour: Tour,
    tour_store: Option<TourStore>,
    features: FeatureSnapshot,
    features_loaded: bool,
    feature_runner: FeatureRunner,
    feature_message: Option<(String, bool)>,
    /// A refresh was requested while the feature runner was busy.
    refresh_pending: bool,
    /// The intruder alarm switch (GitHub #743): probed with every feature refresh.
    intruder: Option<IntruderSnapshot>,
    /// The effective intruder alarm threshold and its origin (GitHub #839): probed with every
    /// feature refresh, shown as a second detail line of the intruder row.
    intruder_threshold: Option<ThresholdInfo>,
    /// `remote.toml` of the user and the identity the intruder switch probes with.
    intruder_paths: FeaturePaths,
    /// The fixed message of the last failed intruder switch write.
    intruder_error: Option<String>,
    /// The lock-screen eyes setting (GitHub #840): probed with every feature refresh, never
    /// per frame; `None` before the first refresh.
    lock_eyes: Option<soos_lock_eyes::LockEyes>,
    /// The fixed message of the last failed lock-screen eyes switch write.
    lock_eyes_error: Option<String>,
    /// A `quickshell` executable is on `PATH` (probed with every feature refresh): without one
    /// the eyes cannot show and the row says so.
    lock_eyes_applies: bool,

    /// Source of the reduced-motion preference (GitHub #438, `Docs/UI_MOTION.md` §8).
    motion: MotionControl,

    /// Start-up brand reveal (GitHub #709, `Docs/UI_MOTION.md` section 12).
    reveal: RevealDriver,
    /// Step 12 shape ranges recorded this frame (only while the reveal is running).
    reveal_blocks: Vec<RevealBlock>,
    /// Step 13 glint target of this frame: the main card of the opening tab, or the status card
    /// shown instead (N3).
    reveal_glint: Option<Rect>,
    /// When the enrolled profiles are listed: never at start-up, the first time the Profiles
    /// tab is opened (GitHub #553, GUI-08).
    profiles_load: ProfilesLoadGate,
    /// Remote camera view indicator while the session is unlocked (GitHub #763): `None` when its
    /// thread could not start (nothing is shown then, as on a transport error).
    remote_view: Option<RemoteViewMonitor>,
    /// Proximity state rows of the telemetry card (GitHub #682): one bounded read of the
    /// daemon's status file at most every two seconds.
    proximity: ProximityPoll,
    /// Security key rows of the telemetry card (GitHub #817): one bounded read of `daemon.toml`
    /// and of the daemon's `hwkey-status` at most every two seconds.
    hwkey: HwkeyPoll,
    /// Experimental sonar row of the telemetry card (GitHub #819 PR 4): one bounded read of
    /// `daemon.toml` at most every two seconds; never any audio.
    sonar: SonarPoll,
}

/// One step 12 block: a range of shapes of one layer and the rectangle it occupies.
#[derive(Debug, Clone, Copy)]
struct RevealBlock {
    layer: egui::LayerId,
    start: egui::layers::ShapeIdx,
    end: egui::layers::ShapeIdx,
    rect: Rect,
}

impl SoosApp {
    /// Creates and initializes a new `SoosApp` with background inference worker.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        store: GuiStore,
        camera: Arc<dyn CameraManager>,
        pipeline: Arc<VisionPipeline>,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let store_banner = store.banner();
        let latest_frame_slot = Arc::new(ArcSwapOption::empty());
        let worker_input = Arc::new(WorkerSharedInput::default());
        let worker_running = Arc::new(AtomicBool::new(true));

        let worker_thread = spawn_vision_worker(
            Arc::clone(&camera),
            Arc::clone(&pipeline),
            Arc::clone(&latest_frame_slot),
            Arc::clone(&worker_input),
            Arc::clone(&worker_running),
            cc.egui_ctx.clone(),
        )
        .map_err(|e| {
            tracing::error!("Failed to spawn vision worker thread: {e}");
            e
        })
        .ok();

        let daemon_monitor = DaemonMonitor::spawn(Arc::new(SystemctlProbe), DAEMON_POLL_INTERVAL)
            .map_err(|e| {
                tracing::error!("Failed to spawn daemon status monitor thread: {e}");
                e
            })
            .ok();
        let store_repaint_ctx = cc.egui_ctx.clone();
        let store_tasks = store.local().map(|local| {
            StoreTaskRunner::new(
                Arc::clone(local),
                Arc::new(move || store_repaint_ctx.request_repaint()),
            )
        });
        let repaint_ctx = cc.egui_ctx.clone();
        // `ResumeDaemon` first releases any direct V4L2 manager (on the privileged worker
        // thread) so the starting daemon never meets EBUSY because of the GUI.
        let handover_slot: HandoverSlot = Arc::new(OnceLock::new());
        let tasks = TaskRunner::new(
            Arc::new(HandoverExecutor::new(
                Arc::new(PkexecExecutor),
                Arc::clone(&handover_slot),
            )),
            Arc::new(move || repaint_ctx.request_repaint()),
        );

        // First-run tour (GitHub #379): per-user state, read once before the first frame.
        let tour_store = tour_state_path(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
        )
        .map(TourStore::new);
        // A store in another user's tree (root session with the user's HOME) is never used.
        let tour_store = tour_store.filter(|store| {
            crate::onboarding::owned_by_euid(store.path(), nix::unistd::geteuid().as_raw())
        });
        let tour_load = tour_store
            .as_ref()
            .map_or(TourLoad::Unavailable, TourStore::load);
        let tour = if should_show_tour(tour_load) {
            Tour::first_run()
        } else {
            Tour::closed()
        };
        let feature_ctx = cc.egui_ctx.clone();
        let intruder_paths = FeaturePaths::system();
        let feature_runner = FeatureRunner::new(
            Arc::new(SystemFeatureExecutor::for_desktop(
                intruder_paths.clone(),
                Arc::new(SystemProgramRunner),
            )),
            Arc::new(move || feature_ctx.request_repaint()),
        );

        let remote_view_ctx = cc.egui_ctx.clone();
        let remote_view =
            RemoteViewMonitor::system(Arc::new(move || remote_view_ctx.request_repaint()))
                .map_err(|e| {
                    tracing::error!("Failed to spawn remote view monitor thread: {e}");
                    e
                })
                .ok();

        let mut app = Self {
            current_tab: AppTab::LiveInspection,
            store,
            store_banner,
            camera,
            pipeline,
            match_reference_note: None,
            latest_frame_slot,
            worker_input,
            worker_running,
            _worker_thread: worker_thread,
            video_texture: None,
            aligned_crop_texture: None,
            last_rendered_seq: u64::MAX,
            show_bbox: true,
            show_landmarks: true,
            show_pad_crop: true,
            show_pose_stats: true,
            show_crop_inset: true,
            enrollment: EnrollmentGuiState::default(),
            profiles: ProfilesGuiState::default(),
            camera_notice: None,
            daemon_monitor,
            tasks,
            store_tasks,
            pending_store_username: None,
            pending_store_replaced: false,
            daemon_message: None,
            pause_guard: DaemonPauseGuard::new(),
            last_camera_status: None,
            camera_source: None,
            switchable_camera: None,
            handover_slot,
            last_source_generation: 0,
            tour,
            tour_store,
            features: FeatureSnapshot::unknown(),
            features_loaded: false,
            feature_runner,
            feature_message: None,
            refresh_pending: false,
            intruder: None,
            intruder_threshold: None,
            intruder_paths,
            intruder_error: None,
            lock_eyes: None,
            lock_eyes_error: None,
            lock_eyes_applies: true,
            motion: MotionControl::fixed(MotionPrefs::REDUCED),
            reveal: RevealDriver::new(),
            reveal_blocks: Vec::new(),
            reveal_glint: None,
            profiles_load: ProfilesLoadGate::new(),
            remote_view,
            proximity: ProximityPoll::new(std::path::PathBuf::from(PROXIMITY_RUNTIME_DIR)),
            hwkey: HwkeyPoll::new(
                std::path::PathBuf::from(crate::feature_control::DAEMON_CONFIG_PATH),
                std::path::PathBuf::from(PROXIMITY_RUNTIME_DIR),
            ),
            sonar: SonarPoll::new(std::path::PathBuf::from(
                crate::feature_control::DAEMON_CONFIG_PATH,
            )),
        };
        motion::install_prefs(&cc.egui_ctx, MotionPrefs::REDUCED);
        app.refresh_features();

        // No privileged action at start-up (GitHub #553, GUI-08): a local store is read in
        // process; the Polkit list waits for the first open of the Profiles tab.
        if !app.store.uses_polkit() {
            app.load_local_profiles();
        }
        app
    }

    /// Selects the motion preference source (`Docs/UI_MOTION.md` §8): `--reduce-motion`, then
    /// `SOOS_REDUCE_MOTION`, then the XDG desktop portal (read once on a background thread
    /// with a 200 ms deadline, only when neither override decides). Until the portal answers,
    /// motion counts as reduced.
    pub fn configure_motion(&mut self, cli_reduce: bool, env: Option<&std::ffi::OsStr>) {
        self.motion =
            MotionControl::from_sources(cli_reduce, env, PortalReader::spawn_session_portal);
    }

    /// Daemon state published by the background monitor (lock-free read, GitHub #154).
    fn daemon_state(&self) -> DaemonState {
        self.daemon_monitor
            .as_ref()
            .map_or(DaemonState::Unknown, DaemonMonitor::state)
    }

    /// Sets the camera ownership notice rendered in place of the camera feed (GitHub #150).
    pub fn set_camera_notice(&mut self, notice: Option<String>) {
        self.camera_notice = notice;
    }

    /// Hands the camera to the runtime source supervisor (GitHub #154 / #150).
    ///
    /// `camera` must be the [`SwitchableCamera`] this app was created with. The supervisor
    /// follows the background `DaemonMonitor`: daemon active => daemon IPC preview (or a
    /// blocked notice), daemon paused => direct V4L2 through the shared resolver. All probing
    /// and device release happen on the supervisor thread.
    pub fn attach_camera_source(
        &mut self,
        camera: Arc<SwitchableCamera>,
        backend: Arc<dyn CameraSourceBackend>,
    ) {
        let Some(monitor) = self.daemon_monitor.as_ref() else {
            tracing::error!("No daemon status monitor: the camera stays disabled (fail-closed)");
            self.camera_notice = Some(
                "This app cannot determine whether soos-daemon owns the camera, so it will not \
                 open the camera. Restart this app."
                    .to_string(),
            );
            return;
        };
        match CameraSourceSupervisor::spawn(
            Arc::clone(&camera),
            backend,
            Arc::new(monitor.state_reader()),
        ) {
            Ok(supervisor) => {
                let _ = self.handover_slot.set(supervisor.handover());
                self.camera_source = Some(supervisor);
                self.switchable_camera = Some(camera);
            }
            Err(e) => {
                tracing::error!("Failed to spawn camera source supervisor thread: {e}");
                self.camera_notice =
                    Some(format!("This app could not start its camera source: {e}"));
            }
        }
    }

    /// Notice rendered instead of the camera feed, if any.
    fn current_camera_notice(&self) -> Option<String> {
        self.switchable_camera
            .as_ref()
            .and_then(|camera| camera.notice())
            .or_else(|| self.camera_notice.clone())
    }

    /// Drops the displayed frame when the camera source was switched (no stale feed).
    fn sync_camera_source_generation(&mut self) {
        let Some(camera) = self.switchable_camera.as_ref() else {
            return;
        };
        let generation = camera.generation();
        if generation != self.last_source_generation {
            self.last_source_generation = generation;
            self.latest_frame_slot.store(None);
            self.video_texture = None;
            self.aligned_crop_texture = None;
            self.last_rendered_seq = u64::MAX;
        }
    }

    /// Reloads the enrolled profiles list.
    ///
    /// Unprivileged sessions query the root-owned system store through `pkexec soos-enroll
    /// list` on a background thread; the result arrives in [`Self::handle_task_outcomes`].
    pub fn refresh_profiles(&mut self) {
        if self.store.uses_polkit() {
            self.profiles_load.note_requested();
            if let Err(e) = self.submit_task(PrivilegedAction::ListProfiles) {
                self.profiles.status_message = Some((format!("Cannot load profiles: {e}"), true));
                self.load_local_profiles();
            }
            return;
        }
        self.load_local_profiles();
    }

    /// Lists the templates readable from the GUI's own biometric store.
    fn load_local_profiles(&mut self) {
        // Polkit mode keeps no local store: nothing to list in-process (GitHub #156).
        let Some(store) = self.store.local().map(Arc::clone) else {
            self.profiles.profiles.clear();
            return;
        };
        self.profiles_load.note_listed();
        let uids = store.list_enrolled().unwrap_or_default();
        let mut summaries = Vec::with_capacity(uids.len());

        for uid in uids {
            if let Ok(Some(template)) = store.get_metadata(uid) {
                let username = match nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid)) {
                    Ok(Some(u)) => u.name,
                    _ => uid.to_string(),
                };

                summaries.push(EnrolledUserSummary {
                    uid,
                    username,
                    model_id: template.model_id,
                    model_version: template.model_version,
                    enrollment_timestamp: template.enrollment_timestamp,
                    embedding_dim: template.embedding_dim,
                });
            }
        }

        summaries.sort_by_key(|s| s.uid);
        self.profiles.profiles = summaries;
    }

    /// Submits a privileged action to the `TaskRunner`. Every submission goes through here so
    /// that only one Polkit dialog is ever open across both runners (GitHub #154, #379).
    fn submit_task(&mut self, action: PrivilegedAction) -> Result<(), String> {
        if self.feature_runner.privileged_in_flight() {
            return Err("another privileged operation is already in progress".to_string());
        }
        let pause = matches!(action, PrivilegedAction::PauseDaemon);
        self.tasks.submit(action).map_err(|e| e.to_string())?;
        if pause {
            // The pause counts from its submission: it may succeed after a close request.
            self.pause_guard
                .note_submitted(&PrivilegedAction::PauseDaemon);
        }
        Ok(())
    }

    /// Submits a privileged action, reporting a busy runner instead of blocking.
    fn submit_privileged(&mut self, action: PrivilegedAction) -> bool {
        match self.submit_task(action) {
            Ok(()) => true,
            Err(e) => {
                self.daemon_message = Some((e, true));
                false
            }
        }
    }

    /// Applies the outcomes of finished background privileged operations (non-blocking).
    fn handle_task_outcomes(&mut self) {
        for outcome in self.tasks.poll() {
            self.pause_guard.record(&outcome);
            match outcome {
                PrivilegedOutcome::DaemonPaused(result)
                | PrivilegedOutcome::DaemonResumed(result) => {
                    if let Some(monitor) = &self.daemon_monitor {
                        monitor.request_refresh();
                    }
                    self.daemon_message = result.err().map(|e| {
                        tracing::warn!("soos-daemon service control failed: {e}");
                        (e, true)
                    });
                }
                PrivilegedOutcome::ProfilesListed(Ok(summaries)) => {
                    self.profiles.profiles = summaries;
                    self.profiles_load.note_listed();
                }
                PrivilegedOutcome::ProfilesListed(Err(e)) => {
                    tracing::warn!("Loading system profiles failed: {e}");
                    self.profiles.status_message = Some((e, true));
                    self.load_local_profiles();
                }
                PrivilegedOutcome::TemplateImported { uid, result } => match result {
                    Ok(()) => {
                        let username = self
                            .pending_store_username
                            .take()
                            .unwrap_or_else(|| format!("UID {uid}"));
                        self.enrollment.status_message = Some((
                            format!(
                                "User {username} (UID {uid}) enrolled successfully into system store! Ready for PAM unlock."
                            ),
                            false,
                        ));
                        self.enrollment.is_active = false;
                        self.refresh_profiles();
                    }
                    Err(e) => {
                        self.enrollment.status_message = Some((
                            format!("System store import failed: {e}. Please grant Polkit authorization."),
                            true,
                        ));
                    }
                },
                PrivilegedOutcome::TemplateDeleted { uid, result } => match result {
                    Ok(()) => {
                        self.profiles.status_message = Some((
                            format!("Template for UID {uid} removed from the system store."),
                            false,
                        ));
                        self.refresh_profiles();
                    }
                    Err(e) => {
                        self.profiles.status_message = Some((
                            format!("Failed to delete template for UID {uid} from system store via Polkit: {e}"),
                            true,
                        ));
                    }
                },
            }
        }
    }

    /// Starts a background probe of every feature (no-op while a feature action runs; the
    /// action's outcome triggers a probe itself).
    fn refresh_features(&mut self) {
        match self.feature_runner.submit(FeatureAction::Refresh) {
            Ok(()) => self.refresh_pending = false,
            // Coalesced: submitted once the runner is idle (no message).
            Err(FeatureRunnerError::Busy) => self.refresh_pending = true,
            Err(e) => tracing::warn!("feature refresh not started: {e}"),
        }
    }

    /// Applies finished feature actions and probes (non-blocking, GitHub #379).
    fn handle_feature_outcomes(&mut self) {
        let mut refresh = false;
        for outcome in self.feature_runner.poll() {
            match outcome {
                FeatureOutcome::Refreshed(snapshot) => {
                    self.features = snapshot;
                    self.features_loaded = true;
                    // Bounded, non-blocking reads, once per refresh (never per frame). The
                    // flashing state needs a validated runtime directory and the wall clock;
                    // without either, the probe reads no signal file.
                    let paths = &self.intruder_paths;
                    let clock = wall_clock_unix_ms();
                    let runtime_dir =
                        clock.and_then(|_| validated_runtime_dir(paths.running_as_root, paths.uid));
                    self.intruder = paths.remote_config.as_deref().and_then(|toml| {
                        probe_intruder_in(
                            toml,
                            paths.uid,
                            runtime_dir.as_deref(),
                            clock.unwrap_or(0),
                        )
                    });
                    self.intruder_threshold = paths
                        .remote_config
                        .as_deref()
                        .and_then(|toml| probe_intruder_threshold(toml, paths.uid));
                    // Bounded, owner-checked read of `lock-eyes.toml`; never a write.
                    self.lock_eyes = Some(probe_lock_eyes(paths));
                    self.lock_eyes_applies =
                        lock_eyes_switch::quickshell_on_path(std::env::var_os("PATH").as_deref());
                }
                FeatureOutcome::Applied { action, result } => {
                    if matches!(action, FeatureAction::SetIntruderAlarm(_)) {
                        self.intruder_error = result.as_ref().err().cloned();
                    }
                    if matches!(action, FeatureAction::SetLockEyes(_)) {
                        self.lock_eyes_error = result.as_ref().err().cloned();
                    }
                    self.feature_message = Some(match result {
                        Ok(()) => (applied_message(action), false),
                        Err(e) => {
                            tracing::warn!(?action, "feature change failed");
                            (e, true)
                        }
                    });
                    if matches!(action, FeatureAction::SetSystemFlag { .. }) {
                        if let Some(monitor) = &self.daemon_monitor {
                            monitor.request_refresh();
                        }
                    }
                    refresh = true;
                }
            }
        }
        if (refresh || self.refresh_pending) && !self.feature_runner.is_busy() {
            self.refresh_features();
        }
    }

    /// Records that the tour was seen, on a short-lived thread (never on the UI thread).
    fn persist_tour_seen(&self) {
        let Some(store) = self.tour_store.clone() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("soos-gui-tour-state".to_string())
            .spawn(move || {
                if let Err(e) = store.mark_seen() {
                    tracing::warn!("could not record the onboarding tour state: {e}");
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("could not start the tour state writer: {e}");
        }
    }

    /// Start of a step 12 range on the layer of `ui`; `None` unless the reveal is running, so
    /// nothing is recorded in `Waiting`, in `Finished` or in the README captures (C3).
    fn reveal_mark(&self, ui: &egui::Ui) -> Option<egui::layers::ShapeIdx> {
        (self.reveal.phase() == RevealPhase::Running)
            .then(|| reveal::next_shape_idx(ui.ctx(), ui.layer_id()))
    }

    /// Records the shapes painted on the layer of `ui` since `start` as one step 12 block.
    fn reveal_block(&mut self, ui: &egui::Ui, start: Option<egui::layers::ShapeIdx>, rect: Rect) {
        let Some(start) = start else {
            return;
        };
        let layer = ui.layer_id();
        self.reveal_blocks.push(RevealBlock {
            layer,
            start,
            end: reveal::next_shape_idx(ui.ctx(), layer),
            rect,
        });
    }

    /// Range start, top edge and available width before a centred status card.
    fn status_card_mark(&self, ui: &egui::Ui) -> (Option<egui::layers::ShapeIdx>, f32, f32) {
        (
            self.reveal_mark(ui),
            ui.cursor().min.y,
            ui.available_width(),
        )
    }

    /// Records the status card shown instead of the video as the step 12 block and the step 13
    /// glint target (N3); its rectangle follows `widgets::status_card` (420 points wide at most,
    /// centred).
    fn status_card_block(
        &mut self,
        ui: &egui::Ui,
        start: Option<egui::layers::ShapeIdx>,
        top: f32,
        avail: f32,
    ) {
        if start.is_none() {
            return;
        }
        let width = 420.0_f32.min(avail);
        let left = ui.max_rect().min.x + ((avail - width) / 2.0).max(0.0);
        let rect = Rect::from_min_max(
            Pos2::new(left, top),
            Pos2::new(left + width, ui.min_rect().max.y),
        );
        self.reveal_block(ui, start, rect);
        self.reveal_glint = Some(rect);
    }

    /// Step 12 (architect spec 2.2, owner answer Q1): each recorded block comes forward with a
    /// uniform depth scale about the window centre; nothing is transformed once the reveal is
    /// over.
    fn apply_reveal_blocks(&self, ctx: &egui::Context) {
        let phase = self.reveal.phase();
        if phase != RevealPhase::Running {
            return;
        }
        let frame = self.reveal.frame();
        let window = ctx.content_rect();
        for block in &self.reveal_blocks {
            if let Some(transform) = reveal::block_transform(phase, &frame, window, block.rect) {
                reveal::transform_block(ctx, block.layer, block.start, block.end, transform);
            }
        }
    }

    /// Holds a window close while this session's daemon pause lasts, and closes the window
    /// once the owner answered the resume question (GitHub #550, GUI-05).
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        self.pause_guard.observe_daemon(self.daemon_state());
        if ctx.input(|i| i.viewport().close_requested())
            && self.pause_guard.close_requested(self.daemon_state()) == CloseStep::Ask
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.pause_guard.take_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Renders the "Resume soos-daemon?" question shown when the window is closed after this
    /// session paused the daemon, and applies the answer (GitHub #550, GUI-05).
    fn render_close_prompt(&mut self, ctx: &egui::Context) {
        let resuming = self.pause_guard.is_resuming();
        if !self.pause_guard.is_asking() && !resuming {
            return;
        }
        let error = self.pause_guard.error().map(str::to_owned);
        let mut choice = None;
        let modal_frame = egui::Frame::new()
            .fill(theme::PALE)
            .stroke(Stroke::new(theme::STROKE_CARD, theme::BLUE))
            .corner_radius(egui::CornerRadius::same(theme::R_CARD))
            .inner_margin(egui::Margin::same(24))
            .shadow(ctx.global_style().visuals.window_shadow);
        let modal = egui::Modal::new(egui::Id::new("soos_resume_daemon_on_close"))
            .frame(modal_frame)
            .backdrop_color(Color32::from_rgba_unmultiplied(16, 24, 32, 90))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                widgets::card_title(ui, "Resume soos-daemon?");
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(CLOSE_PROMPT_TEXT)
                            .size(14.0)
                            .color(theme::INK),
                    )
                    .wrap(),
                );
                if let Some(error) = error.as_deref() {
                    ui.add_space(8.0);
                    widgets::banner(ui, BannerKind::Error, error);
                }
                if resuming {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Waiting for authorization...")
                            .size(theme::F_BODY)
                            .color(theme::INK_MUTED),
                    );
                }
                ui.add_space(16.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if ui
                            .add_enabled(
                                !resuming,
                                widgets::BrandButton::primary("Resume and close"),
                            )
                            .clicked()
                        {
                            choice = Some(CloseChoice::ResumeAndClose);
                        }
                        if ui
                            .add_enabled(
                                !resuming,
                                widgets::BrandButton::secondary("Keep paused and close"),
                            )
                            .clicked()
                        {
                            choice = Some(CloseChoice::KeepPausedAndClose);
                        }
                        if ui
                            .add_enabled(!resuming, widgets::BrandButton::secondary("Cancel"))
                            .clicked()
                        {
                            choice = Some(CloseChoice::Cancel);
                        }
                    },
                );
            });
        // Escape or a click on the backdrop keeps the window open, never closes it.
        if choice.is_none() && !resuming && modal.should_close() {
            choice = Some(CloseChoice::Cancel);
        }
        if let Some(action) = choice.and_then(|c| self.pause_guard.choose(c)) {
            if let Err(e) = self.submit_task(action) {
                self.pause_guard.submit_failed(e);
            }
        }
    }

    /// Renders the tour window (when open) and applies its events.
    fn render_tour(&mut self, ctx: &egui::Context) {
        if !self.tour.is_open() {
            return;
        }
        let busy = self.tasks.is_busy() || self.feature_runner.privileged_in_flight();
        let message = self
            .feature_message
            .as_ref()
            .map(|(text, is_error)| (text.as_str(), *is_error));
        // Face unlock, presence and the camera view show "Paused" while the daemon is
        // stopped (GitHub #550, GUI-05).
        let snapshot = self.features.with_daemon_state(self.daemon_state());
        let view = TourView {
            snapshot: &snapshot,
            loaded: self.features_loaded,
            busy,
            message,
        };
        let events = show_tour(ctx, &self.tour, &view);
        for event in events {
            match event {
                TourEvent::Next => self.tour.next(),
                TourEvent::Back => self.tour.back(),
                TourEvent::Restart => self.tour.restart(),
                TourEvent::Close => {
                    self.tour.close();
                    self.feature_message = None;
                    self.persist_tour_seen();
                }
                TourEvent::Apply(action) => {
                    if self.tasks.is_busy() || self.feature_runner.is_busy() {
                        self.feature_message = Some((
                            "Another operation is in progress; try again in a moment.".to_string(),
                            true,
                        ));
                    } else if let Err(e) = self.feature_runner.submit(action) {
                        self.feature_message = Some((e.to_string(), true));
                    } else {
                        self.feature_message = None;
                    }
                }
            }
        }
    }

    /// Applies the outcomes of finished direct-mode store mutations (non-blocking, GitHub #291).
    fn handle_store_task_outcomes(&mut self) {
        let Some(runner) = self.store_tasks.as_mut() else {
            return;
        };
        for outcome in runner.poll() {
            match outcome {
                StoreTaskOutcome::Enrolled { uid, result } => match result {
                    Ok(()) => {
                        let system = matches!(self.store, GuiStore::System(_));
                        let target = if system {
                            "the system store"
                        } else {
                            "the developer store (not used by PAM)"
                        };
                        let replaced = std::mem::take(&mut self.pending_store_replaced);
                        if system {
                            // GitHub #500: the direct system-store write is audited like
                            // `soos-enroll` (value-free journal record).
                            audit::emit(
                                &audit::AuditSink::system(),
                                &audit::TemplateAuditRecord {
                                    op: audit::TemplateAuditOp::Enroll,
                                    uid,
                                    account: self.pending_store_username.clone(),
                                    replaced,
                                    invoker_uid: audit::invoker_uid(),
                                    tool: "soos-gui",
                                },
                            );
                        }
                        let message = match self.pending_store_username.take() {
                            Some(username) => format!(
                                "User {username} (UID {uid}) enrolled successfully into {target}."
                            ),
                            None => format!("UID {uid} enrolled successfully into {target}."),
                        };
                        self.enrollment.status_message = Some((message, false));
                        self.enrollment.is_active = false;
                        self.refresh_profiles();
                    }
                    Err(e) => {
                        self.pending_store_username = None;
                        self.pending_store_replaced = false;
                        self.enrollment.status_message =
                            Some((format!("Failed to save the template: {e}"), true));
                    }
                },
                StoreTaskOutcome::Deleted { uid, result } => match result {
                    Ok(_) => {
                        self.profiles.status_message =
                            Some((format!("Template for UID {uid} removed."), false));
                        self.refresh_profiles();
                    }
                    Err(e) => {
                        self.profiles.status_message =
                            Some((format!("Failed to delete template: {e}"), true));
                    }
                },
            }
        }
    }

    /// Submits a direct-mode store mutation to the background store worker (GitHub #291).
    fn submit_store_task(&mut self, task: StoreTask) -> Result<(), String> {
        match self.store_tasks.as_mut() {
            Some(runner) => runner.submit(task).map_err(|e| e.to_string()),
            None => Err("no biometric store is available".to_string()),
        }
    }

    /// Logs camera status transitions (kind and failure count only, never frame data).
    fn track_camera_status(&mut self, status: CameraStatus) {
        if self.last_camera_status == Some(status) {
            return;
        }
        if let CameraStatus::Error { kind, failures } = status {
            tracing::warn!(%kind, failures, "camera source reported an error");
        } else {
            tracing::info!(?status, "camera source status changed");
        }
        self.last_camera_status = Some(status);
    }

    /// Renders the brand chrome (blue band, pale body), the wordmark, the tab bar, the daemon
    /// panel and the frame statistics. Returns the body content rectangle for the pages.
    fn render_header(&mut self, ui: &mut egui::Ui, latest_frame: Option<&LatestFrameData>) -> Rect {
        let full = ui.max_rect();
        let metrics = theme::Metrics::for_width(full.width());
        let band_h = theme::HEADER_H;
        header::paint_chrome(ui.painter(), full);
        let wordmark_start = self.reveal_mark(ui);

        // Wordmark, 18 points high, vertically centered in the band.
        let wordmark = Rect::from_min_size(
            Pos2::new(full.min.x + metrics.pad, full.min.y + (band_h - 18.0) / 2.0),
            Vec2::new(18.0 * 512.0 / 64.0, 18.0),
        );
        brand::paint_wordmark(ui, wordmark, theme::PALE);
        self.reveal_block(ui, wordmark_start, wordmark);
        let tabs_start = self.reveal_mark(ui);

        // Daemon panel hanging from the top edge, aligned with the right column.
        let panel = Rect::from_min_max(
            Pos2::new(full.max.x - metrics.pad - metrics.col_w, full.min.y),
            Pos2::new(full.max.x - metrics.pad, full.min.y + band_h - 3.0),
        );

        // Tabs between the wordmark and the daemon panel.
        let tabs = [
            (AppTab::LiveInspection, header::TabIcon::Search),
            (AppTab::GuidedEnrollment, header::TabIcon::Person),
            (AppTab::Profiles, header::TabIcon::Profiles),
        ];
        let tab_font = egui::FontId::proportional(theme::F_TAB);
        let label_widths: Vec<f32> = header::TAB_LABELS
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap((*label).to_owned(), tab_font.clone(), theme::INK)
                    .size()
                    .x
                    + 1.0
            })
            .collect();
        let active_index = tabs
            .iter()
            .position(|(tab, _)| *tab == self.current_tab)
            .unwrap_or(0);
        let tabs_x0 = wordmark.max.x + 34.0 * metrics.k.max(0.75);
        let layout = header::layout_tabs(&label_widths, active_index, tabs_x0, panel.min.x - 16.0);
        let spacing = if layout.iter().all(|(_, shown)| *shown)
            && layout.iter().map(|(w, _)| *w).sum::<f32>()
                >= label_widths
                    .iter()
                    .map(|w| header::tab_width(*w, header::TAB_SPACING_FULL))
                    .sum::<f32>()
        {
            header::TAB_SPACING_FULL
        } else {
            header::TAB_SPACING_TIGHT
        };
        let mut x = tabs_x0;
        let mut rects = Vec::with_capacity(tabs.len());
        for (width, show_label) in layout {
            rects.push((
                Rect::from_min_size(Pos2::new(x, full.min.y), Vec2::new(width, band_h)),
                show_label,
            ));
            x += width;
        }
        // The active-tab shape is painted first so its concave fillets never cover a neighbor's
        // icon; it slides between tabs (UI_MOTION.md G3).
        if let Some((active_rect, _)) = rects.get(active_index) {
            header::tab_pill(ui, *active_rect, active_index);
        }
        let order =
            std::iter::once(active_index).chain((0..tabs.len()).filter(|i| *i != active_index));
        for i in order {
            let (Some((tab, icon)), Some(label), Some((rect, show_label))) =
                (tabs.get(i), header::TAB_LABELS.get(i), rects.get(i))
            else {
                continue;
            };
            let active = self.current_tab == *tab;
            if header::tab(ui, *rect, label, *icon, active, *show_label, spacing).clicked() {
                self.current_tab = *tab;
            }
        }
        let tabs_rect = Rect::from_min_max(
            Pos2::new(tabs_x0, full.min.y),
            Pos2::new(x.max(tabs_x0), full.min.y + band_h),
        );
        self.reveal_block(ui, tabs_start, tabs_rect);
        let panel_start = self.reveal_mark(ui);

        // Lock-free read of the state published by the background monitor (GitHub #154).
        let daemon_state = self
            .daemon_monitor
            .as_ref()
            .map_or(DaemonState::Unknown, DaemonMonitor::state);
        // The switch is disabled while a privileged action is pending (no stacked Polkit
        // dialogs) and submits exactly the old Pause/Resume actions.
        let switch = header::DaemonSwitch::new(
            daemon_state,
            self.tasks.is_busy() || self.feature_runner.privileged_in_flight(),
        );
        // During the start-up reveal the switch is drawn undetermined, then settles into its
        // real state (step 13); `None` once the reveal is over.
        if let Some(action) =
            header::daemon_panel_with_reveal(ui, panel, &switch, self.reveal.switch_knob())
        {
            self.submit_privileged(action);
        }
        self.reveal_block(ui, panel_start, panel);
        let band_start = self.reveal_mark(ui);

        // Frame statistics (or the camera status title) in the band, left of the panel.
        let stats = if let Some(frame) = latest_frame {
            format!(
                "{:.0} FPS · {:.1} ms latency · {}×{}",
                frame.fps, frame.pipeline_latency_ms, frame.width, frame.height
            )
        } else {
            camera_status_banner(&self.camera.status()).title
        };
        let stats_galley = ui.painter().layout_no_wrap(
            stats,
            egui::FontId::proportional(theme::F_SMALL),
            theme::PALE.gamma_multiply(0.8),
        );
        // "Features" button (GitHub #379): reopens the tour on its feature overview.
        let features_rect = Rect::from_min_size(
            Pos2::new(
                panel.min.x - 20.0 - header::FEATURES_BUTTON_W,
                full.min.y + (band_h - header::FEATURES_BUTTON_H) / 2.0,
            ),
            Vec2::new(header::FEATURES_BUTTON_W, header::FEATURES_BUTTON_H),
        );
        if features_rect.min.x > x + 8.0 {
            if header::features_button(ui, features_rect).clicked() {
                self.tour.open_overview();
                self.refresh_features();
            }
        } else if ui
            .interact(
                wordmark,
                ui.id().with("band_features"),
                egui::Sense::click(),
            )
            .on_hover_text("Click for the feature tour")
            .clicked()
        {
            self.tour.open_overview();
            self.refresh_features();
        }
        let stats_right = features_rect.min.x - 16.0;
        if stats_right - stats_galley.size().x > x + 24.0 {
            let pos = Pos2::new(
                stats_right - stats_galley.size().x,
                full.min.y + (band_h - stats_galley.size().y) / 2.0,
            );
            ui.painter()
                .galley(pos, stats_galley, theme::PALE.gamma_multiply(0.8));
        } else {
            // Too narrow for the band text: keep it reachable as the wordmark tooltip.
            let text = stats_galley.text().to_owned();
            let _ = ui
                .interact(wordmark, ui.id().with("band_stats"), egui::Sense::hover())
                .on_hover_text(text);
        }
        let band_rect = Rect::from_min_max(
            Pos2::new(x, full.min.y),
            Pos2::new(panel.min.x, full.min.y + band_h),
        );
        self.reveal_block(ui, band_start, band_rect);

        theme::content_rect(full, &metrics)
    }

    /// Renders the persistent notices (developer store, daemon control result) at the top of
    /// the body.
    fn render_notices(&self, ui: &mut egui::Ui) {
        let mut shown = false;
        // A soos-remote live camera view is served (GitHub #763): always shown first, never
        // faded, while the daemon's flag is set.
        let remote_view_active = self
            .remote_view
            .as_ref()
            .is_some_and(RemoteViewMonitor::is_active);
        if let Some(notice) = remote_view_notice(remote_view_active) {
            widgets::banner(ui, BannerKind::Warning, notice);
            shown = true;
        }
        if let Some(banner) = &self.store_banner {
            // Developer mode is never silent (GitHub #156).
            widgets::banner(ui, BannerKind::Warning, banner);
            shown = true;
        }
        // The daemon result leaves with a short exit when it is cleared (UI_MOTION.md G5).
        let daemon_notice = (!self.tasks.is_busy())
            .then_some(self.daemon_message.as_ref())
            .flatten()
            .map(|(msg, is_err)| {
                let kind = if *is_err {
                    BannerKind::Error
                } else {
                    BannerKind::Success
                };
                (kind, msg.as_str())
            });
        if widgets::banner_slot(ui, egui::Id::new("soos_daemon_notice"), daemon_notice).is_some() {
            shown = true;
        }
        if shown {
            ui.add_space(theme::GAP_CARD - ui.spacing().item_spacing.y);
        }
    }

    /// The intruder alarm row (GitHub #743), shown only when the `intruder_alarm` key is true in
    /// `remote.toml`: a switch that writes the armed-state file, disabled as root.
    fn render_intruder_row(&mut self, ui: &mut egui::Ui) {
        let Some(snapshot) = self.intruder.filter(|s| s.feature_on) else {
            return;
        };
        let root = self.intruder_paths.running_as_root;
        let kill_switch = self.features.global_disabled == Some(true);
        let subtitle = row_subtitle(&snapshot, root, kill_switch);
        let armed = snapshot.armed == Some(true);
        let interactive = !root && !self.tasks.is_busy() && !self.feature_runner.is_busy();
        let mut toggled = false;
        ui.horizontal(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::new(44.0, 24.0), egui::Sense::hover());
            let response = widgets::toggle_switch(
                ui,
                rect,
                egui::Id::new("soos_intruder_alarm_switch"),
                Some(armed),
                interactive,
                None,
            );
            toggled = response.clicked();
            ui.vertical(|ui| {
                ui.strong(ROW_TITLE);
                ui.label(subtitle);
                if let Some(info) = self.intruder_threshold.as_ref() {
                    ui.label(threshold_line(info));
                }
                if let Some(error) = self.intruder_error.as_deref() {
                    ui.colored_label(theme::DANGER_TEXT, error);
                }
            });
        });
        ui.add_space(theme::GAP_CARD - ui.spacing().item_spacing.y);
        if toggled && interactive {
            if let Err(e) = self
                .feature_runner
                .submit(FeatureAction::SetIntruderAlarm(!armed))
            {
                self.feature_message = Some((e.to_string(), true));
            }
        }
    }

    /// The lock-screen eyes row (GitHub #840): a switch that writes `lock-eyes.toml` through
    /// `FeatureAction::SetLockEyes` (off the UI thread), disabled as root. Shown once the first
    /// feature refresh has probed the setting.
    fn render_lock_eyes_row(&mut self, ui: &mut egui::Ui) {
        let Some(state) = self.lock_eyes else {
            return;
        };
        let root = self.intruder_paths.running_as_root;
        let on = switch_on(state);
        let interactive = !root && !self.tasks.is_busy() && !self.feature_runner.is_busy();
        let mut toggled = false;
        ui.horizontal(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::new(44.0, 24.0), egui::Sense::hover());
            let response = widgets::toggle_switch(
                ui,
                rect,
                egui::Id::new("soos_lock_eyes_switch"),
                Some(on),
                interactive,
                None,
            );
            toggled = response.clicked();
            ui.vertical(|ui| {
                ui.strong(lock_eyes_switch::ROW_TITLE);
                ui.label(if root {
                    lock_eyes_switch::ROOT_REFUSAL
                } else {
                    lock_eyes_switch::SUBTITLE
                });
                if let Some(detail) = row_detail(state) {
                    ui.label(detail);
                }
                if !self.lock_eyes_applies {
                    // The switch stays usable: the setting applies once quickshell is installed.
                    ui.weak(lock_eyes_switch::NO_QUICKSHELL_NOTE);
                }
                if let Some(error) = self.lock_eyes_error.as_deref() {
                    ui.colored_label(theme::DANGER_TEXT, error);
                }
            });
        });
        ui.add_space(theme::GAP_CARD - ui.spacing().item_spacing.y);
        if toggled && interactive {
            if let Err(e) = self.feature_runner.submit(FeatureAction::SetLockEyes(!on)) {
                self.feature_message = Some((e.to_string(), true));
            }
        }
    }

    /// Renders Tab 1: Live camera view with authentic ONNX model overlays.
    ///
    /// Brand layout: a large rounded video panel on the left (overlay toggles float inside it so
    /// they never shrink the canvas), and a right column stacking the "Telemetry & Analysis"
    /// card, a big stat tile and the decorative star tile.
    fn render_live_inspection(&mut self, ui: &mut egui::Ui, frame: &LatestFrameData) {
        let area = ui.available_rect_before_wrap();
        let metrics = theme::Metrics::for_width(ui.ctx().content_rect().width());
        let (main, column) = metrics.split_columns(area);
        ui.allocate_rect(area, egui::Sense::hover());
        let main_start = self.reveal_mark(ui);

        // Video panel: 4:3 (frame aspect) fit, centered horizontally at the top of the main area.
        let aspect_ratio = (frame.width as f32) / (frame.height as f32);
        let rect = theme::fit_video(main, aspect_ratio);
        let painter = ui.painter_at(rect);
        let full_uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));

        if let Some(texture) = &self.video_texture {
            // 1. Paint live camera image with rounded corners
            painter.add(
                egui::epaint::RectShape::filled(
                    rect,
                    egui::CornerRadius::same(theme::R_VIDEO),
                    Color32::WHITE,
                )
                .with_texture(texture.id(), full_uv),
            );

            // Rule-of-thirds guide lines
            for t in [1.0 / 3.0, 2.0 / 3.0] {
                let x = rect.min.x + rect.width() * t;
                painter.line_segment(
                    [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                    Stroke::new(1.0, theme::GUIDE),
                );
            }

            // 2-3. Detections, PAD crop area and landmarks, from this frame only (never
            // interpolated, `Docs/UI_MOTION.md` G9).
            crate::overlay::paint_detections(
                &painter,
                rect,
                frame,
                crate::overlay::OverlayToggles {
                    bbox: self.show_bbox,
                    landmarks: self.show_landmarks,
                    pad_crop: self.show_pad_crop,
                },
            );

            // 4. Inset preview: 112x112 aligned face crop, bottom-right
            if self.show_crop_inset {
                if let Some(crop_tex) = &self.aligned_crop_texture {
                    let size = (rect.width() * 0.085).clamp(88.0, 112.0);
                    let inset_rect =
                        Rect::from_min_size(rect.max - Vec2::splat(6.0 + size), Vec2::splat(size));
                    painter.rect_filled(inset_rect.expand(3.0), 5.0, theme::INK);
                    painter.add(
                        egui::epaint::RectShape::filled(
                            inset_rect,
                            egui::CornerRadius::same(2),
                            Color32::WHITE,
                        )
                        .with_texture(crop_tex.id(), full_uv),
                    );
                    widgets::backed_text(
                        &painter,
                        Pos2::new(inset_rect.min.x - 1.0, inset_rect.min.y - 8.0),
                        egui::Align2::LEFT_BOTTOM,
                        "SFace (112×112)",
                        egui::FontId::proportional(10.0),
                        theme::INSET_LABEL,
                    );
                }
            }
        } else {
            painter.rect_filled(rect, theme::R_VIDEO, theme::INK);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Acquiring video stream...",
                egui::FontId::proportional(theme::F_PLACEHOLDER),
                theme::PALE.gamma_multiply(0.67),
            );
        }

        // 5. Overlay toggles float over the top-left of the video (never shrink the canvas).
        widgets::overlay_chips(
            ui,
            rect.shrink(12.0),
            "live_overlay_chips",
            &mut [
                ("Bounding Box (SCRFD)", &mut self.show_bbox),
                ("5 Landmarks (SCRFD)", &mut self.show_landmarks),
                ("PAD Area (MiniFASNetV2)", &mut self.show_pad_crop),
                ("Aligned Crop (112×112)", &mut self.show_crop_inset),
                ("Pose & Angles", &mut self.show_pose_stats),
            ],
        );
        // Step 12 block and step 13 glint target: the video panel (main card of this tab).
        self.reveal_block(ui, main_start, rect);
        self.reveal_glint = Some(rect);
        let column_start = self.reveal_mark(ui);

        // A match reference whose profile left the list (deleted, or a refresh that no longer
        // lists it) is cleared, so no score is computed against a template that is gone.
        if let Some(uid) = self.profiles.selected_uid {
            if !self.profiles.profiles.iter().any(|p| p.uid == uid) {
                self.profiles.selected_uid = None;
                self.match_reference_note = crate::worker::select_match_reference(
                    &self.worker_input,
                    None,
                    soos_enrollment_cli::service::MODEL_ID_EMBEDDING,
                    self.pipeline.embedding_dimension(),
                );
            }
        }

        // Right column: telemetry card, stat tile, star tile.
        let card_needed = widgets::card_needed_height(ui, "live_telemetry_card", 300.0, 0.0);
        let (card_rect, stat_rect, star_rect) =
            widgets::column_stack_card_first(column, metrics.gap_card, card_needed);
        // One non-blocking read of the live score; a poisoned lock shows no score. A score is
        // only meaningful while its profile is still listed and selected.
        let live_score = self
            .profiles
            .selected_uid
            .filter(|uid| self.profiles.profiles.iter().any(|p| p.uid == *uid))
            .and_then(|_| {
                self.worker_input
                    .live_match_score
                    .lock()
                    .ok()
                    .and_then(|guard| *guard)
            });
        let match_threshold = self.pipeline.config().match_threshold;

        // Right-column entrance on a tab change (UI_MOTION.md G4): card, stat tile, star
        // tile, staggered; drawn at rest once entered (and always with reduced motion).
        let [card_in, stat_in, star_in] = column_entrances(ui.ctx(), self.current_tab);
        let card_rect = card_rect.translate(Vec2::new(0.0, card_in.offset_y));
        let stat_rect = stat_rect.map(|r| r.translate(Vec2::new(0.0, stat_in.offset_y)));
        let star_rect = star_rect.map(|r| r.translate(Vec2::new(0.0, star_in.offset_y)));
        let daemon_paused = self.daemon_state() == DaemonState::Inactive;
        let restore = motion::push_opacity(ui, stat_in.opacity);
        if let Some(stat_rect) = stat_rect {
            if let Some(score) = live_score {
                let is_match = score >= match_threshold;
                let value = format!("{:.0}%", (score * 100.0).clamp(0.0, 100.0));
                let sub = format!("Cosine {score:.4}");
                let dot = if is_match {
                    theme::SUCCESS
                } else {
                    theme::DANGER
                };
                widgets::stat_tile(
                    ui,
                    stat_rect,
                    "Match score",
                    Some(&value),
                    Some(&sub),
                    Some(dot),
                );
            } else if let Some(pad) = &frame.pad_result {
                let value = format!("{:.0}%", pad.score * 100.0);
                let dot = if frame.pad_live {
                    theme::SUCCESS
                } else {
                    theme::DANGER
                };
                widgets::stat_tile(
                    ui,
                    stat_rect,
                    "Liveness (PAD)",
                    Some(&value),
                    None,
                    Some(dot),
                );
            } else {
                widgets::stat_tile(ui, stat_rect, "Match score", None, None, None);
            }
        }
        ui.set_opacity(restore);
        if let Some(star_rect) = star_rect {
            let restore = motion::push_opacity(ui, star_in.opacity);
            widgets::star_tile_turned(ui, star_rect, daemon_paused);
            ui.set_opacity(restore);
        }
        let restore = motion::push_opacity(ui, card_in.opacity);

        widgets::card_in_rect(ui, card_rect, "live_telemetry_card", |ui| {
            widgets::card_title(ui, "Telemetry & Analysis");

            widgets::inner_table_frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                widgets::table_row(
                    ui,
                    "Face Count:",
                    widgets::value_text(format!("{}", frame.detections.len()), theme::INK),
                );
                let det_score = frame.detections.first().map_or_else(
                    || "None".to_string(),
                    |det| format!("{:.2}%", det.score * 100.0),
                );
                widgets::table_row(
                    ui,
                    "Detection Score:",
                    widgets::value_text(det_score, theme::INK),
                );
                if let Some(pad) = &frame.pad_result {
                    let (kind, status, color) = if frame.pad_live {
                        (BannerKind::Success, "LIVE", theme::SUCCESS)
                    } else {
                        (BannerKind::Error, "SPOOF", theme::DANGER)
                    };
                    widgets::table_row_status(
                        ui,
                        "Anti-Spoof (PAD):",
                        Some(kind),
                        &format!("{status} ({:.2})", pad.score),
                        color,
                    );
                } else {
                    widgets::table_row_status(
                        ui,
                        "Anti-Spoof (PAD):",
                        None,
                        "Waiting...",
                        theme::INK_MUTED,
                    );
                }
                if let Some(pose) = &frame.pose {
                    for (label, angle) in [
                        ("Head Yaw:", pose.yaw),
                        ("Head Pitch:", pose.pitch),
                        ("Head Roll:", pose.roll),
                    ] {
                        widgets::table_row(
                            ui,
                            label,
                            widgets::value_text(format!("{angle:.1}°"), theme::INK),
                        );
                    }
                }
                widgets::table_row(
                    ui,
                    "Inference Time:",
                    widgets::value_text(format!("{:.1} ms", frame.pipeline_latency_ms), theme::INK),
                );
                // GitHub #682: the paired phone and the proximity gate (enums only), shown
                // only while the daemon publishes a proximity status.
                let tone_style = |tone| match tone {
                    RowTone::Muted => (None, theme::INK_MUTED),
                    RowTone::Good => (Some(BannerKind::Success), theme::SUCCESS),
                    RowTone::Warning => (Some(BannerKind::Warning), theme::WARN_TEXT),
                    RowTone::Bad => (Some(BannerKind::Error), theme::DANGER),
                };
                let now = std::time::Instant::now();
                let view = self.proximity.view_at(now);
                for row in shown_rows(view).into_iter().flatten() {
                    let (kind, color) = tone_style(row.tone);
                    widgets::table_row_status(ui, row.label, kind, &row.value, color);
                }
                // GitHub #817: the security key unlock mode and the lock on removal (enums
                // only), shown only while one of them is on or the daemon publishes a state.
                for row in shown_hwkey_rows(self.hwkey.view_at(now))
                    .into_iter()
                    .flatten()
                {
                    let (kind, color) = tone_style(row.tone);
                    widgets::table_row_status(ui, row.label, kind, row.value, color);
                }
                // GitHub #819 PR 4: the experimental sonar of the absence lock (enums only),
                // shown only while it is turned on or unreadable.
                if let Some(row) = shown_sonar_row(self.sonar.view_at(now)) {
                    let (kind, color) = tone_style(row.tone);
                    widgets::table_row_status(ui, row.label, kind, row.value, color);
                }
            });

            ui.add_space(18.0);
            widgets::section_title(ui, "Live 1-to-1 Match Test");
            ui.label(
                egui::RichText::new(
                    "Test real-time biometric PAM unlocking against enrolled profiles:",
                )
                .size(theme::F_SMALL)
                .color(theme::INK_MUTED),
            );

            if self.profiles.profiles.is_empty() {
                ui.label(
                    egui::RichText::new("No enrolled profiles available.")
                        .size(theme::F_BODY)
                        .color(theme::INK_MUTED),
                );
            } else {
                egui::ComboBox::from_label("Profile")
                    .width((ui.available_width() - 56.0).max(80.0))
                    .selected_text(
                        self.profiles
                            .selected_uid
                            .map(|u| format!("UID {u}"))
                            .unwrap_or_else(|| "Select Profile...".to_string()),
                    )
                    .show_ui(ui, |ui| {
                        for p in &self.profiles.profiles {
                            if ui
                                .selectable_label(
                                    self.profiles.selected_uid == Some(p.uid),
                                    format!("{} (UID {})", p.username, p.uid),
                                )
                                .clicked()
                            {
                                self.profiles.selected_uid = Some(p.uid);
                                let template =
                                    self.store.local().and_then(|s| s.get(p.uid).ok().flatten());
                                // Only a template of the loaded embedding model
                                // is a match reference (GitHub #278); a foreign
                                // or missing template clears the reference, the
                                // score and the note at once (GitHub #298).
                                self.match_reference_note = crate::worker::select_match_reference(
                                    &self.worker_input,
                                    template.as_ref(),
                                    soos_enrollment_cli::service::MODEL_ID_EMBEDDING,
                                    self.pipeline.embedding_dimension(),
                                );
                            }
                        }
                    });

                if let Some(note) = &self.match_reference_note {
                    ui.add_space(4.0);
                    widgets::banner(ui, BannerKind::Warning, note);
                }
                if let Some(score) = live_score {
                    let is_match = score >= match_threshold;
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!("Cosine Match Score: {:.4}", score))
                            .size(theme::F_BODY)
                            .color(theme::INK),
                    );

                    let bar_color = if is_match {
                        theme::SUCCESS
                    } else {
                        theme::DANGER
                    };
                    let progress = (score / 1.0).clamp(0.0, 1.0);
                    widgets::progress_bar(
                        ui,
                        progress,
                        bar_color,
                        &format!("{:.1}%", score * 100.0),
                        false,
                    );

                    let (verdict, bg, fg) = if is_match {
                        (
                            "VERDICT: PAM_SUCCESS (UNLOCKED)",
                            theme::SUCCESS_BG,
                            theme::SUCCESS_TEXT,
                        )
                    } else {
                        (
                            "VERDICT: PAM_IGNORE (LOCKED)",
                            theme::DANGER_BG,
                            theme::DANGER_TEXT,
                        )
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(12)
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(verdict)
                                    .size(theme::F_BODY)
                                    .color(fg)
                                    .strong(),
                            );
                        });
                }
            }
        });
        ui.set_opacity(restore);
        self.reveal_block(ui, column_start, column);
    }

    /// Renders Tab 2: Apple FaceID-style guided multi-step enrollment flow.
    ///
    /// Brand layout: a large rounded video panel with the oval reticle on the left, and a right
    /// column stacking the enrollment card (target, progress, step checklist, guidance, actions),
    /// a big progress stat tile and, when the height allows it, the decorative star tile.
    fn render_guided_enrollment(&mut self, ui: &mut egui::Ui, frame: &LatestFrameData) {
        let area = ui.available_rect_before_wrap();
        let metrics = theme::Metrics::for_width(ui.ctx().content_rect().width());
        let (main, column) = metrics.split_columns(area);
        ui.allocate_rect(area, egui::Sense::hover());

        // Session snapshot: one short lock per frame, never held across rendering.
        let (has_session, progress, current_step) =
            if let Ok(session_guard) = self.worker_input.enrollment_session.lock() {
                if let Some(session) = session_guard.as_ref() {
                    (true, session.progress_percent(), session.current_step())
                } else {
                    (false, 0.0, EnrollmentStep::Frontal)
                }
            } else {
                (false, 0.0, EnrollmentStep::Frontal)
            };

        // Live dynamic guidance: latest worker feedback.
        if let Ok(fb_guard) = self.worker_input.enrollment_feedback.lock() {
            if let Some(fb) = fb_guard.as_ref() {
                self.enrollment.last_feedback = Some(fb.clone());
            }
        }
        let feedback: Option<(&str, BannerKind)> =
            self.enrollment
                .last_feedback
                .as_ref()
                .map(|gui_fb| match gui_fb {
                    // GitHub #304: a multi-face frame is never sampled.
                    GuiEnrollmentFeedback::OneFaceOnly => (gui_fb.message(), BannerKind::Error),
                    GuiEnrollmentFeedback::Step(fb) => match fb {
                        EnrollmentStepFeedback::PromptCenterFace => (
                            "Please center your face inside the target frame.",
                            BannerKind::Warning,
                        ),
                        EnrollmentStepFeedback::PromptTurnLeft => (
                            "Slowly turn your head slightly to the left.",
                            BannerKind::Info,
                        ),
                        EnrollmentStepFeedback::PromptTurnRight => (
                            "Slowly turn your head slightly to the right.",
                            BannerKind::Info,
                        ),
                        EnrollmentStepFeedback::PromptTiltUp => {
                            ("Slowly tilt your head slightly upward.", BannerKind::Info)
                        }
                        EnrollmentStepFeedback::PromptHoldStill => (
                            "Hold still, capturing high-quality sample...",
                            BannerKind::Info,
                        ),
                        EnrollmentStepFeedback::SpoofDetected => {
                            ("Anti-spoof check: Live face required.", BannerKind::Error)
                        }
                        EnrollmentStepFeedback::SampleAccepted { .. } => {
                            ("Sample recorded!", BannerKind::Success)
                        }
                        EnrollmentStepFeedback::StepCompleted { .. } => (
                            "Step complete! Moving to next angle...",
                            BannerKind::Success,
                        ),
                        EnrollmentStepFeedback::AllStepsCompleted => (
                            "All angles captured! Composite template generated.",
                            BannerKind::Success,
                        ),
                        EnrollmentStepFeedback::InvalidEmbedding => (
                            "Sample rejected: invalid face features, hold still.",
                            BannerKind::Warning,
                        ),
                        EnrollmentStepFeedback::IdentityMismatch => (
                            "Sample rejected: only the enrolling user may face the camera.",
                            BannerKind::Error,
                        ),
                        EnrollmentStepFeedback::PoseOutOfRange => (
                            "Too far: rotate your head back slightly.",
                            BannerKind::Warning,
                        ),
                        EnrollmentStepFeedback::SessionAborted => (
                            "Enrollment aborted: repeated spoof detections. Cancel and restart.",
                            BannerKind::Error,
                        ),
                        EnrollmentStepFeedback::FaceQualityTooLow => (
                            "Face too small or blurred: move closer and hold still.",
                            BannerKind::Warning,
                        ),
                    },
                });

        // Main guided video panel: frame-aspect fit, centered horizontally at the top of the main area.
        let aspect_ratio = (frame.width as f32) / (frame.height as f32);
        let rect = theme::fit_video(main, aspect_ratio);
        let painter = ui.painter_at(rect);

        if let Some(texture) = &self.video_texture {
            painter.add(
                egui::epaint::RectShape::filled(
                    rect,
                    egui::CornerRadius::same(theme::R_VIDEO),
                    Color32::WHITE,
                )
                .with_texture(
                    texture.id(),
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                ),
            );

            // Guided enrollment oval reticle: pale when idle, blue while capturing, pink on a
            // rejected (error) sample, green once every angle is captured.
            let center = rect.center();
            let oval_w = rect.width() * 0.40;
            let oval_h = rect.height() * 0.60;
            let reticle_rect = Rect::from_center_size(center, Vec2::new(oval_w, oval_h));
            let rejected =
                self.enrollment.is_active && matches!(feedback, Some((_, BannerKind::Error)));
            let reticle_color = if !self.enrollment.is_active {
                None
            } else if current_step == EnrollmentStep::Completed {
                Some(theme::SUCCESS)
            } else if rejected {
                Some(theme::PINK)
            } else {
                Some(theme::BLUE)
            };
            match reticle_color {
                Some(color) => {
                    // Soft pale halo keeps the colored ring readable on any background.
                    painter.rect_stroke(
                        reticle_rect,
                        120.0,
                        Stroke::new(10.0, theme::PALE.gamma_multiply(0.35)),
                        egui::StrokeKind::Outside,
                    );
                    painter.rect_stroke(
                        reticle_rect,
                        120.0,
                        Stroke::new(4.0, color),
                        egui::StrokeKind::Outside,
                    );
                }
                None => {
                    painter.rect_stroke(
                        reticle_rect,
                        120.0,
                        Stroke::new(2.0, theme::PALE.gamma_multiply(0.67)),
                        egui::StrokeKind::Outside,
                    );
                }
            }

            // Draw guidance arrows if active
            if let Some(GuiEnrollmentFeedback::Step(fb)) = &self.enrollment.last_feedback {
                let arrow = match fb {
                    EnrollmentStepFeedback::PromptTurnLeft => Some(Vec2::new(-80.0, 0.0)),
                    EnrollmentStepFeedback::PromptTurnRight => Some(Vec2::new(80.0, 0.0)),
                    EnrollmentStepFeedback::PromptTiltUp => Some(Vec2::new(0.0, -70.0)),
                    _ => None,
                };
                if let Some(vec) = arrow {
                    painter.arrow(center, vec, Stroke::new(6.0, theme::PINK));
                }
            }

            // Caption pill: the current guidance message over the bottom of the video.
            if self.enrollment.is_active {
                if let Some((msg, _)) = feedback {
                    let font = egui::FontId::proportional(14.0);
                    let galley = painter.layout_no_wrap(msg.to_owned(), font, theme::PALE);
                    let pill_w = (galley.size().x + 36.0).min(rect.width() - 24.0);
                    let pill = Rect::from_center_size(
                        Pos2::new(rect.center().x, rect.max.y - 20.0 - 17.0),
                        Vec2::new(pill_w, 34.0),
                    );
                    painter.rect_filled(
                        pill,
                        17.0,
                        Color32::from_rgba_unmultiplied(16, 24, 32, 170),
                    );
                    painter
                        .with_clip_rect(pill.shrink2(Vec2::new(14.0, 0.0)))
                        .galley(
                            Pos2::new(
                                (pill.center().x - galley.size().x / 2.0).max(pill.min.x + 18.0),
                                pill.center().y - galley.size().y / 2.0,
                            ),
                            galley,
                            theme::PALE,
                        );
                }
            }
        } else {
            painter.rect_filled(rect, theme::R_VIDEO, theme::INK);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Acquiring video stream...",
                egui::FontId::proportional(theme::F_PLACEHOLDER),
                theme::PALE.gamma_multiply(0.67),
            );
        }

        // Fixed footer keeps Start / Cancel / Save visible without scrolling the card.
        let footer_h = if current_step == EnrollmentStep::Completed {
            80.0
        } else {
            36.0
        };
        // Right column: enrollment card, progress stat tile, star tile. Short columns use
        // compact checklist rows (hint in the tooltip) so all four steps stay visible.
        let compact_steps = column.height() < 720.0;
        let card_needed =
            widgets::card_needed_height(ui, "enrollment_card", 460.0, footer_h + 14.0);
        let (card_rect, stat_rect, star_rect) =
            widgets::column_stack_card_first(column, metrics.gap_card, card_needed);

        // Right-column entrance on a tab change (UI_MOTION.md G4): card, stat tile, star
        // tile, staggered; drawn at rest once entered (and always with reduced motion).
        let [card_in, stat_in, star_in] = column_entrances(ui.ctx(), self.current_tab);
        let card_rect = card_rect.translate(Vec2::new(0.0, card_in.offset_y));
        let stat_rect = stat_rect.map(|r| r.translate(Vec2::new(0.0, stat_in.offset_y)));
        let star_rect = star_rect.map(|r| r.translate(Vec2::new(0.0, star_in.offset_y)));
        let daemon_paused = self.daemon_state() == DaemonState::Inactive;
        let restore = motion::push_opacity(ui, stat_in.opacity);
        if let Some(stat_rect) = stat_rect {
            if has_session {
                let value = format!("{progress:.0}%");
                let sub = if current_step == EnrollmentStep::Completed {
                    "Complete".to_string()
                } else {
                    format!("Step {} of 4", (current_step as usize).min(3) + 1)
                };
                let dot = if current_step == EnrollmentStep::Completed {
                    theme::SUCCESS
                } else {
                    theme::BLUE
                };
                widgets::stat_tile(
                    ui,
                    stat_rect,
                    "Enrollment",
                    Some(&value),
                    Some(&sub),
                    Some(dot),
                );
            } else {
                widgets::stat_tile(ui, stat_rect, "Enrollment", None, Some("Not started"), None);
            }
        }
        ui.set_opacity(restore);
        if let Some(star_rect) = star_rect {
            let restore = motion::push_opacity(ui, star_in.opacity);
            widgets::star_tile_turned(ui, star_rect, daemon_paused);
            ui.set_opacity(restore);
        }
        let restore = motion::push_opacity(ui, card_in.opacity);

        let (_, footer_rect) =
            widgets::card_in_rect_with_footer(ui, card_rect, "enrollment_card", footer_h, |ui| {
                widgets::card_title(ui, "Guided Multi-Angle Enrollment");
                ui.label(
                egui::RichText::new(
                    "Captures high-quality embeddings across multiple head angles (Center, Left, \
                     Right, Up) to optimize real-time unlock accuracy.",
                )
                .size(theme::F_SMALL)
                .color(theme::INK_MUTED),
            );
                ui.add_space(12.0);

                // Target account (GitHub #547): the username is the only input; the UID is
                // resolved from the account database and shown read-only.
                ui.label(
                    egui::RichText::new("Account to enroll")
                        .size(theme::F_SMALL)
                        .color(theme::INK_MUTED),
                );
                let field_w = ui.available_width();
                let edited = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.enrollment.target_username)
                            .desired_width(field_w)
                            .margin(egui::Margin::symmetric(10, 7))
                            .text_color(theme::INK),
                    )
                    .changed();
                if edited {
                    self.enrollment.replacement_armed = None;
                }
                let (resolved_line, resolved_ok) = match self.resolved_target() {
                    Ok(target) => (
                        format!("Template for {} (UID {})", target.username, target.uid),
                        true,
                    ),
                    Err(e) => (e.to_string(), false),
                };
                ui.label(
                    egui::RichText::new(resolved_line)
                        .size(theme::F_SMALL)
                        .color(if resolved_ok {
                            theme::INK_MUTED
                        } else {
                            theme::DANGER
                        }),
                );

                ui.add_space(14.0);

                // Progress meter
                ui.label(
                    egui::RichText::new(format!("Enrollment Progress: {:.0}%", progress))
                        .size(theme::F_BODY)
                        .color(theme::INK),
                );
                // Custom bar: no fill at 0 % and a label that stays readable at every value.
                widgets::progress_bar(
                    ui,
                    progress / 100.0,
                    theme::BLUE,
                    &format!("{:.0}%", progress),
                    self.enrollment.is_active,
                );

                ui.add_space(12.0);

                // Step checklist: done (green check), in progress (blue), waiting (hollow ring).
                widgets::inner_table_frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let steps = [
                        ("1. Frontal Pose", "Look straight", EnrollmentStep::Frontal),
                        (
                            "2. Turn Left",
                            "Slowly turn head left",
                            EnrollmentStep::TurnLeft,
                        ),
                        (
                            "3. Turn Right",
                            "Slowly turn head right",
                            EnrollmentStep::TurnRight,
                        ),
                        ("4. Tilt Up", "Slowly tilt head up", EnrollmentStep::TiltUp),
                    ];
                    let rows: Vec<(&str, &str, widgets::StepStatus)> = steps
                        .iter()
                        .map(|(name, hint, step)| {
                            let status = if !has_session {
                                widgets::StepStatus::Waiting
                            } else if current_step == EnrollmentStep::Completed
                                || (current_step as usize) > (*step as usize)
                            {
                                widgets::StepStatus::Done
                            } else if current_step == *step {
                                widgets::StepStatus::InProgress
                            } else {
                                widgets::StepStatus::Waiting
                            };
                            (*name, *hint, status)
                        })
                        .collect();
                    widgets::step_list(ui, &rows, compact_steps);
                });

                ui.add_space(12.0);

                if let Some((msg, kind)) = feedback {
                    widgets::banner(ui, kind, msg);
                    ui.add_space(12.0);
                }

                if let Some((msg, is_err)) = &self.enrollment.status_message {
                    ui.add_space(10.0);
                    let kind = if *is_err {
                        BannerKind::Error
                    } else {
                        BannerKind::Success
                    };
                    widgets::banner(ui, kind, msg);
                }
            });
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
            // Action controls
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                if !self.enrollment.is_active {
                    if ui
                        .add(
                            widgets::BrandButton::primary("▶ Start Guided Enrollment").full_width(),
                        )
                        .clicked()
                    {
                        self.enrollment.is_active = true;
                        if let Ok(mut session_guard) = self.worker_input.enrollment_session.lock() {
                            *session_guard = Some(crate::worker::new_guided_enrollment_session());
                        }
                    }
                } else if ui
                    .add(widgets::BrandButton::secondary("⏹ Cancel").full_width())
                    .clicked()
                {
                    self.enrollment.is_active = false;
                    if let Ok(mut session_guard) = self.worker_input.enrollment_session.lock() {
                        *session_guard = None;
                    }
                }

                if current_step == EnrollmentStep::Completed {
                    let label = if self.enrollment.replacement_armed.is_some() {
                        "⚠ Replace the Existing Template"
                    } else {
                        "💾 Save & Encrypt Biometric Template"
                    };
                    if ui
                        .add(widgets::BrandButton::primary(label).full_width())
                        .clicked()
                    {
                        self.save_enrollment();
                    }
                }
            });
        });
        ui.set_opacity(restore);
    }

    /// Resolution of the Username field, cached until the field changes (GitHub #547).
    fn resolved_target(&mut self) -> Result<EnrollmentTarget, EnrollmentTargetError> {
        let field = self.enrollment.target_username.clone();
        match &self.enrollment.resolved_target {
            Some((cached, result)) if *cached == field => result.clone(),
            _ => {
                let result = resolve_enrollment_target(&field, &system_uid_of);
                self.enrollment.resolved_target = Some((field, result.clone()));
                result
            }
        }
    }

    /// Saves the fused template for the account typed in the Username field (GitHub #547).
    ///
    /// The UID is resolved from the name at this point. A template already listed for that
    /// UID is replaced only on a second, explicit click (the button then reads "Replace").
    fn save_enrollment(&mut self) {
        // The cache is bypassed: the account is resolved again at Save time.
        self.enrollment.resolved_target = None;
        let target = match self
            .resolved_target()
            .and_then(|target| require_primary_name(&target, &system_name_of).map(|()| target))
        {
            Ok(target) => target,
            Err(e) => {
                self.enrollment.status_message = Some((format!("Cannot save: {e}"), true));
                return;
            }
        };
        let enrolled: Vec<u32> = self.profiles.profiles.iter().map(|p| p.uid).collect();
        // Before the Profiles tab was opened in Polkit mode the list is unknown: the target
        // may already have a template, so the first Save warns (GitHub #553 keeps #547).
        let listed = self.profiles_load.is_listed();
        if save_needs_confirmation(
            target.uid,
            listed.then_some(enrolled.as_slice()),
            self.enrollment.replacement_armed,
        ) {
            self.enrollment.replacement_armed = Some(target.uid);
            let message = if listed {
                format!(
                    "{} (UID {}) already has a face template. Check that {} is the person \
                     in front of the camera, then click \"Replace\" to overwrite it.",
                    target.username, target.uid, target.username
                )
            } else {
                format!(
                    "The enrolled profiles are not loaded yet, so {} (UID {}) may already have \
                     a face template. Check that {} is the person in front of the camera, then \
                     click \"Replace\" to save (an existing template is overwritten).",
                    target.username, target.uid, target.username
                )
            };
            self.enrollment.status_message = Some((message, true));
            return;
        }
        let replacing = enrolled.contains(&target.uid);

        // A fusion error (inconsistent or invalid samples, GitHub #183) is surfaced instead
        // of silently ignoring the Save click.
        let fused_opt = match self.worker_input.enrollment_session.lock() {
            Ok(session_guard) => match session_guard
                .as_ref()
                .map(|session| session.compute_composite_embedding())
            {
                Some(Ok(embedding)) => Some(embedding),
                Some(Err(e)) => {
                    self.enrollment.status_message =
                        Some((format!("Cannot build the template: {e}"), true));
                    None
                }
                None => None,
            },
            Err(_) => None,
        };
        let Some(fused_embedding) = fused_opt else {
            return;
        };

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let res = BiometricTemplate::new(
            target.uid,
            soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
            soos_enrollment_cli::service::EMBEDDING_MODEL_VERSION.to_string(),
            timestamp,
            fused_embedding.clone(),
        )
        .and_then(|template| template.with_account(target.username.clone()))
        // The pipeline refused every picture without colour, unless a developer allowed them.
        // An RGB24 picture is taken as colour without a check (spec colour_camera_only section 9).
        .map(|template| template.with_colour_camera(!self.pipeline.config().allow_monochrome));
        let template = match res {
            Ok(template) => template,
            Err(e) => {
                self.enrollment.status_message =
                    Some((format!("Template creation error: {e}"), true));
                return;
            }
        };

        if self.store.uses_polkit() {
            // The embedding is piped to `pkexec soos-enroll import --file -` off the UI
            // thread; no local copy and no temporary file (GitHub #154 / #156). The
            // privileged helper binds the template to the account of the UID itself.
            drop(template);
            let action = PrivilegedAction::ImportTemplate {
                uid: target.uid,
                embedding: fused_embedding,
            };
            match self.submit_task(action) {
                Ok(()) => {
                    self.pending_store_username = Some(target.username);
                    self.enrollment.replacement_armed = None;
                    self.enrollment.status_message = Some((
                        "Importing template into the system store; answer the Polkit prompt..."
                            .to_string(),
                        false,
                    ));
                }
                Err(e) => {
                    self.enrollment.status_message =
                        Some((format!("Cannot import template: {e}"), true));
                }
            }
        } else {
            // The store write may wait for the store lock held by `soos-enroll`: it runs on
            // the store worker and its outcome arrives in `handle_store_task_outcomes`
            // (GitHub #291).
            match self.submit_store_task(StoreTask::Enroll(template)) {
                Ok(()) => {
                    self.pending_store_username = Some(target.username);
                    self.pending_store_replaced = replacing;
                    self.enrollment.replacement_armed = None;
                    self.enrollment.status_message =
                        Some(("Saving the template...".to_string(), false));
                }
                Err(e) => {
                    self.enrollment.status_message =
                        Some((format!("Cannot save the template: {e}"), true));
                }
            }
        }
    }

    /// Renders Tab 3: Enrolled profiles and template deletion.
    fn render_profiles(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        let metrics = theme::Metrics::for_width(ui.ctx().content_rect().width());
        let (main, column) = metrics.split_columns(area);
        ui.allocate_rect(area, egui::Sense::hover());

        // Right column: template count tile, then the decorative star filling the rest of the
        // height, so the column ends level with the main card.
        let tile = column.width();
        let (stat_h, star) = widgets::profiles_column(column.height(), tile, metrics.gap_card);
        let stat = Rect::from_min_size(column.min, Vec2::new(tile, stat_h));
        // Entrance on a tab change (UI_MOTION.md G4): main card, stat tile, star tile.
        let [card_in, stat_in, star_in] = column_entrances(ui.ctx(), self.current_tab);
        let daemon_paused = self.daemon_state() == DaemonState::Inactive;
        // Polkit mode keeps no local copy: an empty list there means "not loaded yet".
        let count = (!(self.profiles.profiles.is_empty() && self.store.uses_polkit()))
            .then(|| self.profiles.profiles.len().to_string());
        let restore = motion::push_opacity(ui, stat_in.opacity);
        widgets::stat_tile(
            ui,
            stat.translate(Vec2::new(0.0, stat_in.offset_y)),
            "TEMPLATES",
            count.as_deref(),
            Some("AES-256-GCM at rest"),
            None,
        );
        ui.set_opacity(restore);
        if let Some(star_h) = star {
            let star = Rect::from_min_size(
                Pos2::new(column.min.x, stat.max.y + metrics.gap_card),
                Vec2::new(tile, star_h),
            );
            let restore = motion::push_opacity(ui, star_in.opacity);
            widgets::star_tile_turned(
                ui,
                star.translate(Vec2::new(0.0, star_in.offset_y)),
                daemon_paused,
            );
            ui.set_opacity(restore);
        }

        // Main card hosting the title row, the store notice and the profiles table.
        let main = main.translate(Vec2::new(0.0, card_in.offset_y));
        let restore = motion::push_opacity(ui, card_in.opacity);
        ui.painter().rect(
            main,
            egui::CornerRadius::same(theme::R_CARD),
            theme::PALE,
            Stroke::new(theme::STROKE_CARD, theme::BLUE),
            egui::StrokeKind::Inside,
        );
        let inner = Rect::from_min_max(
            main.min + Vec2::new(24.0, 20.0),
            Pos2::new(
                (main.max.x - 24.0).max(main.min.x + 24.0),
                (main.max.y - 20.0).max(main.min.y + 20.0),
            ),
        );
        let (notice_kind, notice) = match &self.store {
            GuiStore::Polkit => (
                BannerKind::Info,
                "System store (Polkit): templates live in the root-protected store used by PAM. \
                 Listing and deleting them asks for administrator authorization.",
            ),
            GuiStore::System(_) => (
                BannerKind::Info,
                "System store: templates live in the root-protected store used by PAM.",
            ),
            GuiStore::Developer { .. } => (
                BannerKind::Warning,
                "Developer store: templates listed here are NOT used by PAM.",
            ),
        };

        let mut refresh = false;
        let mut uid_to_delete = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            // Title row: left-aligned faux-bold title, Refresh on the right.
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(width, 38.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(Vec2::new(width, 38.0));
                    let title = "Enrolled Biometric Profiles";
                    let font = egui::FontId::proportional(theme::F_CARD_TITLE);
                    let title_w = ui
                        .painter()
                        .layout_no_wrap(title.to_owned(), font.clone(), theme::INK)
                        .size()
                        .x
                        + 2.0;
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(title_w.min((width - 140.0).max(0.0)), 26.0),
                        egui::Sense::hover(),
                    );
                    theme::paint_faux_bold(
                        &ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())),
                        rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        title,
                        font,
                        theme::INK,
                        2,
                        0.6,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(widgets::BrandButton::secondary("🔄 Refresh"))
                            .clicked()
                        {
                            refresh = true;
                        }
                    });
                },
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Biometric templates stored securely on disk, encrypted with AES-256-GCM. \
                         Deleting a template overwrites and removes it (best effort; see Docs).",
                    )
                    .size(theme::F_SMALL)
                    .color(theme::INK_MUTED),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            widgets::banner(ui, notice_kind, notice);
            ui.add_space(16.0);

            egui::ScrollArea::vertical()
                .id_salt("profiles_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 4.0).max(0.0));
                    if self.profiles.profiles.is_empty() {
                        if Self::render_profiles_empty_state(ui, self.store.uses_polkit()) {
                            refresh = true;
                        }
                    } else {
                        uid_to_delete = Self::render_profiles_table(ui, &self.profiles.profiles);
                    }

                    if let Some((msg, is_err)) = &self.profiles.status_message {
                        ui.add_space(12.0);
                        let kind = if *is_err {
                            BannerKind::Error
                        } else {
                            BannerKind::Success
                        };
                        widgets::banner(ui, kind, msg);
                    }
                });
        });
        ui.set_opacity(restore);

        if refresh {
            self.refresh_profiles();
        }
        if let Some(uid) = uid_to_delete {
            self.profiles.confirm_delete_uid = Some(uid);
        }

        // Confirmation modal (two-step delete), only reachable from a non-empty table.
        if self.profiles.profiles.is_empty() {
            return;
        }
        if let Some(uid) = self.profiles.confirm_delete_uid {
            // A real modal: the backdrop dims the page and absorbs every click behind it, so
            // no other row, tab or the daemon switch can be used while the question is open.
            let modal_frame = egui::Frame::new()
                .fill(theme::PALE)
                .stroke(Stroke::new(theme::STROKE_CARD, theme::BLUE))
                .corner_radius(egui::CornerRadius::same(theme::R_CARD))
                .inner_margin(egui::Margin::same(24))
                .shadow(ui.visuals().window_shadow);
            let question =
                format!("Are you sure you want to delete the biometric template for UID {uid}?");
            let mut confirmed = false;
            let mut cancelled = false;
            let modal = egui::Modal::new(egui::Id::new("Confirm Deletion"))
                .frame(modal_frame)
                .backdrop_color(Color32::from_rgba_unmultiplied(16, 24, 32, 90))
                .show(ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    widgets::card_title(ui, "Confirm Deletion");
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(question.as_str())
                                .size(14.0)
                                .color(theme::INK),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("This operation cannot be undone.")
                            .size(theme::F_BODY)
                            .color(theme::DANGER_TEXT),
                    );
                    ui.add_space(16.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 36.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            confirmed = ui
                                .add(widgets::BrandButton::danger("Yes, Delete Template"))
                                .clicked();
                            cancelled = ui.add(widgets::BrandButton::secondary("Cancel")).clicked();
                        },
                    );
                });
            // Escape or a click on the backdrop is a Cancel, never a confirmation.
            if !confirmed && modal.should_close() {
                cancelled = true;
            }
            if confirmed {
                if self.store.uses_polkit() {
                    // Runs off the UI thread; the outcome arrives in
                    // `handle_task_outcomes` (GitHub #154).
                    if let Err(e) = self.submit_task(PrivilegedAction::DeleteTemplate { uid }) {
                        self.profiles.status_message =
                            Some((format!("Cannot delete template for UID {uid}: {e}"), true));
                    }
                } else if let Err(e) = self.submit_store_task(StoreTask::Delete { uid }) {
                    // The deletion runs on the store worker; its outcome
                    // arrives in `handle_store_task_outcomes` (GitHub #291).
                    self.profiles.status_message =
                        Some((format!("Cannot delete template: {e}"), true));
                }
                self.profiles.confirm_delete_uid = None;
            }
            if cancelled {
                self.profiles.confirm_delete_uid = None;
            }
        }
    }

    /// Empty profiles state: star mark, message and (Polkit mode) the load button.
    ///
    /// Returns `true` when the user asked to load the profiles.
    fn render_profiles_empty_state(ui: &mut egui::Ui, uses_polkit: bool) -> bool {
        let mut load = false;
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            let (star, _) = ui.allocate_exact_size(Vec2::splat(72.0), egui::Sense::hover());
            brand::paint_star(ui, star, theme::BLUE);
            ui.add_space(16.0);
            ui.label(
                egui::RichText::new("No biometric templates currently loaded.")
                    .size(theme::F_SECTION)
                    .color(theme::INK),
            );
            ui.add_space(6.0);
            if uses_polkit {
                ui.label(
                    egui::RichText::new(
                        "Click below to query the root-protected system biometric store via Polkit:",
                    )
                    .size(theme::F_BODY)
                    .color(theme::INK_MUTED),
                );
                ui.add_space(12.0);
                if ui
                    .add(widgets::BrandButton::primary(
                        "🔑 Load Profiles via System Authorization",
                    ))
                    .clicked()
                {
                    load = true;
                }
            } else {
                ui.label(
                    egui::RichText::new("No biometric templates currently enrolled on this system.")
                        .size(theme::F_BODY)
                        .color(theme::INK_MUTED),
                );
            }
        });
        load
    }

    /// Profiles table: blue header row, 40-point body rows with a separator and hover tint,
    /// and a danger-outline Delete button per row. Returns the UID whose Delete was clicked.
    fn render_profiles_table(ui: &mut egui::Ui, profiles: &[EnrolledUserSummary]) -> Option<u32> {
        const HEADERS: [&str; 7] = [
            "UID",
            "Username",
            "Model ID",
            "Version",
            "Timestamp",
            "Dim",
            "Actions",
        ];
        // Relative column widths; the Actions column keeps a fixed width for its button.
        const WEIGHTS: [f32; 6] = [60.0, 150.0, 190.0, 76.0, 112.0, 50.0];
        const ACTIONS_W: f32 = 104.0;
        const PAD_X: f32 = 14.0;
        const HEADER_H: f32 = 36.0;
        const ROW_H: f32 = 40.0;

        let mut uid_to_delete = None;
        egui::Frame::new()
            .fill(theme::PALE_2)
            .corner_radius(egui::CornerRadius::same(theme::R_TABLE))
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.set_width(width);
                let flexible = (width - ACTIONS_W - 2.0 * PAD_X).max(0.0);
                let total: f32 = WEIGHTS.iter().sum();
                let mut widths: Vec<f32> = WEIGHTS.iter().map(|w| flexible * w / total).collect();
                widths.push(ACTIONS_W);

                // Text clip of a cell: a small right gutter, a little slack on the left so the
                // first glyph's side bearing is never cut.
                let cell_clip = |cell: &Rect| -> Rect {
                    Rect::from_min_max(
                        Pos2::new(cell.min.x - 2.0, cell.min.y),
                        Pos2::new((cell.max.x - 8.0).max(cell.min.x), cell.max.y),
                    )
                };
                let columns = |row: Rect| -> Vec<Rect> {
                    let mut x = row.min.x + PAD_X;
                    widths
                        .iter()
                        .map(|w| {
                            let cell = Rect::from_min_max(
                                Pos2::new(x, row.min.y),
                                Pos2::new(x + w, row.max.y),
                            );
                            x += w;
                            cell
                        })
                        .collect()
                };

                // Header row.
                let (header, _) =
                    ui.allocate_exact_size(Vec2::new(width, HEADER_H), egui::Sense::hover());
                ui.painter().rect_filled(
                    header,
                    egui::CornerRadius {
                        nw: theme::R_TABLE,
                        ne: theme::R_TABLE,
                        sw: 0,
                        se: 0,
                    },
                    theme::BLUE,
                );
                let header_font = egui::FontId::proportional(theme::F_SMALL);
                for (cell, text) in columns(header).iter().zip(HEADERS) {
                    theme::paint_faux_bold(
                        &ui.painter()
                            .with_clip_rect(cell_clip(cell).intersect(ui.clip_rect())),
                        cell.left_center(),
                        egui::Align2::LEFT_CENTER,
                        &text.to_uppercase(),
                        header_font.clone(),
                        theme::PALE,
                        2,
                        0.5,
                    );
                }

                // Body rows.
                let body_font = egui::FontId::proportional(theme::F_BODY);
                for (index, p) in profiles.iter().enumerate() {
                    let (row, _) =
                        ui.allocate_exact_size(Vec2::new(width, ROW_H), egui::Sense::hover());
                    if ui.rect_contains_pointer(row) {
                        ui.painter().rect_filled(row, 0.0, theme::PALE_3);
                    }
                    if index > 0 {
                        ui.painter().hline(
                            row.x_range().shrink(8.0),
                            row.min.y,
                            Stroke::new(1.0, theme::LINE),
                        );
                    }
                    let values = [
                        p.uid.to_string(),
                        p.username.clone(),
                        p.model_id.clone(),
                        p.model_version.clone(),
                        p.enrollment_timestamp.to_string(),
                        p.embedding_dim.to_string(),
                    ];
                    let cells = columns(row);
                    for (cell, value) in cells.iter().zip(values) {
                        let clip = cell_clip(cell).intersect(ui.clip_rect());
                        ui.painter().with_clip_rect(clip).text(
                            cell.left_center(),
                            egui::Align2::LEFT_CENTER,
                            value,
                            body_font.clone(),
                            theme::INK,
                        );
                    }
                    if let Some(actions) = cells.last() {
                        let clicked = ui
                            .scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(*actions)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                |ui| ui.add(widgets::BrandButton::danger_outline("🗑 Delete")),
                            )
                            .inner
                            .clicked();
                        if clicked {
                            uid_to_delete = Some(p.uid);
                        }
                    }
                }
                ui.add_space(4.0);
            });
        uid_to_delete
    }
}

impl eframe::App for SoosApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Non-blocking poll of the reduced-motion source; installs a changed preference.
        let (prefs, pending) = self.motion.apply(&ctx);
        // Start-up brand reveal (GitHub #709): strips the input the app must not see while it
        // runs, starts or cancels once the preference resolves. The app below is built exactly
        // as without it (security truth first, `Docs/UI_MOTION.md` 12.1).
        self.reveal.begin_frame(&ctx, prefs, pending);
        self.reveal_blocks.clear();
        self.reveal_glint = None;

        // Apply finished background privileged operations without blocking (GitHub #154).
        self.handle_task_outcomes();
        self.handle_store_task_outcomes();
        self.handle_feature_outcomes();
        // Profiles are listed on the first open of their tab, never at start-up (GitHub #553).
        let profiles_shown = self.current_tab == AppTab::Profiles;
        if self.profiles_load.take_first_open(profiles_shown) {
            self.refresh_profiles();
        }
        self.handle_close_request(&ctx);
        self.sync_camera_source_generation();
        let camera_notice = self.current_camera_notice();
        let camera_status = self.camera.status();
        self.track_camera_status(camera_status);

        // Read latest video frame from worker
        let latest = self.latest_frame_slot.load();
        if let Some(frame_data) = latest.as_ref() {
            if frame_data.sequence != self.last_rendered_seq {
                self.last_rendered_seq = frame_data.sequence;

                // Update main camera video texture
                let color_img = egui::ColorImage::from_rgb(
                    [frame_data.width as usize, frame_data.height as usize],
                    &frame_data.rgb,
                );
                self.video_texture =
                    Some(ctx.load_texture("video_frame", color_img, egui::TextureOptions::LINEAR));

                // Update 112x112 aligned face crop texture if available
                if let Some(crop_rgb) = &frame_data.aligned_crop {
                    let crop_img = egui::ColorImage::from_rgb([112, 112], crop_rgb);
                    self.aligned_crop_texture = Some(ctx.load_texture(
                        "aligned_crop",
                        crop_img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }

        let frame_ref = latest.as_deref();
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let content = self.render_header(ui, frame_ref);
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                self.render_notices(ui);
                self.render_intruder_row(ui);
                self.render_lock_eyes_row(ui);

                if let Some(frame) = frame_ref {
                    match self.current_tab {
                        AppTab::LiveInspection => self.render_live_inspection(ui, frame),
                        AppTab::GuidedEnrollment => {
                            let start = self.reveal_mark(ui);
                            self.render_guided_enrollment(ui, frame);
                            self.reveal_block(ui, start, content);
                        }
                        AppTab::Profiles => {
                            let start = self.reveal_mark(ui);
                            self.render_profiles(ui);
                            self.reveal_block(ui, start, content);
                        }
                    }
                } else if let Some(notice) = camera_notice.as_deref() {
                    ui.add_space(60.0);
                    let (start, top, avail) = self.status_card_mark(ui);
                    widgets::status_card(ui, |ui| {
                        widgets::card_title(ui, "Camera unavailable");
                        widgets::banner(ui, BannerKind::Warning, notice);
                    });
                    self.status_card_block(ui, start, top, avail);
                } else {
                    // Distinct, actionable camera state instead of a generic spinner (GitHub #155).
                    ui.add_space(60.0);
                    let (start, top, avail) = self.status_card_mark(ui);
                    render_status_banner(ui, &camera_status_banner(&camera_status));
                    self.status_card_block(ui, start, top, avail);
                }
            });
        });
        self.apply_reveal_blocks(&ctx);
        self.render_tour(&ctx);
        self.render_close_prompt(&ctx);
        self.reveal.paint(
            &ctx,
            &RevealLayout {
                glint_target: self.reveal_glint,
            },
        );
    }
}

/// Entrances of the three right-column elements (card, stat tile, star tile) of `tab`, in
/// stagger order (`Docs/UI_MOTION.md` G4). Each tab has its own ids, so a tab change enters
/// the new tab's column while a refresh of the same tab never replays it.
fn column_entrances(ctx: &egui::Context, tab: AppTab) -> [motion::Entrance; 3] {
    let tab_index: u8 = match tab {
        AppTab::LiveInspection => 0,
        AppTab::GuidedEnrollment => 1,
        AppTab::Profiles => 2,
    };
    [0_usize, 1, 2].map(|slot| {
        motion::entrance(
            ctx,
            egui::Id::new(("soos_column_entrance", tab_index, slot)),
            slot,
        )
    })
}

/// Text of the question shown when the window is closed while this session paused the daemon
/// (GitHub #550, GUI-05).
const CLOSE_PROMPT_TEXT: &str = "You paused soos-daemon from this window, or a pause is still \
     waiting for authorization. It stays stopped after this app closes, until the next boot or a \
     manual start: face unlock, presence auto-unlock, failed-password evidence and the phone \
     camera view stay off until then.";

/// Success message of a feature change.
fn applied_message(action: FeatureAction) -> String {
    use crate::feature_control::{RemoteSwitch, SystemFlag};
    let (feature, on) = match action {
        FeatureAction::Refresh => return "Feature states refreshed.".to_string(),
        FeatureAction::SetSystemFlag { flag, present } => (
            match flag {
                SystemFlag::Global => Feature::FaceUnlock,
                SystemFlag::Presence => Feature::PresenceUnlock,
            },
            !present,
        ),
        FeatureAction::SetCompanion { enabled } => (Feature::PhoneCompanion, enabled),
        FeatureAction::DisableRemote(switch) => (
            match switch {
                RemoteSwitch::Unlock => Feature::RemoteUnlock,
                RemoteSwitch::Funnel => Feature::InternetAccess,
                RemoteSwitch::Push => Feature::PushAlerts,
                RemoteSwitch::CameraView => Feature::CameraView,
                RemoteSwitch::OfflineAlerts => Feature::OfflineAlerts,
            },
            false,
        ),
        FeatureAction::SetNetworkLock { installed } => (Feature::WifiLock, installed),
        FeatureAction::SetIntruderAlarm(armed) => {
            return if armed {
                "Intruder alarm armed.".to_string()
            } else {
                "Intruder alarm disarmed.".to_string()
            };
        }
        FeatureAction::SetLockEyes(enabled) => {
            return if enabled {
                "Lock-screen eyes are on.".to_string()
            } else {
                "Lock-screen eyes are off.".to_string()
            };
        }
    };
    format!(
        "{} is now {}.",
        feature.title(),
        if on { "on" } else { "off" }
    )
}

impl Drop for SoosApp {
    fn drop(&mut self) {
        self.worker_running.store(false, Ordering::Release);
    }
}
