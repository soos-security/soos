//! Contract tests for security review 2026-11-10 batch 9 (GitHub #486): per-service
//! elevation policy (DIPC-04 / GitHub #512), the lost-mode latch (PPHY-02 / GitHub #570) and
//! the shadow password-lock refusal on the `Auth` path (PSTKB-01 / GitHub #579).
//!
//! PAM-02 (fail-closed kill switches) and PAM-03 (service aliases) are covered in
//! `crates/pam/tests/config_tests.rs` and `crates/admin-cli/tests/it/gdm_flag_path_tests.rs`;
//! this file covers only the daemon-side mechanisms.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::account_binding::PasswordLockFn;
use soos_daemon::config::{AuthConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dead_man::{BootClock, DeadManRule};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::lost_mode::LostMode;
use soos_daemon::pipeline::{PipelineComponents, EMBEDDING_MODEL_ID};
use soos_daemon::presence::account::PasswordLock;
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{AuthorizationEngine, RateLimitConfig, RateLimiter, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn always_not_locked(_account: &str) -> PasswordLock {
    PasswordLock::NotLocked
}

fn always_locked(_account: &str) -> PasswordLock {
    PasswordLock::Locked
}

struct Fixture {
    dispatcher: Arc<ConnectionDispatcher>,
    camera: Arc<MockCameraManager>,
    sock_path: PathBuf,
    uid: u32,
    _temp: tempfile::TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.camera.stop();
    }
}

/// A dispatcher with a matching template for the current UID, exactly like
/// `template_account_binding_tests.rs`'s fixture, but configurable with an elevation policy,
/// a lost-mode latch and a password-lock classifier (defaulting to `NotLocked`, so a test
/// that does not care about PSTKB-01 still reaches a match).
async fn fixture(
    elevation: ElevationPolicy,
    lost_mode: Option<LostMode>,
    password_lock_fn: PasswordLockFn,
) -> Fixture {
    fixture_with_dead_man(elevation, lost_mode, password_lock_fn, None).await
}

/// [`fixture`] plus an optional dead-man rule (DMR13–DMR15).
async fn fixture_with_dead_man(
    elevation: ElevationPolicy,
    lost_mode: Option<LostMode>,
    password_lock_fn: PasswordLockFn,
    dead_man: Option<Arc<DeadManRule>>,
) -> Fixture {
    let auth = AuthConfig {
        elevation,
        ..AuthConfig::default()
    };
    fixture_with_auth(auth, lost_mode, password_lock_fn, dead_man).await
}

/// [`fixture_with_dead_man`] with a whole `[auth]` table (GitHub #927).
async fn fixture_with_auth(
    auth: AuthConfig,
    lost_mode: Option<LostMode>,
    password_lock_fn: PasswordLockFn,
    dead_man: Option<Arc<DeadManRule>>,
) -> Fixture {
    let temp = tempdir().unwrap();
    let sock_path = temp.path().join("daemon.sock");
    let bio_store = Arc::new(
        BiometricStore::new(
            temp.path().join("biometrics"),
            BioMasterKey::generate().unwrap(),
        )
        .unwrap(),
    );
    let ev_dir = temp.path().join("evidence");
    std::fs::create_dir_all(&ev_dir).unwrap();
    let evidence_store = Arc::new(EvidenceStore::new(
        EvidenceConfig {
            enabled: false,
            base_dir: ev_dir,
            retention_days: 7,
            daily_cap_per_uid: 3,
            key_path: temp.path().join("evidence.key"),
        },
        EvMasterKey::generate().unwrap(),
    ));

    let camera = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(320, 240)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(PixelFormat::Rgb24)
            .warmup_frames(0)
            .build(),
    ));
    let mut frame = None;
    for _ in 0..100 {
        if let Some(f) = camera.latest_frame() {
            frame = Some(f);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let frame = frame.expect("mock camera frame");

    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        VisionPipelineConfig {
            min_face_confidence: 0.70,
            match_threshold: 0.45,
            pad_threshold: 0.80,
            target_width: 112,
            target_height: 112,
            // GitHub #632: the mock detector's centered box is sized for a 640x480 frame
            // (`MockFaceDetector::new_centered_face(640, 480, ..)` above) while the mock
            // camera this fixture builds captures 320x240 frames; the PAD-context-scale
            // gate correctly rejects that mismatched geometry as too close. This fixture
            // tests the service scope, lost mode, elevation and password-lock clauses, not
            // GitHub #632, so the gate is disabled here, exactly as in the other shared
            // daemon fixtures; `crates/daemon/tests/it/consensus_face_too_close_tests.rs` and
            // `crates/vision/tests/pad_context_scale_tests.rs` exercise it directly with
            // self-consistent geometry.
            min_pad_context_scale: 0.0,
            ..Default::default()
        },
    ));
    let enrolled = vision
        .process_frame(&frame)
        .unwrap()
        .embedding
        .as_slice()
        .to_vec();

    let uid = nix::unistd::getuid().as_raw();
    let template = BiometricTemplate::new(
        uid,
        EMBEDDING_MODEL_ID.into(),
        "2.0.0".into(),
        1,
        zeroize::Zeroizing::new(enrolled),
    )
    .unwrap();
    bio_store.enroll(&template).unwrap();

    let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
        ThresholdConfig::default(),
        RateLimiter::new(RateLimitConfig::new(10, 60_000_000_000)),
    )));
    let components =
        PipelineComponents::new(camera.clone(), vision, bio_store, evidence_store, policy);

    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(camera.is_ready());
    health.set_models_verified(true);

    let mut dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
        },
        health,
        components,
    )
    .with_expected_embedding_model(EMBEDDING_MODEL_ID)
    .with_password_lock_fn(password_lock_fn)
    .with_auth_config(auth);
    if let Some(lost_mode) = lost_mode {
        dispatcher = dispatcher.with_lost_mode(lost_mode);
    }
    if let Some(dead_man) = dead_man {
        dispatcher = dispatcher.with_dead_man_rule(dead_man);
    }

    Fixture {
        dispatcher: Arc::new(dispatcher),
        camera,
        sock_path,
        uid,
        _temp: temp,
    }
}

