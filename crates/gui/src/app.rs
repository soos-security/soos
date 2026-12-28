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
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwapOption;
use eframe::egui;
use soos_biometric_store::BiometricTemplate;
use soos_camera_v4l::{CameraManager, CameraStatus};
use soos_enrollment_cli::audit;
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_settings::Value;
use soos_vision::VisionPipeline;

use crate::camera_mode::CameraMode;
use crate::camera_source::{
    CameraSourceBackend, CameraSourceSupervisor, HandoverExecutor, HandoverSlot, SwitchableCamera,
};
use crate::daemon_control::{DaemonMonitor, DaemonState, SystemctlProbe, DAEMON_POLL_INTERVAL};
use crate::daemon_pause::{CloseChoice, CloseStep, DaemonPauseGuard};
use crate::draft::Draft;
use crate::enrollment_target::{
    require_primary_name, resolve_enrollment_target, system_name_of, system_uid_of,
    EnrollmentTarget, EnrollmentTargetError,
};
use crate::feature_control::{
    FeatureAction, FeaturePaths, FeatureRunner, SystemFeatureExecutor, SystemProgramRunner,
};
use crate::hwkey_status::{shown_hwkey_rows, HwkeyPoll};
use crate::interface::camera::{card, Absence, Card};
use crate::interface::controls::{self, Kind};
use crate::interface::dialogs::{self, Question};
use crate::interface::enrollment;
use crate::interface::feed::Feed;
use crate::interface::grid::{Grid, Unit};
use crate::interface::head::Head;
use crate::interface::live::{self, Comparison, Layers};
use crate::interface::shell::{self, Face, Fondu, Message, Notice, Page, Service, Shared, Veil};
use crate::interface::stage::Stage;
use crate::interface::tour::{show_tour, TourEvent, TourView};
use crate::interface::Ask;
use crate::interface::{phone, profiles, settings};
use crate::intruder_switch::{IntruderSnapshot, SUBTITLE_FLASHING};
use crate::local_time::{Zone, ZONE_FILE};
use crate::motion::{self, portal::PortalReader, MotionControl, MotionPrefs};
use crate::onboarding::{
    should_show_tour, tour_state_path, FeatureSnapshot, Tour, TourLoad, TourStore,
};
use crate::own_settings::{Asked, Waiting};
use crate::phone_link::{Companion, PhoneLink, SystemCompanion};
use crate::phones::{PhoneChange, Print};
use crate::preferences::{Preferences, PreferencesStore};
use crate::privileged::{
    PkexecExecutor, PrivilegedAction, PrivilegedOutcome, TaskRunner, NOT_ALLOWED,
    NO_PASSWORD_WINDOW, PASSWORD_NOT_GIVEN,
};
use crate::profiles_load::{save_needs_confirmation, ProfilesLoadGate};
use crate::proximity_status::{shown_rows, ProximityPoll, StatusRow, PROXIMITY_RUNTIME_DIR};
use crate::remote_view::{remote_view_notice, RemoteViewMonitor};
use crate::reveal::{RevealDriver, RevealPhase};
use crate::settings_state::{Reader, Reading, Sheet};
use crate::sonar_status::{shown_sonar_row, SonarPoll};
use crate::state::{EnrollmentGuiState, EnrollmentPhase, LatestFrameData, ProfilesGuiState};
use crate::store_mode::GuiStore;
use crate::store_tasks::{StoreTask, StoreTaskOutcome, StoreTaskRunner};
use crate::theme;
use crate::thresholds::{thresholds_changed, CHANGED_THRESHOLDS, DEFAULT_THRESHOLDS};
use crate::worker::{spawn_vision_worker, WorkerSharedInput};

mod settings_page;

/// Synthetic README capture scenes (dev-only `readme-capture` feature, GitHub #381).
#[cfg(feature = "readme-capture")]
pub mod capture;
#[cfg(all(test, feature = "readme-capture"))]
mod tests;

/// The pages of the window, in the order of their tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppTab {
    /// What the camera sees, and why a face is accepted or refused.
    LiveInspection,
    /// The guided enrolment of a face, in four angles.
    GuidedEnrollment,
    /// The enrolled people: list, details, delete.
    Profiles,
    /// Everything that can be changed.
    Settings,
}

impl AppTab {
    /// Whether the page shows the camera. On the others the analysis stops.
    const fn shows_camera(self) -> bool {
        matches!(self, Self::LiveInspection | Self::GuidedEnrollment)
    }
}

/// The notice of an action that failed.
struct Failure {
    text: String,
    /// The action it speaks of, when it is one: the same action, done, removes the notice.
    ask: Option<Ask>,
}

impl Failure {
    const fn of(text: String, ask: Option<Ask>) -> Self {
        Self { text, ask }
    }
}

/// The primary SOOS GUI application state.
pub struct SoosApp {
    current_tab: AppTab,
    /// Store backing this session (system, Polkit-only or explicit developer store).
    store: GuiStore,
    /// Persistent developer-mode warning shown on every frame (GitHub #156).
    store_banner: Option<String>,
    /// The pipeline judges with the built-in thresholds: the ones of the daemon are not known.
    default_thresholds: bool,
    camera: Arc<dyn CameraManager>,
    pipeline: Arc<VisionPipeline>,
    /// Why the selected profile cannot be live-matched (template of another embedding model,
    /// GitHub #278), shown instead of a score.
    match_reference_note: Option<String>,
    /// The match score of the picture on screen.
    score: Option<f32>,
    latest_frame_slot: Arc<ArcSwapOption<LatestFrameData>>,
    worker_input: Arc<WorkerSharedInput>,
    worker_running: Arc<AtomicBool>,
    _worker_thread: Option<std::thread::JoinHandle<()>>,

    // Visual display state
    video_texture: Option<egui::TextureHandle>,
    aligned_crop_texture: Option<egui::TextureHandle>,
    last_rendered_seq: u64,

    /// What the window draws with, kept from one frame to the next.
    look: Look,

    // Sub-states
    enrollment: EnrollmentGuiState,
    profiles: ProfilesGuiState,

    /// The camera source could not start: nothing will ever give a picture (GitHub #150).
    camera_failure: Option<Absence>,

    // Background daemon-state polling and privileged (pkexec) operations (GitHub #154)
    daemon_monitor: Option<DaemonMonitor>,
    tasks: TaskRunner,
    /// Direct-mode template store mutations, off the UI thread (GitHub #291); `None` in
    /// Polkit mode.
    store_tasks: Option<StoreTaskRunner>,
    /// Account of the profile being written, captured when Save is pressed.
    pending_save: Option<EnrollmentTarget>,
    /// Whether the pending direct store write replaces a listed template (audit record).
    pending_store_replaced: bool,
    /// The last action that failed; stays until it is closed or the same action succeeds.
    failure: Option<Failure>,
    /// The short message of the last action that succeeded.
    message: Message,
    /// The question on screen.
    dialog: Option<Dialog>,
    /// What the administrator action that runs was asked by.
    prompted: Option<Ask>,
    /// What the change of a setting that runs was asked by. Both can run at once.
    changing: Option<Ask>,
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
    feature_runner: FeatureRunner,
    /// A refresh was requested while the feature runner was busy.
    refresh_pending: bool,
    /// A change ended, and the state after it is not read yet.
    settling: bool,
    /// A change asked for while the features were being read.
    waiting_action: Option<(FeatureAction, Ask)>,
    /// The settings of the person that are on their way to their file.
    own: Waiting,
    /// The settings of the PC that wait for Save.
    draft: Draft,
    /// Those that were just saved: they leave the draft once the page has read them.
    saved: Vec<Asked>,
    /// The numbers whose question was answered: it is not asked again at each step.
    sure: Vec<&'static str>,
    /// When the window was closed while a setting was on its way.
    closing: Option<Instant>,
    /// Everything that the Settings page shows, read after every refresh of the features.
    reading: Option<Reading>,
    reader: Reader,
    /// The intruder alarm (GitHub #743), as the last reading found it.
    intruder: Option<IntruderSnapshot>,
    /// The person's own choices for this app, and their file.
    preferences: Preferences,
    preferences_store: Option<PreferencesStore>,
    /// The start-up was asked for, whatever the preference says.
    opening_asked: bool,
    /// The models were checked at start.
    models_verified: bool,
    /// The window had the focus in the last frame.
    focused: bool,

