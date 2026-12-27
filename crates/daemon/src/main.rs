//! Privileged background daemon entry point (`soos-daemon`).

#![forbid(unsafe_code)]

use clap::Parser;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::signal::unix::{signal, SignalKind};
use tracing::{error, info, warn};

use soos_daemon::camera_trust::CameraTrust;
use soos_daemon::check_config::{check_default_config, CheckStream};
use soos_daemon::config::DaemonConfig;
use soos_daemon::dead_man::DeadManRule;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::lock_state::LockStateBoard;
use soos_daemon::logging::init_logging;
use soos_daemon::lost_mode::{LostMode, LostModeArm, LostModeSign, LOST_MODE_STATE_DIR};
use soos_daemon::lost_mode_guard::{
    prepare_state_dir, spawn_lost_mode_lock, StateDirOutcome, LOST_MODE_POLL_INTERVAL_MS,
};
use soos_daemon::pipeline::{
    initialize_pipeline, pipeline_camera_refusal, warmed_inference_gate, EMBEDDING_MODEL_ID,
};
use soos_daemon::presence::absence_lock::AbsenceLockMode;
use soos_daemon::presence::account::SystemAccountGuard;
use soos_daemon::presence::display::SysfsDisplayProbe;
use soos_daemon::presence::logind::ZbusLogind;
use soos_daemon::presence::switch::PresenceSwitch;
use soos_daemon::presence::worker::PresenceWorker;
use soos_daemon::presence::{DEFAULT_DRM_SYSFS_DIR, DEFAULT_KILL_SWITCH_DIR};
use soos_daemon::proximity::gate::load_pairing_record;
use soos_daemon::proximity::{
    keep_link, remove_status, supervise_runner, write_status, PairingStore, ProximityGate,
    ProximityMonitor, ProximityRunner, TapNoticeBoard, TapUnlockDriver, UnlockArbiterBoard,
    ZbusBluez, BLUEZ_CALL_TIMEOUT_MS,
};
use soos_daemon::sd_notify::{self, NotifyOutcome};
use soos_daemon::shutdown::{
    accept_until_shutdown, install_panic_hook, install_panic_hook_with, remaining_budget,
    shutdown_runtime, ConnectionTasks, PanicMessagePolicy,
};
use soos_daemon::socket::bind_socket;
use soos_daemon::sonar_report::SonarBoard;
use soos_daemon::unlock_grants::UnlockGrants;
use soos_proximity::PROXIMITY_SERVICE_UUID;

/// Poll interval of the camera health transition logger.
const CAMERA_HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Upper bound of the presence worker join at shutdown (GitHub #323).
const PRESENCE_STOP_BUDGET: Duration = Duration::from_millis(500);

/// Upper bound of the proximity runner join at shutdown (GitHub #683).
const PROXIMITY_STOP_BUDGET: Duration = Duration::from_millis(500);

/// Upper bound of the security key removal runner join at shutdown (GitHub #817).
const HWKEY_STOP_BUDGET: Duration = Duration::from_millis(600);

/// Privileged background daemon for soos local biometric PAM verification.
#[derive(Parser, Debug)]
#[command(
    name = "soos-daemon",
    author = "soos contributors",
    version,
    about = "Privileged background daemon for soos local biometric PAM verification"
)]
struct Cli {
    /// Path to TOML configuration file (defaults to /etc/soos/daemon.toml if present).
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Force mock camera capture manager rather than hardware V4L2 device.
    #[arg(long)]
    mock_camera: bool,

    /// Validate the configuration file (--config, else /etc/soos/daemon.toml) and exit:
    /// 0 valid, 66 unreadable, 78 invalid. Opens no socket, camera, model or runtime.
    #[arg(long, conflicts_with = "mock_camera")]
    check_config: bool,
}

/// `--check-config` (GitHub #441): one bounded line on stdout (valid) or stderr (refused),
/// returning the sysexits code. A failed write is ignored: the exit code still says the result.
fn run_check_config(config: Option<&Path>) -> u8 {
    let report = check_default_config(config);
    let _ignored = match report.stream {
        CheckStream::Stdout => {
            let mut out = std::io::stdout().lock();
            writeln!(out, "{}", report.line).and_then(|()| out.flush())
        }
        CheckStream::Stderr => {
            let mut err = std::io::stderr().lock();
            writeln!(err, "{}", report.line).and_then(|()| err.flush())
        }
    };
    report.exit_code
}