async fn send(fx: &Fixture, req: Request) -> Response {
    // A test that sends twice over the same fixture (e.g. arm-then-arm-again for PPHY-02)
    // must remove the previous listener's socket file first: dropping a `UnixListener` does
    // not unlink the path it bound.
    let _ = std::fs::remove_file(&fx.sock_path);
    let listener = UnixListener::bind(&fx.sock_path).unwrap();
    let disp = fx.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let mut client = UnixStream::connect(&fx.sock_path).await.unwrap();
    client.write_all(&encode(&req).unwrap()).await.unwrap();
    client.flush().await.unwrap();
    let mut len = [0u8; 4];
    client.read_exact(&mut len).await.unwrap();
    let body_len = u32::from_be_bytes(len) as usize;
    let mut buf = vec![0u8; 4 + body_len];
    buf[..4].copy_from_slice(&len);
    client.read_exact(&mut buf[4..]).await.unwrap();
    decode::<Response>(&buf).unwrap()
}

fn auth_request(uid: u32, service: &str) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [7u8; 32],
        uid_hint: uid,
        service: service.into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn lost_mode_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::LostMode,
        request_id: [8u8; 32],
        uid_hint: uid,
        service: String::new(),
        deadline_monotonic_ns: u64::MAX,
    }
}

// ---------------------------------------------------------------------------
// DIPC-04 (GitHub #512): `[auth] elevation` policy.
// ---------------------------------------------------------------------------

/// The seven privilege-granting service names of the owner ruling (ADR 2026-12-03): every
/// canonical name plus its aliases.
const ELEVATION_SERVICE_NAMES: [&str; 7] = [
    "sudo",
    "sudo-i",
    "su",
    "su-l",
    "runuser",
    "runuser-l",
    "polkit-1",
];

/// The shipped default (what `ElevationPolicy::default()` and `AuthConfig::default()` give,
/// the policy of every daemon without an `[auth]` table) refuses face for every
/// privilege-granting service and every alias, before any match: face is opt-in there.
#[tokio::test]
async fn test_dipc04_shipped_default_refuses_every_elevation_service() {
    assert_eq!(AuthConfig::default().elevation, ElevationPolicy::Deny);
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    for service in ELEVATION_SERVICE_NAMES {
        let resp = send(&fx, auth_request(fx.uid, service)).await;
        assert_eq!(resp.verdict, Verdict::Unavailable, "service `{service}`");
        assert_eq!(
            resp.reason_class,
            ReasonClass::PolicyRefused,
            "service `{service}`"
        );
    }
}