    /// Source of the reduced-motion preference (GitHub #438, `Docs/UI_MOTION.md` §8).
    motion: MotionControl,

    /// Start-up brand reveal (GitHub #709, `Docs/UI_MOTION.md` section 12).
    reveal: RevealDriver,
    /// When the enrolled profiles are listed: never by itself, only after a click on "Show
    /// profiles" or "Refresh" (GitHub #553, GUI-08).
    profiles_load: ProfilesLoadGate,
    /// The clock that tells the age of a profile, and the time zone of its dates.
    clock: fn() -> u64,
    zone: Zone,
    /// Remote camera view indicator while the session is unlocked (GitHub #763): `None` when its
    /// thread could not start (nothing is shown then, as on a transport error).
    remote_view: Option<RemoteViewMonitor>,
    /// Proximity state rows of the Analysis tile of Live (GitHub #682): one bounded read of the
    /// daemon's status file at most every two seconds.
    proximity: ProximityPoll,
    /// Security key rows of the Analysis tile of Live (GitHub #817): one bounded read of `daemon.toml`
    /// and of the daemon's `hwkey-status` at most every two seconds.
    hwkey: HwkeyPoll,
    /// Experimental sonar row of the Analysis tile of Live (GitHub #819 PR 4): one bounded read of
    /// `daemon.toml` at most every two seconds; never any audio.
    sonar: SonarPoll,
    /// The code that links a phone, while its dialog is open.
    link: Option<PhoneLink>,
    /// It was asked from the drawn phone, which shows it.
    link_on_phone: bool,
    /// Finds `soos-remote`, on the thread that runs it.
    companion: fn() -> Option<Box<dyn Companion>>,
}

/// A question that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Dialog {
    /// Replace the profile of this account, or save it without knowing whether there is one.
    Replace {
        target: EnrollmentTarget,
        listed: bool,
    },
    /// Delete the profile of this account.
    Delete { uid: u32 },
    /// The system did not run the action, for this reason.
    Refused {
        cause: String,
        /// What "Try again" does.
        asked: Option<Ask>,
    },
    /// Give this row of the settings this value.
    Turn {
        name: &'static str,
        to: Value,
        title: String,
        text: String,
    },
    /// Save these settings of the PC.
    SaveDraft(Vec<Asked>),
    /// The window closes, and settings of the PC are not saved.
    Unsaved,
    /// Commands to copy.
    Commands(Sheet),
    /// Unlink this phone.
    Unlink(Print),
}

/// What the window draws with, kept from one frame to the next. Nothing here decides anything.
#[derive(Default)]
struct Look {
    stage: Stage,
    fondu: Fondu,
    layers: Layers,
    score: live::Score,
    organ: enrollment::Organ,
    head: Head,
    profiles: profiles::State,
    settings: settings::State,
    phone: phone::State,
    /// The cause of the camera problem is open.
    details: bool,
}

/// The drawings of the window, which take a few milliseconds to make: `main` makes them on another
/// thread while the window opens.
#[derive(Default)]
pub struct Drawings(Look);