/// Runs the daemon until SIGINT/SIGTERM and the bounded drain; returns what is left of the
/// one-`connection_timeout` shutdown budget for the runtime shutdown (GitHub #289).
async fn run(cli: Cli) -> Result<Duration, Box<dyn std::error::Error>> {
    let mut config = DaemonConfig::load_or_default(cli.config.as_deref())?;

    if cli.mock_camera {
        config.pipeline.use_mock_camera = true;
    }

    // Initialize structured logging
    let _ = init_logging(&config.log_level);
    // Non-fatal configuration problems found before logging existed (GitHub #315).
    for warning in &config.warnings {
        warn!(warning = %warning, "Configuration warning");
    }
    // Report panics through tracing (GitHub #259). Release builds log the location only,
    // never the payload; debug builds also log the bounded panic message (GitHub #287).
    match PanicMessagePolicy::for_build() {
        PanicMessagePolicy::Withhold => {
            install_panic_hook();
        }
        policy @ PanicMessagePolicy::LogMessage => install_panic_hook_with(policy),
    }
    // Keep caught v4l panics out of that hook, whatever ran before (GitHub #291).
    soos_camera_v4l::v4l_guard::install_v4l_panic_hook_filter();

    info!("Starting soos-daemon (Linux Local Biometric PAM Daemon)");

    let health = Arc::new(HealthState::new());

    // Core dump protection (GitHub #520): RLIMIT_CORE 0 and not dumpable, before any key,
    // template or frame exists; a refusal is logged at warn level.
    soos_daemon::mlock::disable_core_dumps();

    // Swap protection (GitHub #201): mlockall is the only page-locking layer; a refusal is
    // logged at warn level and recorded in HealthState::memory_locked.
    soos_daemon::mlock::enable_swap_protection(&health);

    // Initialize full pipeline components fail-closed before opening socket
    info!("Initializing pipeline components and verifying attested machine learning models");
    let components = match initialize_pipeline(&config.pipeline) {
        Ok(comps) => {
            // camera_ready is derived live from the capture supervisor state (GitHub #153):
            // spawning the supervisor does not mean a device was opened.
            health.attach_camera(comps.camera.clone());
            health.set_models_verified(true);
            comps
        }
        Err(err) => {
            error!(error = %err, "Failed to initialize pipeline components; refusing to start daemon (fail-closed)");
            return Err(err.into());
        }
    };

    // Colour cameras only (ADR 2026-12-26): said once at start, with the reason.
    if let Some(refusal) = pipeline_camera_refusal(
        &config.pipeline,
        &soos_camera_v4l::SystemCameraEnumerator::default(),
    ) {
        warn!("Face authentication is unavailable: {refusal}");
    }
    // A template that cannot be read is reported where it is used.
    let templates_without_colour = components
        .biometric_store
        .uids_without_colour_camera()
        .map_or(0, |uids| uids.len());
    if templates_without_colour > 0 {
        info!(
            templates = templates_without_colour,
            "Some enrolled faces were recorded before soos used colour cameras only; if one is not \
             recognized, enrol it again"
        );
    }

    if config.preview.enabled {
        info!(
            allowed_uids = ?config.preview.allowed_uids,
            max_requests_per_sec = config.preview.max_requests_per_sec,
            remote_view = config.preview.remote_view,
            "Camera preview stream enabled for the configured unprivileged peers"
        );
    }

    // Seed the inference latency estimate before the socket opens, so the first Auth
    // request is admitted against a measured latency (GitHub #276).
    let inference_gate = warmed_inference_gate(
        components.vision.clone(),
        config.pipeline.camera.width,
        config.pipeline.camera.height,
    )
    .await;

    // Shutdown drain budget: one connection_timeout (GitHub #259).
    let drain_budget = config.dispatcher.connection_timeout;
    let key_mode_timeout_too_short = config.key_mode_timeout_too_short();
    // Presence auto-unlock (GitHub #323) shares the pipeline and the inference gate with
    // the dispatcher (same camera, store, rate limiter and single inference slot).
    let presence_components = components.clone();
    let trust_camera = Arc::clone(&components.camera);
    // GitHub #528: expire evidence on a timer, not only after a new snapshot is written. The
    // pass takes a blocking `flock`, so it runs on the blocking pool.
    let retention_store = Arc::clone(&components.evidence_store);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(soos_daemon::pipeline::EVIDENCE_RETENTION_INTERVAL);
        // The first tick fires at once; startup retention already ran in initialize_pipeline.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let store = Arc::clone(&retention_store);
            let _ = tokio::task::spawn_blocking(move || {
                soos_daemon::pipeline::enforce_evidence_retention(&store);
            })
            .await;
        }
    });
    // One camera trust shared by the PAM path, the presence worker and the re-arm monitor
    // (GitHub #491).
    let camera_trust = Arc::new(CameraTrust::new());
    let presence_gate = inference_gate.clone();
    let enforce_active_session = config.dispatcher.enforce_active_session;
    // One lock-screen state board shared by the PAM path and the presence worker (GitHub #380).
    let lock_state = LockStateBoard::new();
    // One escalating face back-off store shared by the PAM path and the presence worker
    // (GitHub #507): a spoof veto on either path escalates the same per-UID cool-down.
    let face_backoff = soos_daemon::pipeline::build_face_backoff_store(&config.pipeline);
    // Lost-mode latch (security review 2026-11-10, PPHY-02 / GitHub #570): the daemon's own
    // runtime directory (dead-man stamp, and a latch armed there before an upgrade) plus, since
    // GitHub #908, the persistent state directory where arming writes, so the latch survives a
    // reboot. The state directory is prepared (created `0750`, group of the runtime directory)
    // without ever failing the start: the probe stays fail closed per file.
    match prepare_state_dir(
        std::path::Path::new(LOST_MODE_STATE_DIR),
        &config.socket.socket_dir,
    ) {
        Ok(StateDirOutcome::Unchanged) => {}
        Ok(outcome) => info!(?outcome, "Lost-mode state directory prepared"),
        Err(kind) => warn!(
            error = ?kind,
            "Lost-mode state directory unusable; arming falls back to the runtime directory \
             (cleared by a reboot)"
        ),
    }
    let lost_mode = LostMode::new(config.socket.socket_dir.clone())
        .with_state_dir(PathBuf::from(LOST_MODE_STATE_DIR));
    match lost_mode.adopt_runtime_latch() {
        Ok(Some(LostModeArm::Armed)) => warn!(
            "Lost mode armed before this start is now kept on persistent storage; only \
             'sudo soos-admin lost-mode clear' clears it"
        ),
        Ok(_) => {}
        Err(err) => warn!(
            error = %err,
            "Lost mode armed before this start could not be made persistent; it stays armed \
             until a reboot or 'sudo soos-admin lost-mode clear'"
        ),
    }
    // Opt-in dead-man rule (GitHub #570, batch 9 / #486; `[lost_mode] auto_arm_after_hours`,
    // off by default): one rule shared by the PAM path and the presence worker, so both
    // count the same successes and arm the same latch.
    let dead_man = config.lost_mode.auto_arm_after.map(|window| {
        info!(
            window_hours = window.as_secs() / 3600,
            "Lost-mode dead-man rule enabled"
        );
        Arc::new(DeadManRule::open(lost_mode.clone(), window))
    });
    // Lock on arming (GitHub #908, owner decision 2 of 2026-12-23): started before the socket
    // serves, so every arming the daemon can observe (its own request, `soos-admin lost-mode
    // arm`, the dead-man rule) locks the seat sessions; a latch already armed now does not.
    let lost_mode_lock = spawn_lost_mode_lock(
        lost_mode.clone(),
        dead_man.clone(),
        ZbusLogind::new(),
        Duration::from_millis(LOST_MODE_POLL_INTERVAL_MS),
    );
    // Proximity gate and walk-away lock (GitHub #683, `[proximity]`, off by default): one gate
    // shared by the PAM path, the presence worker and the runner started after READY=1.
    let proximity_settings = config.proximity;
    let (proximity_gate, proximity_phone) = if proximity_settings.enabled() {
        let (pairing, phone) = load_pairing_record(&PairingStore::system());
        let gate = ProximityGate::new(
            proximity_settings.gate,
            proximity_settings.walk_away_lock,
            pairing,
        );
        info!(
            gate = proximity_settings.gate.as_str(),
            walk_away_lock = proximity_settings.walk_away_lock,
            walk_away_delay_s = proximity_settings.walk_away_delay_s,
            tap_unlock = proximity_settings.tap_unlock,
            pairing = pairing.as_str(),
            "Proximity gate configured"
        );
        (Some(gate), phone)
    } else {
        (None, None)
    };
    // GitHub #819 PR 3: the experimental sonar board exists only when the sonar is on and the
    // presence worker (where the absence watch runs) starts; otherwise every sonar report is
    // refused.
    let sonar_board =
        (config.presence_sonar.enabled && config.presence.enabled && enforce_active_session)
            .then(SonarBoard::new);
    // GitHub #921: how soos last opened each session, in memory only.
    let unlock_grants = UnlockGrants::default();
    let mut dispatcher_builder =
        ConnectionDispatcher::with_pipeline(config.dispatcher, health.clone(), components)
            .with_inference_gate(inference_gate)
            .with_preview_config(config.preview)
            .with_peer_limits(config.peer_limits)
            .with_expected_embedding_model(EMBEDDING_MODEL_ID)
            .with_lock_state_board(lock_state.clone())
            .with_camera_trust(Arc::clone(&camera_trust))
            .with_face_backoff_store(Arc::clone(&face_backoff))
            .with_lost_mode(lost_mode.clone())
            .with_unlock_grants(unlock_grants.clone())
            .with_lost_mode_sign(LostModeSign::new(
                config.lost_mode.lock_screen_sign,
                config.lost_mode.lock_screen_contact.clone(),
            ))
            .with_auth_config(config.auth);
    if let Some(ref board) = sonar_board {
        dispatcher_builder = dispatcher_builder.with_sonar_board(board.clone());
    }
    // The companion's remote unlock permit follows `[hwkey] mode` in every mode (GitHub #817,
    // owner decision of 2026-12-19), even if the key unlock below cannot be built.
    dispatcher_builder = dispatcher_builder.with_key_mode(config.hwkey.mode);
    if let Some(ref rule) = dead_man {
        dispatcher_builder = dispatcher_builder.with_dead_man_rule(Arc::clone(rule));
    }
    if let Some(ref gate) = proximity_gate {
        dispatcher_builder = dispatcher_builder.with_proximity_gate(gate.clone());
    }
    // Activity notice of a tap unlock (GitHub #684): the record `soos-remote` polls exists only
    // with `[proximity] tap_unlock = true`; off, the request kind is answered with a refusal.
    let tap_notice = proximity_settings.tap_unlock.then(TapNoticeBoard::new);
    if let Some(ref board) = tap_notice {
        dispatcher_builder = dispatcher_builder.with_tap_notice_board(board.clone());
    }
    // The rate limit shared by the tap unlock and the remote unlock (GitHub #684, owner decision
    // of 2026-12-23): only with `[proximity] tap_unlock = true`; off, `RemoteUnlockGate` is
    // answered exactly like `RemoteUnlockPermit`.
    let unlock_arbiter = proximity_settings.tap_unlock.then(UnlockArbiterBoard::new);
    if let Some(ref board) = unlock_arbiter {
        dispatcher_builder = dispatcher_builder.with_unlock_arbiter(board.clone());
    }
    // Unlock with a physical security key (GitHub #817, `[hwkey] mode`, off by default): the
    // dispatcher runs the PIN blind relay only behind a mode other than `off`.
    if config.hwkey.mode != soos_hwkey::KeyMode::Off {
        match soos_hwkey::KeyPolicy::new(
            config.hwkey.mode,
            config.hwkey.plain_stick,
            config.hwkey.lock_on_removal,
        ) {
            Ok(policy) => {
                let unlock = soos_daemon::hwkey_unlock::KeyUnlock::new(
                    policy,
                    soos_hwkey_adapter::CredentialStoreFile::system(),
                    Arc::new(soos_daemon::hwkey_unlock::SystemKeyOpener::new(
                        std::path::PathBuf::from(soos_hwkey_adapter::hidraw::SYSFS_HIDRAW),
                    )),
                );
                info!(
                    mode = config.hwkey.mode.as_str(),
                    plain_stick = config.hwkey.plain_stick,
                    "Security key unlock enabled"
                );
                if key_mode_timeout_too_short {
                    warn!(
                        connection_timeout_ms =
                            u64::try_from(drain_budget.as_millis()).unwrap_or(u64::MAX),
                        recommended_ms = soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS,
                        "[dispatcher] connection_timeout_ms is too short for a security key \
                         touch; raise it and the PAM timeout_ms to at least the recommended \
                         value, or key unlocks will fail closed"
                    );
                }
                dispatcher_builder = dispatcher_builder.with_hwkey_unlock(Arc::new(unlock));
            }
            Err(error) => error!(error = %error, "Security key unlock not enabled"),
        }
    }
    let dispatcher = Arc::new(dispatcher_builder);

    let (listener, socket_guard) = bind_socket(&config.socket).await?;
    health.set_socket_ready(true);

    let mut sigterm = signal(SignalKind::terminate())?;

    // Log camera lifecycle transitions (missing device, recovery, dead capture thread).
    let monitor_health = health.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(CAMERA_HEALTH_POLL_INTERVAL);
        let mut last = None;
        loop {
            ticker.tick().await;
            let current = monitor_health.camera_health();
            if current != last {
                match current {
                    Some(state) if state.is_operational() => {
                        info!(camera_state = %state, "Camera health changed");
                    }
                    Some(state) => {
                        warn!(camera_state = %state, "Camera health changed; camera not ready");
                    }
                    None => {}
                }
                last = current;
            }
        }
    });

    info!(
        status = %health.snapshot(),
        "soos-daemon initialized and listening for PAM requests"
    );

    // Type=notify (GitHub #203): report readiness only now that the socket is bound, so
    // Before=display-manager.service holds the greeter until PAM requests can be served.
    // GitHub #333: the CLOCK_MONOTONIC time read right before READY=1 is sent goes into the
    // message text (not a field the ANSI formatter styles), so the systemd acceptance harness
    // can require it to be no later than ActiveEnterTimestampMonotonic.
    match sd_notify::notify_ready() {
        Ok((NotifyOutcome::Sent, Some(us))) => {
            info!("Reported readiness to systemd (ready_sent_monotonic_us={us})");
        }
        Ok((NotifyOutcome::Sent, None)) => {
            info!("Reported readiness to systemd (ready_sent_monotonic_us=unknown)");
        }
        Ok((NotifyOutcome::NotSupervised, _)) => {}
        Err(err) => warn!(error = %err, "Failed to report readiness to systemd"),
    }

    // Face authentication re-arm after a camera change (GitHub #491): reads logind only while
    // a suspension is active; started after READY=1 like presence. Without the local-session
    // policy (harness mode, no logind) a suspension lasts until restart.
    let trust_monitor = if enforce_active_session {
        let (trust_stop, trust_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(soos_daemon::camera_trust::run_rearm_monitor(
            ZbusLogind::new(),
            Arc::clone(&camera_trust),
            trust_camera,
            trust_rx,
        ));
        Some((trust_stop, task))
    } else {
        None
    };

    // Proximity runner (GitHub #683): started after READY=1 like presence, only with a paired
    // phone; BlueZ and logind are reached lazily, every call under its deadline.
    let runtime_dir = config.socket.socket_dir.clone();
    let proximity_runner = match (proximity_gate.clone(), proximity_phone) {
        // The thresholds calibrated at pairing (GitHub #682); the defaults for a v1 record.
        (Some(gate), Some(phone)) => match ProximityMonitor::new(
            ZbusBluez::new(),
            *phone.device(),
            phone.proximity_config(),
            Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS),
            0,
        ) {
            Ok(monitor) => {
                let (stop, stop_rx) = tokio::sync::watch::channel(false);
                let gate_for_supervisor = gate.clone();
                let runner = ProximityRunner::new(
                    monitor,
                    gate,
                    proximity_settings.walk_away_timer(),
                    ZbusLogind::new(),
                )
                .with_status_dir(runtime_dir.clone());
                // Tap to unlock (GitHub #684, `[proximity] tap_unlock`, off by default): nothing
                // is built when it is off, so no challenge is ever written to the phone.
                let lost_probe = lost_mode.clone();
                let tap_driver = TapUnlockDriver::from_settings(
                    &proximity_settings,
                    *phone.device(),
                    ZbusBluez::new(),
                    ZbusLogind::new(),
                    runner.gate().clone(),
                    Arc::new(move || lost_probe.is_engaged()),
                    config.hwkey.mode.allows_remote_unlock(),
                    Arc::new(SystemAccountGuard::new()),
                );
                // An accepted tap unlock is written to the board the dispatcher answers from.
                let tap_driver = match (tap_driver, tap_notice.clone()) {
                    (Some(driver), Some(board)) => Some(driver.with_notice_board(board)),
                    (driver, _) => driver,
                };
                let tap_driver =
                    tap_driver.map(|driver| driver.with_unlock_grants(unlock_grants.clone()));
                // The tap limiter is shared with the remote unlock through the same board.
                let tap_driver = match (tap_driver, unlock_arbiter.as_ref()) {
                    (Some(driver), Some(board)) => Some(driver.with_unlock_arbiter(board.clone())),
                    (driver, _) => driver,
                };
                let runner_task = tokio::spawn(runner.run(stop_rx.clone()));
                let runner_abort = runner_task.abort_handle();
                let tap_abort = match tap_driver {
                    Some(driver) => {
                        if !config.hwkey.mode.allows_remote_unlock() {
                            warn!(
                                key_mode = config.hwkey.mode.as_str(),
                                "Proximity tap unlock is on but the security key mode requires \
                                 the key: every tap is refused"
                            );
                        }
                        if proximity_settings.tap_unlock_user.is_none() {
                            warn!(
                                "Proximity tap unlock is on but [proximity] tap_unlock_user is \
                                 not set: every tap is refused"
                            );
                        }
                        info!("Proximity tap unlock started");
                        // GitHub #917: BlueZ keeps the LE link through a GATT profile; the
                        // daemon never calls `Device1.Connect`.
                        let link = keep_link(PROXIMITY_SERVICE_UUID, stop_rx.clone());
                        Some((
                            tokio::spawn(driver.run(stop_rx.clone())).abort_handle(),
                            tokio::spawn(link),
                        ))
                    }
                    None if proximity_settings.tap_unlock => {
                        error!("Proximity tap unlock not started: the random source failed");
                        None
                    }
                    None => None,
                };
                // The supervisor refuses through the gate if the runner dies or stalls.
                let task = tokio::spawn(supervise_runner(
                    runner_task,
                    gate_for_supervisor,
                    stop_rx,
                    Some(runtime_dir.clone()),
                ));
                info!("Proximity runner started");
                Some((stop, task, runner_abort, tap_abort))
            }
            Err(err) => {
                error!(error = %err, "Proximity runner not started: invalid thresholds");
                None
            }
        },
        (Some(gate), None) => {
            // Not paired or refused store: no runner, one status record for `soos-admin`.
            if let Err(kind) = write_status(&runtime_dir, &gate.status()) {
                warn!(error = ?kind, "Proximity status file could not be written");
            }
            None
        }
        (None, _) => None,
    };

    // Lock on removal of a verified security key (GitHub #817, `[hwkey] lock_on_removal`, off
    // by default): one blocking thread polls sysfs and probes new FIDO keys silently, each step
    // bounded; a removal locks through the same logind client as the walk-away lock.
    let hwkey_runner = if config.hwkey.lock_on_removal {
        let monitor = soos_hwkey_adapter::RemovalMonitor::new(
            true,
            std::path::PathBuf::from(soos_hwkey_adapter::hidraw::SYSFS_HIDRAW),
            soos_hwkey_adapter::CredentialStoreFile::system(),
            soos_hwkey_adapter::HidrawOpener,
        );
        match soos_daemon::hwkey::spawn_removal_runner(
            monitor,
            ZbusLogind::new(),
            Duration::from_millis(soos_daemon::hwkey::REMOVAL_POLL_INTERVAL_MS),
            Some(runtime_dir.clone()),
        ) {
            Ok(runner) => {
                info!("Security key lock on removal started");
                Some(runner)
            }
            Err(kind) => {
                error!(error = ?kind, "Security key lock on removal not started");
                None
            }
        }
    } else {
        None
    };

    // Presence auto-unlock (GitHub #323): started only after READY=1, so startup never
    // waits for the system bus (the logind client connects lazily, with backoff).
    let presence = if config.presence.enabled && enforce_active_session {
        let (presence_stop, presence_rx) = tokio::sync::watch::channel(false);
        // GitHub #680: the opt-in eye-state model of the double-blink gesture, built only when
        // the gesture is configured and the deployed manifest attests it (blocking: file read,
        // hash, in-memory conversion and session build). Any other case passes no backend, so
        // every presence scan fails closed; it never falls back to "no intent required".
        let eye_state = {
            let pipeline_config = config.pipeline.clone();
            let gesture = config.presence_intent.gesture();
            tokio::task::spawn_blocking(move || {
                soos_daemon::eye_state_backend::load_eye_state_backend(&pipeline_config, gesture)
            })
            .await
            .unwrap_or(soos_daemon::eye_state_backend::EyeStateBackend::LoadFailed)
        };
        match eye_state.startup_notice() {
            Some(soos_daemon::eye_state_backend::StartupNotice::Info(text)) => info!("{text}"),
            Some(soos_daemon::eye_state_backend::StartupNotice::Warn(text)) => warn!("{text}"),
            None => {}
        }
        let worker = PresenceWorker::new(
            config.presence.clone(),
            ZbusLogind::new(),
            SysfsDisplayProbe::new(PathBuf::from(DEFAULT_DRM_SYSFS_DIR)),
            PresenceSwitch::new(PathBuf::from(DEFAULT_KILL_SWITCH_DIR))
                .with_lost_mode(lost_mode.clone()),
            SystemAccountGuard::new(),
            presence_components,
            presence_gate,
        )
        .with_expected_embedding_model(EMBEDDING_MODEL_ID)
        .with_lock_state_board(lock_state.clone())
        .with_camera_trust(Arc::clone(&camera_trust))
        .with_face_backoff_store(Arc::clone(&face_backoff))
        .with_unlock_grants(unlock_grants.clone())
        // GitHub #685: a face too far from the screen never unlocks.
        .with_min_face_ratio(config.presence_face_distance.min_face_ratio)
        // GitHub #686: opt-in attention gate (`[presence] attention = "head"`).
        .with_attention(config.presence_attention.gate())
        // GitHub #680: opt-in double-blink intent gesture, read by the attested eye-state
        // backend; without it (model missing or not loaded) every presence scan fails closed.
        .with_intent(config.presence_intent.gesture(), eye_state.estimator())
        // GitHub #516: a verified face unlocks only after the room was seen empty in usable
        // light during this lock period.
        .with_absence_arm()
        // GitHub #811: opt-in maximum security mode (`[presence] absence_lock = "on"`).
        .with_absence_lock(config.presence_absence_lock)
        .with_camera_refusal_check({
            let pipeline = config.pipeline.clone();
            Arc::new(move || {
                pipeline_camera_refusal(
                    &pipeline,
                    &soos_camera_v4l::SystemCameraEnumerator::default(),
                )
                .is_some()
            })
        })
        // GitHub #817: `key_only` and `key_and_face` require the key, which presence cannot
        // ask for: presence never unlocks then (the absence lock keeps locking).
        .with_key_mode(
            config.hwkey.mode.allows_presence_unlock(),
            config.hwkey.mode.as_str(),
        );
        // GitHub #819 PR 3: experimental sonar (`[presence] sonar_enabled = true`), only with
        // the absence lock on (checked at startup); it can only keep the camera off.
        let worker = match sonar_board {
            Some(board) => {
                info!(
                    max_unconfirmed_s = config.presence_sonar.max_unconfirmed_s,
                    "Experimental sonar on: a fresh sonar `present` may keep the camera off \
                     during the absence watch; the camera still confirms the owner at least \
                     every max_unconfirmed_s and before any lock; the sonar never unlocks"
                );
                worker.with_sonar(config.presence_sonar, board)
            }
            None => worker,
        };
        if config.presence_absence_lock.mode == AbsenceLockMode::On {
            info!(
                delay_s = config.presence_absence_lock.delay_s,
                "Absence lock on: the camera samples the owner while the session is unlocked and \
                 the owner's seat sessions lock once the owner is not seen for the delay"
            );
            if templates_without_colour > 0 {
                warn!(
                    "[presence] absence_lock is on and some faces were enrolled before soos used \
                     colour cameras only: if yours is not recognized, the session locks again \
                     after each unlock until you enrol it again"
                );
            }
        }
        let worker = match dead_man {
            Some(ref rule) => worker.with_dead_man_rule(Arc::clone(rule)),
            None => worker,
        };
        let worker = match proximity_gate {
            Some(ref gate) => worker.with_proximity_gate(gate.clone()),
            None => worker,
        };
        let worker_task = tokio::spawn(worker.run(presence_rx));
        let worker_abort = worker_task.abort_handle();
        // A dead worker never unlocks: a panic is logged once and never respawned.
        let monitor = tokio::spawn(async move {
            if let Err(err) = worker_task.await {
                if err.is_panic() {
                    error!("presence worker stopped; auto-unlock disabled until restart");
                }
            }
        });
        info!("Presence auto-unlock of locked local sessions started");
        Some((presence_stop, worker_abort, monitor))
    } else if config.presence_absence_lock.mode == AbsenceLockMode::On {
        // GitHub #811: the absence lock runs inside the presence worker, which needs the
        // local-session policy; never leave the owner believing it is on.
        warn!(
            "[presence] absence_lock is on but the presence worker is not started \
             ([dispatcher] enforce_active_session = false): the absence lock is inactive"
        );
        None
    } else {
        info!(
            enabled = config.presence.enabled,
            enforce_active_session,
            "Presence auto-unlock not started ([presence] enabled = false, or the \
             local-session policy is disabled in this harness mode)"
        );
        None
    };

    let shutdown_signal = async {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("Received SIGINT signal; shutting down gracefully");
            }
            _ = sigterm.recv() => {
                info!("Received SIGTERM signal; shutting down gracefully");
            }
        }
    };

    let mut tasks = ConnectionTasks::new();
    accept_until_shutdown(
        &listener,
        Arc::clone(&dispatcher),
        &mut tasks,
        shutdown_signal,
    )
    .await;

    // Stop the presence worker first: no new scan and no unlock after the stop signal; a
    // worker that does not return in time is aborted (GitHub #323).
    if let Some((presence_stop, worker_abort, monitor)) = presence {
        let _ = presence_stop.send(true);
        if tokio::time::timeout(drain_budget.min(PRESENCE_STOP_BUDGET), monitor)
            .await
            .is_err()
        {
            warn!("Presence worker did not stop within its budget; aborting it");
        }
        worker_abort.abort();
    }

    if let Some((stop, task, runner_abort, tap_abort)) = proximity_runner {
        let _ = stop.send(true);
        let abort = task.abort_handle();
        if tokio::time::timeout(PROXIMITY_STOP_BUDGET, task)
            .await
            .is_err()
        {
            abort.abort();
            runner_abort.abort();
        }
        // The tap task holds no state worth a graceful stop: aborted after the stop signal. The
        // link task tries one bounded unregister within the stop budget, then is aborted; closing
        // its connection makes BlueZ drop the GATT profile anyway.
        if let Some((tap_abort, link)) = tap_abort {
            tap_abort.abort();
            let link_abort = link.abort_handle();
            if tokio::time::timeout(PROXIMITY_STOP_BUDGET, link)
                .await
                .is_err()
            {
                link_abort.abort();
            }
        }
    }
    if proximity_gate.is_some() {
        remove_status(&runtime_dir);
    }

    if let Some(runner) = hwkey_runner {
        runner.stop(HWKEY_STOP_BUDGET).await;
    }
    lost_mode_lock.stop();

    if let Some((trust_stop, task)) = trust_monitor {
        let _ = trust_stop.send(true);
        task.abort();
    }

    // Stop accepting and unlink the socket before draining, so no new PAM client can
    // connect to a daemon that is going away (GitHub #259).
    drop(listener);
    if let Err(err) = sd_notify::notify_stopping() {
        warn!(error = %err, "Failed to report shutdown to systemd");
    }
    health.set_socket_ready(false);
    drop(socket_guard);

    let drain_started = Instant::now();
    let report = tasks.drain(drain_budget).await;
    if !report.is_clean() {
        warn!(
            panicked = report.panicked,
            aborted = report.aborted,
            "Some connections ended without a verdict during shutdown (fail-closed)"
        );
    }
    // Spoof evidence writes spawned by those handlers get what is left of the same
    // one-connection_timeout budget (GitHub #287).
    let evidence_budget = drain_budget.saturating_sub(drain_started.elapsed());
    let evidence_report = dispatcher.evidence_writes().drain(evidence_budget).await;
    if !evidence_report.is_clean() {
        warn!(
            panicked = evidence_report.panicked,
            abandoned = evidence_report.aborted,
            "Some evidence writes did not finish before shutdown"
        );
    }
    info!("soos-daemon terminated cleanly");
    Ok(remaining_budget(
        drain_started,
        drain_budget,
        Instant::now(),
    ))
}

/// Builds the Tokio runtime explicitly instead of the `tokio::main` attribute, whose runtime drop waits
/// without bound for every blocking job (GitHub #289): `shutdown_runtime` gives the blocking
/// pool what is left of the shutdown budget, then exits without awaiting abandoned jobs.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    // GitHub #441: the check returns before the runtime, logging, the panic hook, mlockall, the
    // pipeline, the camera, the models and the socket exist.
    if cli.check_config {
        std::process::exit(i32::from(run_check_config(cli.config.as_deref())));
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    match runtime.block_on(run(cli)) {
        Ok(remaining) => {
            shutdown_runtime(runtime, remaining);
            Ok(())
        }
        Err(err) => {
            // Startup failed before any connection was served: no tracked work to wait for.
            shutdown_runtime(runtime, Duration::ZERO);
            Err(err)
        }
    }
}