/// The shipped default leaves non-privilege services (lock screens, display managers,
/// console login) answering face exactly as before.
#[tokio::test]
async fn test_dipc04_shipped_default_does_not_affect_non_elevation_services() {
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    for service in ["swaylock", "gdm-password", "login"] {
        let resp = send(&fx, auth_request(fx.uid, service)).await;
        assert_eq!(resp.verdict, Verdict::Allow, "service `{service}`");
        assert_eq!(
            resp.reason_class,
            ReasonClass::FaceMatch,
            "service `{service}`"
        );
    }
}

/// The escape hatch: an owner who wrote `[auth] elevation = "allow"` gets face for every
/// privilege-granting service again, a `sudo` `Auth` reaches the match and is allowed.
#[tokio::test]
async fn test_dipc04_explicit_allow_lets_every_elevation_service_through() {
    let fx = fixture(ElevationPolicy::Allow, None, always_not_locked).await;
    for service in ELEVATION_SERVICE_NAMES {
        let resp = send(&fx, auth_request(fx.uid, service)).await;
        assert_eq!(resp.verdict, Verdict::Allow, "service `{service}`");
        assert_eq!(
            resp.reason_class,
            ReasonClass::FaceMatch,
            "service `{service}`"
        );
    }
}

/// The escape hatch end to end: the TOML an owner copies from `Docs/DAEMON.md`, parsed by the
/// real config loader, wired through `with_auth_config` exactly as `main.rs` does, turns a
/// refused `sudo` into an allowed one.
#[tokio::test]
async fn test_dipc04_documented_toml_example_reenables_sudo() {
    let config =
        soos_daemon::config::DaemonConfig::from_toml_str("[auth]\nelevation = \"allow\"\n")
            .unwrap();
    let fx = fixture(config.auth.elevation, None, always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

/// With an explicit `Deny`, a `sudo` `Auth` is refused before any match, with `PolicyRefused`.
#[tokio::test]
async fn test_dipc04_deny_refuses_sudo() {
    let fx = fixture(ElevationPolicy::Deny, None, always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
}

/// With `Deny`, the alias `sudo-i` is refused too (GitHub #560 canonicalisation applied in
/// the daemon as well as in the PAM module).
#[tokio::test]
async fn test_dipc04_deny_refuses_sudo_alias() {
    let fx = fixture(ElevationPolicy::Deny, None, always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo-i")).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
}

/// With `Deny`, a non-elevation service (e.g. a lock screen) is unaffected.
#[tokio::test]
async fn test_dipc04_deny_does_not_affect_non_elevation_services() {
    let fx = fixture(ElevationPolicy::Deny, None, always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "swaylock")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

// ---------------------------------------------------------------------------
// GitHub #927 (audit F-001): under the default, face only for known services.
// ---------------------------------------------------------------------------

/// Names no version of soos ever listed as privilege-granting before #927, plus near misses of
/// a listed lock screen.
const UNLISTED_SERVICES: [&str; 12] = [
    "doas",
    "please",
    "chsh",
    "chfn",
    "site-setuid-helper",
    "pam_soos",
    "sshd",
    "",
    "Swaylock",
    "swaylock ",
    "swaylock-evil",
    "my-swaylock",
];

fn auth_from_toml(toml: &str) -> AuthConfig {
    soos_daemon::config::DaemonConfig::from_toml_str(toml)
        .unwrap()
        .auth
}

async fn assert_refused(fx: &Fixture, service: &str) {
    let resp = send(fx, auth_request(fx.uid, service)).await;
    assert_eq!(
        (resp.verdict, resp.reason_class),
        (Verdict::Unavailable, ReasonClass::PolicyRefused),
        "service {service:?}"
    );
}

async fn assert_matched(fx: &Fixture, service: &str) {
    let resp = send(fx, auth_request(fx.uid, service)).await;
    assert_eq!(
        (resp.verdict, resp.reason_class),
        (Verdict::Allow, ReasonClass::FaceMatch),
        "service {service:?}"
    );
}

/// The finding itself: `doas`, `please` and any name the daemon does not know are refused like
/// `sudo`, although the face would match.
#[tokio::test]
async fn test_efs1_default_refuses_every_unlisted_service() {
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    for service in UNLISTED_SERVICES {
        assert_refused(&fx, service).await;
    }
    // The rig does match a face: the refusals above are the policy's.
    assert_matched(&fx, "swaylock").await;
}

/// Every supported login and lock screen, and the `soos-admin test-pam` diagnostic, still reach
/// the face. The names are written out: an entry removed from the list by mistake fails here.
#[tokio::test]
async fn test_efs2_default_still_serves_logins_and_lock_screens() {
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    // Three rigs: the fixture's limiter allows 10 attempts per window.
    let fx2 = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    let fx3 = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    for service in [
        "login",
        "gdm-password",
        "sddm",
        "lightdm",
        "plasmalogin",
        "greetd",
        "ly",
        "lxdm",
    ] {
        assert_matched(&fx, service).await;
    }
    for service in [
        "cosmic-greeter",
        "hyprlock",
        "swaylock",
        "swaylock-plugin",
        "gtklock",
        "waylock",
        "i3lock",
        "physlock",
    ] {
        assert_matched(&fx2, service).await;
    }
    for service in [
        "vlock",
        "kde",
        "xscreensaver",
        "xfce4-screensaver",
        "mate-screensaver",
        "cinnamon-screensaver",
        "soos-admin",
    ] {
        assert_matched(&fx3, service).await;
    }
}

/// `elevation = "allow"` accepts every service, as before #927.
#[tokio::test]
async fn test_efs3_explicit_allow_serves_unlisted_services_as_before() {
    let fx = fixture(ElevationPolicy::Allow, None, always_not_locked).await;
    for service in ["doas", "please", "chsh", "site-setuid-helper", "pam_soos"] {
        assert_matched(&fx, service).await;
    }
}

/// `extra_face_services` adds exactly the names it lists, through the real loader, and opens
/// nothing else.
#[tokio::test]
async fn test_efs4_extra_face_services_add_only_the_listed_names() {
    let auth = auth_from_toml("[auth]\nextra_face_services = [\"mylock\", \"other.lock\"]\n");
    let fx = fixture_with_auth(auth, None, always_not_locked, None).await;
    assert_matched(&fx, "mylock").await;
    assert_matched(&fx, "other.lock").await;
    assert_matched(&fx, "swaylock").await;
    for service in [
        "sudo", "sudo-i", "doas", "polkit-1", "mylock2", "MyLock", "mylock ",
    ] {
        assert_refused(&fx, service).await;
    }
}

/// A refusal costs no attempt and wakes no camera, so an unlisted tool cannot use up the
/// attempts of the lock screen.
#[tokio::test]
async fn test_efs5_a_refused_service_costs_no_attempt() {
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    for _ in 0..12 {
        assert_refused(&fx, "doas").await;
    }
    assert_matched(&fx, "swaylock").await;
}

/// The refused name is chosen by the peer: it must not be able to write its own journal line.
#[tokio::test]
async fn test_efs8_refused_service_name_is_escaped_in_the_log() {
    let fx = fixture(ElevationPolicy::default(), None, always_not_locked).await;
    let (logs, _guard) = crate::common::capture_logs();
    assert_refused(&fx, "x\nFORGED \u{1b}[31mline").await;
    let text = logs.contents();
    let line = text
        .lines()
        .find(|l| l.contains("extra_face_services"))
        .unwrap_or_else(|| panic!("the refusal must name the key: {text}"));
    assert!(line.contains(r"x\nFORGED"), "{line}");
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(!text.lines().any(|l| l.starts_with("FORGED")), "{text}");
}

// ---------------------------------------------------------------------------
// PPHY-02 (GitHub #570): lost mode.
// ---------------------------------------------------------------------------

/// No lost-mode latch wired (every pre-existing harness): a `LostMode` request is refused,
/// never silently accepted, and `Auth` is unaffected.
#[tokio::test]
async fn test_pphy02_lost_mode_request_without_a_latch_is_unavailable() {
    let fx = fixture(ElevationPolicy::Allow, None, always_not_locked).await;
    let resp = send(&fx, lost_mode_request(fx.uid)).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::InternalError);
}

/// A latch wired but not armed: `Auth` proceeds normally.
#[tokio::test]
async fn test_pphy02_unarmed_latch_does_not_affect_auth() {
    let temp = tempdir().unwrap();
    let latch = LostMode::new(temp.path().to_path_buf());
    let fx = fixture(ElevationPolicy::Allow, Some(latch), always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
}

/// Arming lost mode for one's own UID succeeds and is idempotent; the second request reports
/// `AlreadyArmed` behaviour (still `Allow`/`PolicyRefused`, nothing extra written).
#[tokio::test]
async fn test_pphy02_owner_can_arm_lost_mode_for_itself() {
    let temp = tempdir().unwrap();
    let latch = LostMode::new(temp.path().to_path_buf());
    let fx = fixture(
        ElevationPolicy::Allow,
        Some(latch.clone()),
        always_not_locked,
    )
    .await;
    let first = send(&fx, lost_mode_request(fx.uid)).await;
    assert_eq!(first.verdict, Verdict::Allow);
    assert_eq!(first.reason_class, ReasonClass::PolicyRefused);
    assert!(latch.is_engaged());

    let second = send(&fx, lost_mode_request(fx.uid)).await;
    assert_eq!(second.verdict, Verdict::Allow);
    assert_eq!(second.reason_class, ReasonClass::PolicyRefused);
}

/// Once armed, the very next `Auth` request (for the same, or any, UID the daemon would
/// otherwise serve) is refused with `PolicyRefused`, before any pipeline step.
#[tokio::test]
async fn test_pphy02_armed_latch_refuses_auth() {
    let temp = tempdir().unwrap();
    let latch = LostMode::new(temp.path().to_path_buf());
    latch.arm().unwrap();
    let fx = fixture(ElevationPolicy::Allow, Some(latch), always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
}

// ---------------------------------------------------------------------------
// PSTKB-01 (GitHub #579): the shadow password-lock refusal.
// ---------------------------------------------------------------------------

/// A locked shadow password refuses an otherwise-matching `Auth`, with `PolicyRefused`.
#[tokio::test]
async fn test_pstkb01_locked_password_refuses_auth() {
    let fx = fixture(ElevationPolicy::Allow, None, always_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
}

/// A classifier reporting `NotLocked` (the fixture default) lets the match proceed, proving
/// the refusal above is not merely "always refuse".
#[tokio::test]
async fn test_pstkb01_not_locked_password_lets_auth_proceed() {
    let fx = fixture(ElevationPolicy::Allow, None, always_not_locked).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

/// `Undeterminable` (no classifier opinion: the common case for NSS-only and
/// `systemd-homed` accounts) never refuses — only a positive, determinable lock does.
#[tokio::test]
async fn test_pstkb01_undeterminable_password_lock_does_not_refuse() {
    fn always_undeterminable(_account: &str) -> PasswordLock {
        PasswordLock::Undeterminable
    }
    let fx = fixture(ElevationPolicy::Allow, None, always_undeterminable).await;
    let resp = send(&fx, auth_request(fx.uid, "sudo")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

// ---------------------------------------------------------------------------
// PPHY-02 dead-man rule (GitHub #570, batch 9 / #486): dispatcher clauses.
// ---------------------------------------------------------------------------

const HOUR_NS: u64 = 3_600_000_000_000;

fn settable_clock(now: &Arc<std::sync::atomic::AtomicU64>) -> BootClock {
    let now = Arc::clone(now);
    Arc::new(move || Ok(now.load(std::sync::atomic::Ordering::SeqCst)))
}

/// DMR13: once the window has expired, the next `Auth` arms the latch and is refused with
/// `PolicyRefused`, before any match.
#[tokio::test]
async fn test_dmr13_expired_dead_man_arms_lost_mode_and_refuses_auth() {
    let temp = tempdir().unwrap();
    let now = Arc::new(std::sync::atomic::AtomicU64::new(HOUR_NS));
    let latch = LostMode::new(temp.path().to_path_buf());
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    let fx = fixture_with_dead_man(
        ElevationPolicy::Allow,
        Some(latch.clone()),
        always_not_locked,
        Some(dead_man),
    )
    .await;
    now.store(2 * HOUR_NS + 1, std::sync::atomic::Ordering::SeqCst);
    let resp = send(&fx, auth_request(fx.uid, "swaylock")).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
    assert!(latch.is_engaged());
}

/// DMR14: inside the window `Auth` proceeds, and a face `Allow` restarts the countdown.
#[tokio::test]
async fn test_dmr14_face_allow_restarts_the_dead_man_countdown() {
    let temp = tempdir().unwrap();
    let now = Arc::new(std::sync::atomic::AtomicU64::new(HOUR_NS));
    let latch = LostMode::new(temp.path().to_path_buf());
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    let fx = fixture_with_dead_man(
        ElevationPolicy::Allow,
        Some(latch.clone()),
        always_not_locked,
        Some(Arc::clone(&dead_man)),
    )
    .await;
    now.store(HOUR_NS + HOUR_NS / 2, std::sync::atomic::Ordering::SeqCst);
    let resp = send(&fx, auth_request(fx.uid, "swaylock")).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(dead_man.last_success_ns(), HOUR_NS + HOUR_NS / 2);
    assert!(!latch.is_engaged());
}

/// DMR15: a root peer's `PasswordSucceeded` restarts the countdown; an unprivileged peer's
/// does not (the trust rule of the face back-off reset, GitHub #507). Changed with the owner's
/// agreement of 2026-12-28 (GitHub #925): the event names the enrolled UID (formerly 1000).
#[tokio::test]
async fn test_dmr15_only_a_root_password_success_restarts_the_countdown() {
    use soos_protocol::types::{Event, EventKind};

    let temp = tempdir().unwrap();
    let now = Arc::new(std::sync::atomic::AtomicU64::new(HOUR_NS));
    let latch = LostMode::new(temp.path().to_path_buf());
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    let fx = fixture_with_dead_man(
        ElevationPolicy::Allow,
        Some(latch),
        always_not_locked,
        Some(Arc::clone(&dead_man)),
    )
    .await;
    let event = Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordSucceeded,
        request_id: None,
        uid: Some(fx.uid),
        service: "login".into(),
        timestamp_monotonic_ns: 0,
    };
    now.store(HOUR_NS + 10, std::sync::atomic::Ordering::SeqCst);
    let _ = fx.dispatcher.apply_password_succeeded(1000, &event).await;
    assert_eq!(
        dead_man.last_success_ns(),
        HOUR_NS,
        "unprivileged peer ignored"
    );
    let _ = fx.dispatcher.apply_password_succeeded(0, &event).await;
    assert_eq!(
        dead_man.last_success_ns(),
        HOUR_NS + 10,
        "root peer honoured"
    );
}

/// DMR18 (GitHub #925, #926): the password of an enrolled account restarts the countdown,
/// through `sudo` too; an account without a face template or with a failed lookup does not.
#[tokio::test]
async fn test_dmr18_only_an_enrolled_account_restarts_the_countdown_by_password() {
    use soos_protocol::types::{Event, EventKind};

    let temp = tempdir().unwrap();
    let now = Arc::new(std::sync::atomic::AtomicU64::new(HOUR_NS));
    let latch = LostMode::new(temp.path().to_path_buf());
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    let fx = fixture_with_dead_man(
        ElevationPolicy::Deny,
        Some(latch),
        always_not_locked,
        Some(Arc::clone(&dead_man)),
    )
    .await;
    let password = |uid: u32, service: &str| Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordSucceeded,
        request_id: None,
        uid: Some(uid),
        service: service.into(),
        timestamp_monotonic_ns: 0,
    };
    now.store(HOUR_NS + 10, std::sync::atomic::Ordering::SeqCst);
    let not_enrolled = password(fx.uid.wrapping_add(1), "login");
    let _ = fx
        .dispatcher
        .apply_password_succeeded(0, &not_enrolled)
        .await;
    assert_eq!(dead_man.last_success_ns(), HOUR_NS, "not enrolled");

    // The store refuses a template that is a symbolic link: the lookup fails (fail closed).
    let store = fx._temp.path().join("biometrics");
    let link = store.join(format!("{}.cbor.enc", fx.uid.wrapping_add(2)));
    std::os::unix::fs::symlink(store.join(format!("{}.cbor.enc", fx.uid)), link).unwrap();
    let failed_lookup = password(fx.uid.wrapping_add(2), "login");
    let _ = fx
        .dispatcher
        .apply_password_succeeded(0, &failed_lookup)
        .await;
    assert_eq!(dead_man.last_success_ns(), HOUR_NS, "failed lookup");

    let sudo = password(fx.uid, "sudo");
    let _ = fx.dispatcher.apply_password_succeeded(0, &sudo).await;
    assert_eq!(dead_man.last_success_ns(), HOUR_NS + 10, "enrolled, sudo");
}