impl SoosApp {
    /// Creates and initializes a new `SoosApp` with background inference worker.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        store: GuiStore,
        camera: Arc<dyn CameraManager>,
        pipeline: Arc<VisionPipeline>,
        drawings: Drawings,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let store_banner = store.notice();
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
        let paths = FeaturePaths::system();
        let feature_runner = FeatureRunner::new(
            Arc::new(SystemFeatureExecutor::for_desktop(
                paths.clone(),
                Arc::new(SystemProgramRunner),
            )),
            Arc::new(move || feature_ctx.request_repaint()),
        );
        let reader_ctx = cc.egui_ctx.clone();
        let reader = Reader::new(Some(paths), Arc::new(move || reader_ctx.request_repaint()));
        let (preferences_store, preferences) = settings_page::own_preferences();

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
            default_thresholds: false,
            camera,
            pipeline,
            match_reference_note: None,
            score: None,
            latest_frame_slot,
            worker_input,
            worker_running,
            _worker_thread: worker_thread,
            video_texture: None,
            aligned_crop_texture: None,
            last_rendered_seq: u64::MAX,
            look: Look {
                layers: Layers(preferences.shown_at_start),
                ..drawings.0
            },
            enrollment: EnrollmentGuiState::default(),
            profiles: ProfilesGuiState::default(),
            camera_failure: None,
            daemon_monitor,
            tasks,
            store_tasks,
            pending_save: None,
            pending_store_replaced: false,
            failure: None,
            message: Message::default(),
            dialog: None,
            prompted: None,
            changing: None,
            pause_guard: DaemonPauseGuard::new(),
            last_camera_status: None,
            camera_source: None,
            switchable_camera: None,
            handover_slot,
            last_source_generation: 0,
            tour,
            tour_store,
            features: FeatureSnapshot::unknown(),
            feature_runner,
            refresh_pending: false,
            settling: false,
            waiting_action: None,
            own: Waiting::default(),
            draft: Draft::default(),
            saved: Vec::new(),
            sure: Vec::new(),
            closing: None,
            reading: None,
            reader,
            intruder: None,
            preferences,
            preferences_store,
            opening_asked: false,
            models_verified: false,
            focused: true,
            motion: MotionControl::fixed(MotionPrefs::REDUCED),
            reveal: RevealDriver::new(),
            profiles_load: ProfilesLoadGate::new(),
            clock: unix_now,
            zone: Zone::read(ZONE_FILE),
            remote_view,
            proximity: ProximityPoll::new(std::path::PathBuf::from(PROXIMITY_RUNTIME_DIR)),
            hwkey: HwkeyPoll::new(
                std::path::PathBuf::from(crate::feature_control::DAEMON_CONFIG_PATH),
                std::path::PathBuf::from(PROXIMITY_RUNTIME_DIR),
            ),
            sonar: SonarPoll::new(std::path::PathBuf::from(
                crate::feature_control::DAEMON_CONFIG_PATH,
            )),
            link: None,
            link_on_phone: false,
            companion: SystemCompanion::of_this_account,
        };
        motion::install_prefs(&cc.egui_ctx, MotionPrefs::REDUCED);
        app.refresh_features();

        // No privileged action at start-up (GitHub #553, GUI-08): a local store is read in
        // process; the Polkit list waits for a click on "Show profiles".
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
        self.motion.choose(self.preferences.reduce_motion);
    }

    /// The thresholds of the daemon could not be read: the window says that it uses the built-in
    /// ones.
    pub fn note_default_thresholds(&mut self) {
        self.default_thresholds = true;
    }

    /// Daemon state published by the background monitor (lock-free read, GitHub #154).
    fn daemon_state(&self) -> DaemonState {
        self.daemon_monitor
            .as_ref()
            .map_or(DaemonState::Unknown, DaemonMonitor::state)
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
            self.camera_failure = Some(Absence::OwnerUnknown);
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
                self.camera_failure = Some(Absence::NotStarted);
            }
        }
    }

    /// Why there is no picture now.
    fn camera_absence(&self) -> Absence {
        let mode = self.switchable_camera.as_ref().and_then(|c| c.mode());
        match (self.camera_failure, mode) {
            (Some(failure), _) => failure,
            (None, Some(CameraMode::Blocked(reason))) => Absence::Blocked {
                reason,
                trying: self
                    .camera_source
                    .as_ref()
                    .is_some_and(CameraSourceSupervisor::is_trying),
            },
            _ => Absence::Status(self.camera.status()),
        }
    }

    /// Whether the camera has a problem: more than a picture to come.
    fn camera_has_problem(&self) -> bool {
        self.camera_absence().is_problem()
    }

    /// Drops the displayed frame when the camera source was switched (no stale feed).
    fn sync_camera_source_generation(&mut self) {
        let Some(camera) = self.switchable_camera.as_ref() else {
            return;
        };
        let generation = camera.generation();
        if generation != self.last_source_generation {
            self.last_source_generation = generation;
            self.forget_picture();
        }
    }

    /// Lets go of the picture on screen.
    fn forget_picture(&mut self) {
        self.latest_frame_slot.store(None);
        self.worker_input.forget_drawing();
        self.video_texture = None;
        self.aligned_crop_texture = None;
        self.last_rendered_seq = u64::MAX;
    }

    /// Reads the list of the enrolled people again.
    ///
    /// Unprivileged sessions query the root-owned system store through `pkexec soos-enroll
    /// list` on a background thread; the result arrives in [`Self::handle_task_outcomes`]. It asks
    /// for the administrator password, so only a click on "Show profiles" or "Refresh" gets here.
    pub fn refresh_profiles(&mut self) {
        if self.store.uses_polkit() {
            if self.profiles_load.take_first_open(true) {
                self.submit_privileged(PrivilegedAction::ListProfiles);
            }
        } else if self.load_local_profiles() {
            self.message.say("List up to date");
        }
    }

    /// Lists the templates readable from the GUI's own biometric store. Returns whether all of it
    /// could be read; what could not is said, never shown as an empty list.
    fn load_local_profiles(&mut self) -> bool {
        // Polkit mode keeps no local store: nothing to list in-process (GitHub #156).
        let Some(store) = self.store.local().map(Arc::clone) else {
            self.profiles.profiles.clear();
            return false;
        };
        let uids = match store.list_enrolled() {
            Ok(uids) => uids,
            Err(e) => {
                self.failure = Some(Failure::of(sentence(&e.to_string()), None));
                return false;
            }
        };
        let mut summaries = Vec::with_capacity(uids.len());
        let (mut unread, mut names) = (Vec::new(), Vec::new());

        for uid in uids {
            let username = match nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid)) {
                Ok(Some(u)) => u.name,
                _ => uid.to_string(),
            };
            match store.get_metadata(uid) {
                Ok(Some(template)) => summaries.push(EnrolledUserSummary {
                    uid,
                    username,
                    model_id: template.model_id,
                    model_version: template.model_version,
                    enrollment_timestamp: template.enrollment_timestamp,
                    embedding_dim: template.embedding_dim,
                }),
                // Deleted since the store was listed.
                Ok(None) => {}
                Err(_) => {
                    unread.push(uid);
                    names.push(username);
                }
            }
        }

        let failed_before = !self.profiles_load.is_listed() || !self.profiles.unread.is_empty();
        // A store of which nothing could be read is not empty: who is enrolled is not known.
        self.profiles_load = ProfilesLoadGate::new();
        if unread.is_empty() || !summaries.is_empty() {
            self.profiles_load.note_listed();
        }
        summaries.sort_by_key(|s| s.uid);
        self.profiles.profiles = summaries;
        self.profiles.unread = unread;
        // The profile that the face is compared with may be a new one.
        let selected = self.profiles.selected_uid;
        if let Some(uid) =
            selected.filter(|uid| self.profiles.profiles.iter().any(|p| p.uid == *uid))
        {
            self.compare_with(Some(uid));
        }
        let unread = match names.as_slice() {
            // What could not be read before can be read now.
            [] => {
                self.failure
                    .take_if(|failure| failed_before && failure.ask.is_none());
                return true;
            }
            [name] => format!("The profile of {name} could not be read."),
            all => format!("The profiles of {} could not be read.", all.join(", ")),
        };
        self.failure = Some(Failure::of(unread, None));
        false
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

    /// Submits a privileged action; a runner that is busy is reported, never waited for.
    fn submit_privileged(&mut self, action: PrivilegedAction) {
        if let Err(cause) = self.submit_task(action) {
            // While another one runs, the refusal is not about that one: it stays until it is closed.
            let ask = self.prompted.clone().filter(|_| !self.prompt_open());
            self.failure = Some(Failure::of(sentence(&cause), ask));
        }
    }

    /// Removes the notice of a failure of `ask`, which has now succeeded. Another one stays until it
    /// is closed.
    fn forget_failure(&mut self, ask: Option<&Ask>) {
        self.failure
            .take_if(|failure| match (failure.ask.as_ref(), ask) {
                // Another choice of the same row.
                (Some(Ask::Choose(failed, _)), Some(Ask::Choose(kept, _))) => failed == kept,
                (failed, ask) => ask.is_some() && failed == ask,
            });
    }

    /// Whether an administrator prompt is open, whichever part of the app opened it.
    fn prompt_open(&self) -> bool {
        self.tasks.is_busy() || self.feature_runner.privileged_in_flight()
    }

    /// The action `asked` has ended.
    fn note_result(
        &mut self,
        asked: Option<Ask>,
        result: Result<(), String>,
        done: impl Into<String>,
    ) {
        match result {
            Ok(()) => {
                self.forget_failure(asked.as_ref());
                self.message.say(done);
            }
            Err(cause)
                if [PASSWORD_NOT_GIVEN, NOT_ALLOWED, NO_PASSWORD_WINDOW]
                    .contains(&cause.as_str()) =>
            {
                self.dialog = Some(Dialog::Refused { cause, asked });
            }
            Err(cause) => {
                tracing::warn!("an administrator action failed");
                self.failure = Some(Failure::of(sentence(&cause), asked));
            }
        }
    }

    /// Applies the outcomes of finished background privileged operations (non-blocking).
    fn handle_task_outcomes(&mut self) {
        for outcome in self.tasks.poll() {
            self.pause_guard.record(&outcome);
            match outcome {
                PrivilegedOutcome::DaemonPaused(result) => {
                    self.note_result(Some(Ask::Pause), result, "Service paused");
                    self.refresh_daemon_state();
                }
                PrivilegedOutcome::DaemonResumed(result) => {
                    // The question before closing shows the cause itself.
                    if !(self.pause_guard.is_asking() && result.is_err()) {
                        self.note_result(Some(Ask::Resume), result, "Service active");
                    }
                    self.refresh_daemon_state();
                }
                PrivilegedOutcome::ProfilesListed(Ok(people)) => {
                    self.profiles.profiles = people;
                    self.profiles_load.note_listed();
                    self.note_result(self.prompted.clone(), Ok(()), "List up to date");
                }
                PrivilegedOutcome::ProfilesListed(Err(cause)) => {
                    self.note_result(self.prompted.clone(), Err(cause), "");
                }
                PrivilegedOutcome::TemplateImported { uid, result } => {
                    self.finish_save(uid, result);
                }
                PrivilegedOutcome::TemplateDeleted { uid, result } => {
                    self.finish_delete(uid, result);
                }
            }
        }
        if !self.tasks.is_busy() {
            self.profiles_load.note_answered();
        }
    }

    fn refresh_daemon_state(&self) {
        if let Some(monitor) = &self.daemon_monitor {
            monitor.request_refresh();
        }
    }

    /// The profile of `uid` was written, or not. The list on screen follows without asking for the
    /// password again: what was just written is known.
    fn finish_save(&mut self, uid: u32, result: Result<(), String>) {
        let Some(target) = self.pending_save.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.end_session();
                self.message.say(format!("{} is enrolled", target.username));
                if self.store.uses_polkit() {
                    self.profiles.note_saved(EnrolledUserSummary {
                        uid,
                        username: target.username.clone(),
                        model_id: soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
                        model_version: soos_enrollment_cli::service::EMBEDDING_MODEL_VERSION
                            .to_string(),
                        enrollment_timestamp: unix_now(),
                        embedding_dim: self
                            .pipeline
                            .embedding_dimension()
                            .unwrap_or(soos_inference_ort::EMBEDDING_DIMENSION),
                    });
                } else {
                    self.load_local_profiles();
                }
                self.enrollment.phase = EnrollmentPhase::Saved(target);
            }
            Err(cause) => self.enrollment.phase = EnrollmentPhase::NotSaved(sentence(&cause)),
        }
    }

    /// The profile of `uid` was deleted, or not.
    fn finish_delete(&mut self, uid: u32, result: Result<(), String>) {
        let name = self.profiles.name(uid);
        if result.is_ok() {
            self.profiles.profiles.retain(|p| p.uid != uid);
        }
        let done = format!("Profile of {name} deleted");
        self.note_result(Some(Ask::Delete(uid)), result, done);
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

    /// Holds a window close while this session's daemon pause lasts, and closes the window
    /// once the owner answered the resume question (GitHub #550, GUI-05).
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        self.pause_guard.observe_daemon(self.daemon_state());
        if self.asks_to_save_first(ctx) || self.finishes_first(ctx) {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.pause_guard.close_requested(self.daemon_state()) == CloseStep::Ask
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // The question must be seen: a minimised window comes back.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.pause_guard.take_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Applies the outcomes of finished direct-mode store mutations (non-blocking, GitHub #291).
    fn handle_store_task_outcomes(&mut self) {
        let Some(runner) = self.store_tasks.as_mut() else {
            return;
        };
        for outcome in runner.poll() {
            match outcome {
                StoreTaskOutcome::Enrolled { uid, result } => {
                    let replaced = std::mem::take(&mut self.pending_store_replaced);
                    if result.is_ok() && matches!(self.store, GuiStore::System(_)) {
                        // GitHub #500: the direct system-store write is audited like
                        // `soos-enroll` (value-free journal record).
                        audit::emit(
                            &audit::AuditSink::system(),
                            &audit::TemplateAuditRecord {
                                op: audit::TemplateAuditOp::Enroll,
                                uid,
                                account: self.pending_save.as_ref().map(|t| t.username.clone()),
                                replaced,
                                invoker_uid: audit::invoker_uid(),
                                tool: "soos-gui",
                            },
                        );
                    }
                    self.finish_save(uid, result.map_err(|e| e.to_string()));
                }
                StoreTaskOutcome::Deleted { uid, result } => {
                    self.finish_delete(uid, result.map(|_| ()).map_err(|e| e.to_string()));
                }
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

    // -----------------------------------------------------------------------------------------
    // Enrolment
    // -----------------------------------------------------------------------------------------

    /// Resolution of the account field, cached until the field changes (GitHub #547). Another name
    /// of an account is refused here, so the page says it before the face is captured.
    fn resolved_target(&mut self) -> Result<EnrollmentTarget, EnrollmentTargetError> {
        let field = self.enrollment.target_username.clone();
        match &self.enrollment.resolved_target {
            Some((cached, result)) if *cached == field => result.clone(),
            _ => {
                let result = resolve_enrollment_target(&field, &system_uid_of).and_then(|target| {
                    require_primary_name(&target, &system_name_of).map(|()| target)
                });
                self.enrollment.resolved_target = Some((field, result.clone()));
                result
            }
        }
    }

    /// Starts a new session. Nothing of the previous one is left, its messages included.
    fn start_enrollment(&mut self) {
        if self.resolved_target().is_err() {
            return;
        }
        self.end_session();
        let session = crate::worker::new_guided_enrollment_session();
        self.worker_input.set_enrollment_session(Some(session));
        self.enrollment.phase = EnrollmentPhase::Running;
    }

    /// Wipes the session: its samples, its last message, and the answer about a replacement.
    fn end_session(&mut self) {
        self.enrollment.replacement_armed = None;
        self.enrollment.phase = EnrollmentPhase::Ready;
        self.enrollment.reading = None;
        self.worker_input.set_enrollment_session(None);
    }

    /// Opens the Enrollment page, for the account `name` when there is one. A session that holds
    /// the account goes on; anything else that an earlier visit left there is over.
    fn open_enrollment(&mut self, name: Option<String>) {
        if !enrollment::State::of(&self.enrollment).locked() {
            self.end_session();
            if let Some(name) = name {
                self.enrollment.target_username = name;
            }
        }
        self.current_tab = AppTab::GuidedEnrollment;
    }

    /// Saves the fused template for the account typed in the field (GitHub #547).
    ///
    /// The UID is resolved from the name at this point. A template already listed for that
    /// UID, or that may exist because the list was not read, is replaced only after a second,
    /// explicit answer in the dialog.
    fn save_enrollment(&mut self) {
        if let Err(cause) = self.try_save_enrollment() {
            self.enrollment.phase = EnrollmentPhase::NotSaved(sentence(&cause));
        }
    }

    fn try_save_enrollment(&mut self) -> Result<(), String> {
        // The cache is bypassed: the account is resolved again at Save time.
        self.enrollment.resolved_target = None;
        let target = self.resolved_target().map_err(|e| e.to_string())?;
        let enrolled = self.profiles.enrolled();
        // Before the list was read in Polkit mode the target may already have a template, so Save
        // asks first (GitHub #553 keeps #547).
        let listed = self.profiles_load.is_listed();
        if save_needs_confirmation(
            target.uid,
            listed.then_some(enrolled.as_slice()),
            self.enrollment.replacement_armed,
        ) {
            self.dialog = Some(Dialog::Replace { target, listed });
            return Ok(());
        }

        // A fusion error (inconsistent or invalid samples, GitHub #183) is said, never ignored.
        let embedding = self
            .worker_input
            .enrollment_session
            .lock()
            .map_err(|_| "the samples could not be read".to_string())?
            .as_ref()
            .map(|session| session.compute_composite_embedding())
            .ok_or_else(|| "there is no finished session".to_string())??;
        let template = BiometricTemplate::new(
            target.uid,
            soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
            soos_enrollment_cli::service::EMBEDDING_MODEL_VERSION.to_string(),
            unix_now(),
            embedding.clone(),
        )
        .and_then(|template| template.with_account(target.username.clone()))
        // The pipeline refused every picture without colour, unless a developer allowed them.
        // An RGB24 picture is taken as colour without a check (spec colour_camera_only section 9).
        .map(|template| template.with_colour_camera(!self.pipeline.config().allow_monochrome))
        .map_err(|e| e.to_string())?;

        if self.store.uses_polkit() {
            // The embedding is piped to `pkexec soos-enroll import --file -` off the UI
            // thread; no local copy and no temporary file (GitHub #154 / #156). The
            // privileged helper binds the template to the account of the UID itself.
            drop(template);
            self.submit_task(PrivilegedAction::ImportTemplate {
                uid: target.uid,
                embedding,
            })?;
        } else {
            // The store write may wait for the store lock held by `soos-enroll`: it runs on
            // the store worker and its outcome arrives in `handle_store_task_outcomes`
            // (GitHub #291).
            self.submit_store_task(StoreTask::Enroll(template))?;
            self.pending_store_replaced = enrolled.contains(&target.uid);
        }
        self.pending_save = Some(target);
        self.enrollment.replacement_armed = None;
        self.enrollment.phase = EnrollmentPhase::Saving;
        Ok(())
    }

    /// Deletes the profile of `uid`, once the person has confirmed.
    fn delete_profile(&mut self, uid: u32) {
        if self.store.uses_polkit() {
            self.submit_privileged(PrivilegedAction::DeleteTemplate { uid });
        } else if let Err(cause) = self.submit_store_task(StoreTask::Delete { uid }) {
            self.failure = Some(Failure::of(sentence(&cause), Some(Ask::Delete(uid))));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Comparison
    // -----------------------------------------------------------------------------------------

    /// Compares the face in front of the camera with the profile of `uid` from now on.
    fn compare_with(&mut self, uid: Option<u32>) {
        let template = uid
            .and_then(|uid| self.store.local().map(|store| (store, uid)))
            .and_then(|(store, uid)| store.get(uid).ok().flatten());
        // Only a template of the loaded embedding model is a match reference (GitHub #278); a
        // foreign or missing template clears the reference, the score and the note at once
        // (GitHub #298).
        self.match_reference_note = crate::worker::select_match_reference(
            &self.worker_input,
            template.as_ref(),
            soos_enrollment_cli::service::MODEL_ID_EMBEDDING,
            self.pipeline.embedding_dimension(),
        );
        self.profiles.selected_uid = uid.filter(|_| template.is_some());
        if let (Some(uid), None) = (uid, self.profiles.selected_uid) {
            let name = self.profiles.name(uid);
            let text = format!("The profile of {name} could not be read.");
            self.failure = Some(Failure::of(text, None));
        }
    }

    /// A profile that left the list is no longer compared with, so no score is computed against
    /// a template that is gone.
    fn forget_missing_reference(&mut self) {
        let gone = |uid| !self.profiles.profiles.iter().any(|p| p.uid == uid);
        if self.profiles.selected_uid.is_some_and(gone) {
            self.compare_with(None);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Window
    // -----------------------------------------------------------------------------------------

    /// What must be seen on every page, the most important first. Nothing here fades.
    fn render_notices(&self) -> Vec<Notice> {
        let mut notices = Vec::new();
        let mut warn = |text: String, button| {
            notices.push(Notice {
                failed: false,
                text,
                button,
                closable: None,
            });
        };
        // A soos-remote live camera view is served (GitHub #763): always shown first, never
        // faded, while the daemon's flag is set.
        let remote_view_active = self
            .remote_view
            .as_ref()
            .is_some_and(RemoteViewMonitor::is_active);
        if let Some(notice) = remote_view_notice(remote_view_active) {
            warn(notice.to_string(), None);
        }
        // The signal of a disarmed alarm may live for one more second.
        if self
            .intruder
            .is_some_and(|alarm| alarm.flashing && alarm.armed == Some(true))
        {
            let own_user = !self.features.running_as_root;
            warn(
                SUBTITLE_FLASHING.to_string(),
                own_user.then_some(("Disarm", Ask::Disarm)),
            );
        }
        if let Some(banner) = &self.store_banner {
            // Developer mode is never silent (GitHub #156).
            warn(banner.clone(), None);
        }
        if let Some(Failure { text: cause, .. }) = &self.failure {
            notices.push(Notice {
                failed: true,
                text: cause.clone(),
                button: None,
                closable: Some(Ask::CloseFailure),
            });
        }
        notices
    }

    /// What the window has to say that does not wait for the end of the start-up.
    fn warning(&self, notices: &[Notice]) -> Option<&'static str> {
        if !notices.is_empty() {
            return Some("A notice is on screen");
        }
        self.camera_has_problem()
            .then_some("The camera has a problem")
    }

    /// Draws the window: the cascade, the page (two of them while they cross), the bar, the
    /// notices. Returns what the person asked for.
    fn draw(&mut self, ui: &mut egui::Ui, frame: Option<&LatestFrameData>) -> Option<Ask> {
        let window = ui.max_rect();
        let notices = self.render_notices();
        if self.warning(&notices).is_some() {
            // A warning does not wait for the end of the start-up.
            self.reveal.end();
        }
        let opening = self.reveal.at();
        let height = shell::notices_height(ui, &Grid::new(window, 0.0), &notices);
        let grid = Grid::new(window, height);
        let (leaving, veil) = self.look.fondu.step(ui.ctx(), self.current_tab);
        if !self.current_tab.shows_camera() && leaving.is_none() {
            // No page shows the camera: its last picture is not kept.
            self.forget_picture();
        }
        let glass = self.look.stage.paint(ui, opening);

        let rows = live::ROWS + self.status_lines().len();
        let old_places = leaving.map(|_| Page::places(ui));
        let places = Page::places(ui);
        let mut shared = Shared::own(veil);
        let mut opaque = Vec::new();
        if let (Some((tab, old)), Some(old_places)) = (leaving, old_places) {
            let mut kept = Shared::own(old);
            if tab.shows_camera() && self.current_tab.shows_camera() {
                // Both pages show the picture and the head: they stay where they are.
                shared.picture = Some(Veil::FULL);
                kept.picture = None;
                if grid.live(rows).all.get(3) == grid.enroll(rows).all.get(2) {
                    shared.head = Some(Veil::FULL);
                    kept.head = None;
                }
            }
            ui.push_id(tab, |ui| {
                // The page that leaves answers nothing, and keeps its colours.
                ui.style_mut().visuals.disabled_alpha = 1.0;
                ui.disable();
                let mut page = Page::new(ui, grid, glass, old, kept, old_places);
                let _ = self.page(&mut page, tab, frame);
                opaque = page.opaque;
            });
        }
        let tab = self.current_tab;
        let asked = ui
            .push_id(tab, |ui| {
                let mut page = Page::new(ui, grid, glass, veil, shared, places);
                page.opening = opening;
                let asked = self.page(&mut page, tab, frame);
                opaque.append(&mut page.opaque);
                asked
            })
            .inner;
        self.look.stage.hide_under(ui, opaque);
        // The guided session goes on only from a picture that the person has seen.
        let seen = self.look.organ.seen.take().unwrap_or(0);
        self.worker_input
            .enrollment_seen
            .store(seen, Ordering::Release);
        let on_bar = shell::bar(ui, &grid, tab, &self.service(), opening);
        let on_notice = shell::notices(ui, &grid, &notices);
        self.message.show(ui.ctx(), &grid);
        on_bar.or(on_notice).or(asked)
    }

    /// What the face opens, from the flag file and the mode of the security key.
    fn face(&self) -> Option<Face> {
        if self.features.global_disabled? {
            return Some(Face::Off);
        }
        match self.reading.as_ref()?.known.value("hwkey.mode")? {
            Value::Word("off" | "fallback") => Some(Face::Alone),
            Value::Word("key_and_face") => Some(Face::WithKey),
            Value::Word("key_only") => Some(Face::Unused),
            _ => None,
        }
    }

    /// What the menu under the logo knows.
    fn service(&self) -> Service {
        Service {
            state: self.daemon_state(),
            busy: self.prompt_open(),
            paused_here: self.pause_guard.paused_by_session(),
            face: self.face(),
            lost: self
                .reading
                .as_ref()
                .and_then(|reading| reading.known.on("latch.lost-mode")),
            // On, the camera stays on only when the account unlocks on arrival too, which only an
            // administrator can read.
            absence_lock: self
                .reading
                .as_ref()
                .and_then(|reading| reading.known.on("presence.absence_lock"))
                .filter(|on| !on),
        }
    }

    /// The states of the service that concern the person now (enums only): the paired phone and
    /// the proximity gate (GitHub #682), the security key (GitHub #817), the experimental sonar
    /// (GitHub #819). A feature that is off gives no line.
    fn status_lines(&mut self) -> Vec<StatusRow> {
        let now = Instant::now();
        let phone = shown_rows(self.proximity.view_at(now))
            .into_iter()
            .flatten();
        let key = shown_hwkey_rows(self.hwkey.view_at(now))
            .into_iter()
            .flatten();
        let sonar = shown_sonar_row(self.sonar.view_at(now));
        let now = self
            .reading
            .as_ref()
            .and_then(|reading| reading.thresholds.as_ref());
        // The models of a simulated camera judge with thresholds of their own.
        let changed = self.models_verified
            && thresholds_changed(self.pipeline.config(), now.map(|now| &now.thresholds));
        let thresholds = if self.default_thresholds {
            Some(DEFAULT_THRESHOLDS)
        } else {
            changed.then_some(CHANGED_THRESHOLDS)
        };
        phone.chain(key).chain(sonar).chain(thresholds).collect()
    }

    /// Draws page `tab` on `page`.
    fn page(
        &mut self,
        page: &mut Page<'_>,
        tab: AppTab,
        frame: Option<&LatestFrameData>,
    ) -> Option<Ask> {
        let card: Card = card(&self.camera_absence());
        let feed = Feed {
            picture: frame.zip(self.video_texture.as_ref().map(egui::TextureHandle::id)),
            card: &card,
            details: self.look.details,
            paused: self.daemon_state() == DaemonState::Inactive,
            busy: self.prompt_open(),
        };
        match tab {
            AppTab::LiveInspection => {
                let lines = self.status_lines();
                let person = self
                    .profiles
                    .selected_uid
                    .and_then(|uid| self.profiles.profiles.iter().find(|p| p.uid == uid));
                let score = self.score;
                let with = match person {
                    None if self.store.uses_polkit() => Comparison::Nothing {
                        why:
                            "Comparison not available. Only an administrator can read the profiles \
                              of this PC.",
                    },
                    None if !self.profiles_load.is_listed() => Comparison::Nothing {
                        why: "Open Profiles to choose someone",
                    },
                    None if self.profiles.profiles.is_empty() => Comparison::Nothing {
                        why: "No one is enrolled yet",
                    },
                    None => Comparison::Nothing { why: "" },
                    Some(p) if self.match_reference_note.is_some() => {
                        Comparison::Older { name: &p.username }
                    }
                    Some(p) => Comparison::With {
                        name: &p.username,
                        score,
                        threshold: self.pipeline.config().match_threshold,
                    },
                };
                let readable = !self.store.uses_polkit();
                let view = live::View {
                    feed,
                    aligned: frame
                        .and_then(|f| f.aligned_crop.as_ref())
                        .and(self.aligned_crop_texture.as_ref())
                        .map(egui::TextureHandle::id),
                    layers: self.look.layers,
                    with,
                    people: if readable {
                        &self.profiles.profiles
                    } else {
                        &[]
                    },
                    lines: &lines,
                };
                live::show(page, &view, &mut self.look.score, &mut self.look.head)
            }
            AppTab::GuidedEnrollment => {
                let rows = live::ROWS + self.status_lines().len();
                let _ = self.resolved_target();
                let view = enrollment::View {
                    feed,
                    enrollment: &self.enrollment,
                    developer: matches!(self.store, GuiStore::Developer { .. }),
                    unlocks: self.face().filter(|face| {
                        *face == Face::Off || self.daemon_state() == DaemonState::Active
                    }),
                    testable: !self.store.uses_polkit(),
                    rows,
                };
                enrollment::show(page, &view, &mut self.look.organ, &mut self.look.head)
            }
            AppTab::Profiles => {
                let view = profiles::View {
                    // Before it was read, the list is not empty: it is not known.
                    people: self
                        .profiles_load
                        .is_listed()
                        .then_some(self.profiles.profiles.as_slice()),
                    unread: self.profiles.unread.len(),
                    shown: self.profiles.shown_uid,
                    readable: self.store.local().is_some(),
                    developer: matches!(self.store, GuiStore::Developer { .. }),
                    busy: self.prompt_open(),
                    now: (self.clock)(),
                    zone: &self.zone,
                };
                profiles::show(page, &view, &mut self.look.profiles)
            }
            AppTab::Settings => self.settings_page(page),
        }
    }

    /// Carries out what the person asked for.
    fn carry_out(&mut self, ctx: &egui::Context, ask: Ask) {
        // Whatever else is asked, a change of page above all: the code of a phone leaves the screen.
        self.link = None;
        match ask {
            Ask::Open(AppTab::GuidedEnrollment) => self.open_enrollment(None),
            Ask::Open(tab) => {
                if tab == AppTab::Settings && self.current_tab != tab {
                    self.refresh_features();
                }
                self.current_tab = tab;
                self.look.phone.put_away();
            }
            Ask::Pause | Ask::Resume | Ask::ListProfiles | Ask::Delete(_) | Ask::Save => {
                if !self.prompt_open() {
                    self.prompted = Some(ask.clone());
                }
                match ask {
                    Ask::Pause => self.submit_privileged(PrivilegedAction::PauseDaemon),
                    Ask::Resume => self.submit_privileged(PrivilegedAction::ResumeDaemon),
                    Ask::ListProfiles => self.refresh_profiles(),
                    Ask::Delete(uid) => self.delete_profile(uid),
                    _ => self.save_enrollment(),
                }
            }
            Ask::Account(name) => {
                self.end_session();
                self.enrollment.target_username = name;
            }
            Ask::StartEnrollment => self.start_enrollment(),
            Ask::CancelEnrollment => self.end_session(),
            Ask::Enroll(name) => self.open_enrollment(name),
            Ask::ShowPerson(uid) => self.profiles.shown_uid = Some(uid),
            Ask::DeleteQuestion(uid) => self.dialog = Some(Dialog::Delete { uid }),
            Ask::TestLive(uid) => {
                self.compare_with(Some(uid));
                self.current_tab = AppTab::LiveInspection;
            }
            Ask::CloseFailure => self.failure = None,
            Ask::Disarm => {
                self.submit_feature(FeatureAction::SetIntruderAlarm(false), Ask::Disarm);
            }
            Ask::Layer(layer) => {
                self.look.layers.toggle(layer);
                self.prefer(Preferences {
                    shown_at_start: self.look.layers.0,
                    ..self.preferences
                });
            }
            Ask::Compare(uid) => self.compare_with(Some(uid)),
            Ask::TryCamera => {
                if let Some(source) = &self.camera_source {
                    source.ask_again();
                }
            }
            Ask::CameraSettings => {
                self.look.settings.open_section("Camera");
                self.carry_out(ctx, Ask::Open(AppTab::Settings));
            }
            Ask::CameraDetails => self.look.details = !self.look.details,
            Ask::Copy(text) => {
                ctx.copy_text(text);
                self.message.say("Command copied");
            }
            Ask::CopyAddress(address) => {
                ctx.copy_text(address.to_owned());
                self.message.say("Address copied");
            }
            Ask::Turn(name, on) => self.turn_on_page(name, on),
            Ask::DiscardDraft => self.draft = Draft::default(),
            Ask::SaveDraft => self.ask_to_save(),
            Ask::Choose(name, index) => self.choose(name, index),
            Ask::Number(name, number) => self.number(name, number),
            Ask::Commands(name) => self.show_commands(name),
            Ask::LinkPhone => self.link_phone(ctx),
            Ask::LinkOnPhone => {
                self.link_phone(ctx);
                self.link_on_phone = true;
            }
            Ask::PhoneSettings => {
                self.look.settings.open_section("Phone");
                self.carry_out(ctx, Ask::Open(AppTab::Settings));
            }
            Ask::UnlinkQuestion(print) => self.dialog = Some(Dialog::Unlink(print)),
            Ask::Phone(change) => {
                self.submit_feature(FeatureAction::Phone(change), Ask::Phone(change));
            }
            Ask::Prefer(preferences) => self.prefer(preferences),
            Ask::PlayOpening => self.play_opening(ctx),
            Ask::Tour => {
                self.refresh_features();
                self.tour.restart();
            }
        }
    }

    /// The question on screen, the administrator prompt that is open, the question before closing.
    fn render_dialogs(&mut self, ctx: &egui::Context) {
        let unit = Unit::new(ctx.content_rect().size());
        if self.pause_guard.is_asking() || self.pause_guard.is_resuming() {
            self.render_close_prompt(ctx, unit);
            return;
        }
        dialogs::waiting(ctx, unit, self.prompt_open());
        if self.prompt_open() {
            return;
        }
        if self.link.is_some() && !self.link_on_phone {
            self.render_link(ctx, unit);
            return;
        }
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        if let Dialog::SaveDraft(changes) = &dialog {
            self.render_save(ctx, unit, changes);
            return;
        }
        if dialog == Dialog::Unsaved {
            self.render_unsaved(ctx, unit);
            return;
        }
        if let Dialog::Commands(sheet) = &dialog {
            self.render_commands(ctx, unit, sheet);
            return;
        }
        let (title, text, answers) = match &dialog {
            Dialog::Replace { target, listed } => {
                let name = &target.username;
                if *listed {
                    (
                        format!("Replace the profile of {name}?"),
                        format!(
                            "{name} is already enrolled. Check that {name} is the person in front \
                             of the camera. The current profile is erased."
                        ),
                        [(Kind::Quiet, "Cancel"), (Kind::Primary, "Replace profile")],
                    )
                } else {
                    (
                        format!("Save the profile of {name}?"),
                        format!(
                            "soos has not read the list of profiles yet, so {name} may already be \
                             enrolled. Check that {name} is the person in front of the camera. An \
                             existing profile is replaced."
                        ),
                        [(Kind::Quiet, "Cancel"), (Kind::Primary, "Save profile")],
                    )
                }
            }
            Dialog::Delete { uid } => {
                let name = self.profiles.name(*uid);
                let text = if matches!(self.store, GuiStore::Developer { .. }) {
                    "The profile leaves this developer store. This cannot be undone.".to_string()
                } else {
                    format!(
                        "This PC will no longer recognize {name}. The password keeps working. \
                         This cannot be undone."
                    )
                };
                (
                    format!("Delete the profile of {name}?"),
                    text,
                    [
                        (Kind::Quiet, "Cancel"),
                        (Kind::DangerPrimary, "Delete profile"),
                    ],
                )
            }
            Dialog::Refused { cause, .. } => (
                "Nothing was changed".to_string(),
                refused_text(cause),
                [(Kind::Quiet, "Cancel"), (Kind::Primary, "Try again")],
            ),
            Dialog::Turn {
                to, title, text, ..
            } => {
                let does = match to {
                    Value::Switch(true) => "Turn on",
                    Value::Switch(false) => "Turn off",
                    _ => "Change",
                };
                let answers = [(Kind::Quiet, "Cancel"), (Kind::Primary, does)];
                (title.clone(), text.clone(), answers)
            }
            Dialog::Unlink(print) => {
                let phones = self.reading.as_ref().and_then(|r| r.phones.as_ref());
                let alone = phones.is_some_and(|phones| phones.len() == 1);
                let which = match alone {
                    true => String::new(),
                    false => format!("The phone {print}. "),
                };
                (
                    "Unlink this phone?".to_string(),
                    format!("{which}{UNLINK_TEXT}"),
                    [(Kind::Quiet, "Cancel"), (Kind::DangerPrimary, "Unlink")],
                )
            }
            Dialog::SaveDraft(_) | Dialog::Unsaved | Dialog::Commands(_) => return,
        };
        let question = Question {
            title,
            text,
            answers: &answers,
            ..Question::default()
        };
        let Some(answer) = dialogs::ask(ctx, unit, &question) else {
            return;
        };
        self.dialog = None;
        if answer == 0 {
            return;
        }
        let next = match dialog {
            Dialog::Replace { target, .. } => {
                self.enrollment.replacement_armed = Some(target.uid);
                Some(Ask::Save)
            }
            Dialog::Delete { uid } => Some(Ask::Delete(uid)),
            Dialog::Unlink(print) => Some(Ask::Phone(PhoneChange::Unlink(print))),
            Dialog::Turn { name, to, .. } => {
                match to {
                    Value::Switch(on) => self.turn(name, on, true),
                    to => self.set(name, to, true),
                }
                None
            }
            Dialog::SaveDraft(_) | Dialog::Unsaved | Dialog::Commands(_) => None,
            Dialog::Refused { asked, .. } => asked,
        };
        if let Some(next) = next {
            self.carry_out(ctx, next);
        }
    }

    /// The question shown when the window is closed after this session paused the daemon, and its
    /// answer (GitHub #550, GUI-05).
    fn render_close_prompt(&mut self, ctx: &egui::Context, unit: Unit) {
        let resuming = self.pause_guard.is_resuming();
        let cause = self.pause_guard.error().map(sentence);
        let question = Question {
            title: "Resume the service before closing?".to_string(),
            text: CLOSE_PROMPT_TEXT.to_string(),
            cause: cause.as_deref(),
            waiting: resuming.then_some("Waiting for the administrator password..."),
            answers: &[
                (Kind::Quiet, "Cancel"),
                (Kind::Plain, "Close and stay paused"),
                (Kind::Primary, "Resume and close"),
            ],
            ..Question::default()
        };
        // Escape or a click outside keeps the window open, never closes it.
        let choice = match dialogs::ask(ctx, unit, &question) {
            None => return,
            Some(0) => CloseChoice::Cancel,
            Some(1) => CloseChoice::KeepPausedAndClose,
            Some(_) => CloseChoice::ResumeAndClose,
        };
        if let Some(action) = self.pause_guard.choose(choice) {
            if let Err(e) = self.submit_task(action) {
                self.pause_guard.submit_failed(e);
            }
        }
    }

    /// Renders the tour (when open) and does what it asks for. A question or a command to copy
    /// takes its place; it comes back afterwards.
    fn render_tour(&mut self, ctx: &egui::Context) {
        if !self.tour.is_open() || self.dialog.is_some() {
            return;
        }
        let view = TourView {
            reading: self.reading.as_ref(),
            busy: self.changes_wait() || !self.own.is_empty(),
            failure: self.failure.as_ref().map(|f| f.text.as_str()),
        };
        let unit = Unit::new(ctx.content_rect().size());
        let Some(event) = show_tour(ctx, unit, &self.tour, &view) else {
            return;
        };
        match event {
            TourEvent::Next => self.tour.next(),
            TourEvent::Back => self.tour.back(),
            TourEvent::Turn(name, on) => self.turn(name, on, false),
            TourEvent::Close | TourEvent::Enroll => {
                self.tour.close();
                self.persist_tour_seen();
                if event == TourEvent::Enroll {
                    self.open_enrollment(None);
                }
            }
        }
    }

    /// Gives the state of the service to the last reading: it moves by itself, without a new
    /// reading.
    fn observe_service(&mut self) {
        let Some(reading) = &self.reading else {
            return;
        };
        let features = reading.features.with_daemon_state(self.daemon_state());
        if let Some(reading) = &mut self.reading {
            reading.observe(features);
        }
    }

    /// Puts `frame` in the textures of the window, once.
    fn show_frame(&mut self, ctx: &egui::Context, frame: &LatestFrameData) {
        if frame.sequence == self.last_rendered_seq {
            return;
        }
        self.last_rendered_seq = frame.sequence;
        let picture = self.worker_input.take_drawing(frame);
        set_texture(&mut self.video_texture, ctx, "video_frame", picture);
        if let Some(face) = &frame.aligned_crop {
            let face = egui::ColorImage::from_rgb([112, 112], face);
            set_texture(&mut self.aligned_crop_texture, ctx, "aligned_crop", face);
        }
    }
}

impl eframe::App for SoosApp {
    /// Runs before every frame, and also while the window is hidden: what cannot wait until the
    /// window is seen.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Finished background operations, without blocking (GitHub #154).
        self.handle_task_outcomes();
        self.handle_store_task_outcomes();
        self.handle_feature_outcomes();
        self.save_own(ctx);
        self.observe_service();
        self.follow_focus(ctx);
        self.handle_close_request(ctx);
        // Also while the window is not drawn: the code goes at its end.
        self.follow_link();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Non-blocking poll of the reduced-motion source; installs a changed preference.
        let (prefs, pending) = self.motion.apply(&ctx);
        // Start-up (GitHub #709, #920): strips the input the app must not see while it runs,
        // starts or cancels once the preference resolves. The app below is built exactly as
        // without it (security truth first, `Docs/UI_MOTION.md` 12.1).
        let plays = self.preferences.opening_animation || self.opening_asked;
        let opening = MotionPrefs {
            reduced: prefs.reduced || !plays,
        };
        self.reveal.begin_frame(&ctx, opening, pending);
        controls::note_input(&ctx);

        self.sync_camera_source_generation();
        self.forget_missing_reference();
        // On the other pages the analysis stops, and the camera goes to sleep by itself.
        let shows_camera = self.current_tab.shows_camera();
        self.worker_input
            .camera_idle
            .store(!shows_camera, Ordering::Release);
        if shows_camera {
            self.track_camera_status(self.camera.status());
        }

        let (latest, score) = self.worker_input.take(&self.latest_frame_slot);
        self.score = score;
        self.enrollment.reading = self.worker_input.enrollment_reading.load_full();
        if let Some(frame) = &latest {
            self.show_frame(&ctx, frame);
        }
        let asked = egui::CentralPanel::no_frame()
            .show(ui, |ui| self.draw(ui, latest.as_deref()))
            .inner;
        // Before what was clicked, a Save above all: it waits when the text was refused.
        let taken = self.take_text(&ctx, false);
        if let Some(ask) = asked.filter(|ask| taken || *ask != Ask::SaveDraft) {
            self.carry_out(&ctx, ask);
        }
        if self.reveal.phase() == RevealPhase::Finished {
            self.render_tour(&ctx);
        }
        self.render_phone(&ctx);
        self.render_dialogs(&ctx);
        shell::dialogs_done(&ctx);
        self.reveal.paint(&ctx);
    }
}

/// Shows `image` in `slot`: the same texture from one frame to the next.
fn set_texture(
    slot: &mut Option<egui::TextureHandle>,
    ctx: &egui::Context,
    name: &str,
    image: egui::ColorImage,
) {
    let options = egui::TextureOptions::LINEAR;
    match slot {
        Some(texture) => texture.set(image, options),
        None => *slot = Some(ctx.load_texture(name, image, options)),
    }
}

/// Seconds since 1970.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A cause as a sentence: a capital, and one full stop.
fn sentence(cause: &str) -> String {
    let cause = cause.trim_end_matches('.');
    let mut letters = cause.chars();
    letters.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), letters.as_str())
    })
}

/// What unlinking a phone does, and what it does not.
const UNLINK_TEXT: &str =
    "This phone can no longer unlock this PC, open its camera or sign in over \
     the Internet. While it stays in your Tailscale network it can still see whether this PC is \
     locked and receive the alerts: remove it in Tailscale, and in Notification devices.";

/// Text of the question shown when the window is closed while this session paused the daemon
/// (GitHub #550, GUI-05).
const CLOSE_PROMPT_TEXT: &str = "You paused soos from this window. If you close now, it stays off \
     until you resume it or restart this PC: face unlock, unlocking on arrival, automatic locking, \
     pictures of intruders and the camera view of your phone stop.";

impl Drop for SoosApp {
    fn drop(&mut self) {
        self.worker_running.store(false, Ordering::Release);
    }
}

/// What the dialog of a refused administrator action says.
fn refused_text(cause: &str) -> String {
    let kept = format!("{cause}, so soos kept the previous settings.");
    if cause == NO_PASSWORD_WINDOW {
        format!(
            "{kept} Log out and in again, or start the polkit agent of your desktop, then try again."
        )
    } else {
        kept
    }
}
