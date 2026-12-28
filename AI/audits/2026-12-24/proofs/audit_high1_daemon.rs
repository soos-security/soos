//! Audit 2026-12-24, batch high-1, proofs by verifier V-high-1-repro on the daemon crate
//! (one file, one build): findings F-001, F-002 (daemon side), F-003 and F-006.
//!
//! The dispatcher fixture is the one of `tests/it/face_service_scope_tests.rs` (mock camera,
//! mock models, a matching template for the test UID, temporary directories), with one more
//! optional knob (`[hwkey] mode`). Nothing here talks to the system bus or to a real socket of
//! the product. Copy to `crates/daemon/tests/audit_high1_daemon.rs`.

#![allow(
    dead_code,
    unused_imports,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::account_binding::PasswordLockFn;
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::config::{AuthConfig, DaemonConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dead_man::{BootClock, DeadManRule};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::lost_mode::LostMode;
use soos_daemon::pipeline::{PipelineComponents, EMBEDDING_MODEL_ID};
use soos_daemon::presence::account::PasswordLock;
use soos_daemon::proximity::{BluezAdapter, BluezError, ProximityMonitor};
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_hwkey::{KeyMode, KeyPolicy};
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{
    AuthorizationEngine, FaceBackoffConfig, RateLimitConfig, RateLimiter, ThresholdConfig,
};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{
    Event, EventKind, ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION,
};
use soos_proximity::{
    DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, ProximityConfig, ProximityState,
    DEVICE_ID_LEN, PUBLIC_KEY_LEN,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn always_not_locked(_account: &str) -> PasswordLock {
    PasswordLock::NotLocked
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

/// The fixture of `face_service_scope_tests.rs`; `key_mode` wires `with_key_mode` only (no
/// `with_hwkey_unlock`), which is the state `main.rs` leaves when `KeyPolicy::new` fails.
async fn fixture(elevation: ElevationPolicy, key_mode: Option<KeyMode>) -> Fixture {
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

    let lock_fn: PasswordLockFn = always_not_locked;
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
    .with_password_lock_fn(lock_fn)
    .with_auth_config(AuthConfig { elevation });
    if let Some(mode) = key_mode {
        dispatcher = dispatcher.with_key_mode(mode);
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

fn auth_request(uid: u32, service: &str, id: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [id; 32],
        uid_hint: uid,
        service: service.into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

// ---------------------------------------------------------------------------------------------
// F-001: the default `[auth] elevation = "deny"` and a privilege-granting service that is not
// one of the four listed names.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn f001_default_deny_refuses_sudo_but_answers_doas_with_a_face_allow() {
    assert_eq!(AuthConfig::default().elevation, ElevationPolicy::Deny);
    let fx = fixture(ElevationPolicy::default(), None).await;

    // Control: the listed names are refused before any match.
    for (i, service) in ["sudo", "su", "runuser", "polkit-1"].into_iter().enumerate() {
        let resp = send(&fx, auth_request(fx.uid, service, 0x10 + i as u8)).await;
        println!(
            "default deny, service {service}: {:?}/{:?}",
            resp.verdict, resp.reason_class
        );
        assert_eq!(resp.verdict, Verdict::Unavailable, "service `{service}`");
        assert_eq!(
            resp.reason_class,
            ReasonClass::PolicyRefused,
            "service `{service}`"
        );
    }

    // The same request with the PAM service name of another elevation front end.
    for (i, service) in ["doas", "please", "site-elevate"].into_iter().enumerate() {
        let resp = send(&fx, auth_request(fx.uid, service, 0x20 + i as u8)).await;
        println!(
            "default deny, service {service}: {:?}/{:?}",
            resp.verdict, resp.reason_class
        );
        assert_eq!(resp.verdict, Verdict::Allow, "service `{service}`");
        assert_eq!(
            resp.reason_class,
            ReasonClass::FaceMatch,
            "service `{service}`"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// F-002 (daemon side): what a root peer's `PasswordSucceeded` does, whatever its UID and
// service.
// ---------------------------------------------------------------------------------------------

const SEC: u64 = 1_000_000_000;
const MIN_NS: u64 = 60 * SEC;
const HOUR_NS: u64 = 60 * MIN_NS;
const OWNER: u32 = 1000;

fn settable_clock(now: &Arc<AtomicU64>) -> BootClock {
    let now = Arc::clone(now);
    Arc::new(move || Ok(now.load(Ordering::SeqCst)))
}

fn bare_dispatcher() -> ConnectionDispatcher {
    ConnectionDispatcher::new(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(500),
            enforce_active_session: false,
            logind_sessions_dir: PathBuf::from("/nonexistent"),
        },
        Arc::new(HealthState::new()),
    )
}

fn password_succeeded(uid: u32, service: &str) -> Event {
    Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordSucceeded,
        request_id: None,
        uid: Some(uid),
        service: service.to_owned(),
        timestamp_monotonic_ns: 1,
    }
}

#[tokio::test]
async fn f002_a_report_for_uid_0_from_a_cron_service_restarts_the_dead_man_countdown() {
    // Control: one hour window, last owner authentication at t = 1 h; at t = 2 h 10 the rule
    // arms lost mode.
    {
        let temp = tempdir().unwrap();
        let now = Arc::new(AtomicU64::new(HOUR_NS));
        let latch = LostMode::new(temp.path().to_path_buf());
        let dead_man =
            DeadManRule::open_with_clock(latch.clone(), Duration::from_secs(3600), settable_clock(&now));
        now.store(2 * HOUR_NS + 10 * MIN_NS, Ordering::SeqCst);
        assert!(dead_man.enforce(), "control: the window expired");
        assert!(latch.is_engaged());
    }

    // Same timeline, plus one report as the module sends it for a root cron job at t = 1 h 50.
    let temp = tempdir().unwrap();
    let now = Arc::new(AtomicU64::new(HOUR_NS));
    let latch = LostMode::new(temp.path().to_path_buf());
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    let dispatcher = bare_dispatcher().with_dead_man_rule(Arc::clone(&dead_man));
    now.store(HOUR_NS + 50 * MIN_NS, Ordering::SeqCst);
    let _ = dispatcher
        .apply_password_succeeded(0, &password_succeeded(0, "cron"))
        .await;
    println!(
        "last success before/after the uid 0 cron report: {} -> {}",
        HOUR_NS,
        dead_man.last_success_ns()
    );
    assert_eq!(dead_man.last_success_ns(), HOUR_NS + 50 * MIN_NS);
    now.store(2 * HOUR_NS + 10 * MIN_NS, Ordering::SeqCst);
    assert!(
        !dead_man.enforce(),
        "70 minutes after the owner's last authentication the rule does not arm"
    );
    assert!(!latch.is_engaged());
}

#[tokio::test]
async fn f002_a_report_with_a_remote_or_cron_service_lifts_the_terminal_face_state() {
    for service in ["sshd", "cron", "crond", "atd"] {
        let store = Arc::new(
            FaceBackoffStore::new_in_memory(FaceBackoffConfig {
                free_vetoes: 0,
                base_cooldown_ns: SEC,
                max_cooldown_ns: 8 * SEC,
                decay_ns: 100 * SEC,
                max_tracked_uids: 16,
            })
            .with_password_required_after(1),
        );
        store.record_veto(OWNER, 10 * SEC);
        assert!(store.password_required(OWNER, 10 * SEC));
        let dispatcher = bare_dispatcher().with_face_backoff_store(Arc::clone(&store));
        let reset = dispatcher
            .apply_password_succeeded(0, &password_succeeded(OWNER, service))
            .await;
        println!("service {service}: terminal state reset = {reset}");
        assert!(reset, "service `{service}`");
        assert!(!store.password_required(OWNER, 10 * SEC), "service `{service}`");
    }
}

// ---------------------------------------------------------------------------------------------
// F-003: the monitor counts every read of the seam as a new sample.
// ---------------------------------------------------------------------------------------------

/// A BlueZ seam that answers what `Properties.Get(Device1, "RSSI")` answers: the current value
/// of the property, the same one for as long as nobody changes it.
#[derive(Clone)]
struct PropertyBluez {
    rssi: Arc<Mutex<Option<i16>>>,
}

impl BluezAdapter for PropertyBluez {
    async fn connect(&self) -> Result<(), BluezError> {
        Ok(())
    }

    async fn start_discovery(&self, _address: &IdentityAddress) -> Result<(), BluezError> {
        Ok(())
    }

    async fn device_rssi(&self, _address: &IdentityAddress) -> Result<Option<i16>, BluezError> {
        Ok(*self.rssi.lock().unwrap())
    }
}

fn paired_device() -> PairedDevice {
    let mut key = [0x42_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    PairedDevice::new(
        DeviceId::from_bytes([0x11; DEVICE_ID_LEN]),
        IdentityAddress::parse("A4:C1:38:00:11:22").unwrap(),
        DevicePublicKey::from_sec1_uncompressed(&key).unwrap(),
    )
}

#[tokio::test]
async fn f003_an_unchanged_property_value_never_times_out() {
    let config = ProximityConfig::default();
    let property = Arc::new(Mutex::new(Some(-50_i16)));
    let adapter = PropertyBluez {
        rssi: Arc::clone(&property),
    };
    let mut monitor = ProximityMonitor::new(
        adapter,
        paired_device(),
        ProximityConfig::default(),
        Duration::from_millis(60),
        0,
    )
    .unwrap();

    // The phone was heard once at -50 dBm; the property then keeps that value. One poll per
    // second (PROXIMITY_POLL_INTERVAL_MS) for one hour.
    let mut now_ms = 0_u64;
    let mut left_near_after_reaching_it = false;
    let mut reached_near_at = None;
    for _ in 0..3_600 {
        monitor.poll(now_ms).await;
        match (monitor.state(), reached_near_at) {
            (ProximityState::Near, None) => reached_near_at = Some(now_ms),
            (state, Some(_)) if state != ProximityState::Near => left_near_after_reaching_it = true,
            _ => {}
        }
        now_ms += 1_000;
    }
    println!(
        "one unchanged reading, 3600 polls: near since {reached_near_at:?} ms, state after one \
         hour = {:?}, sample_timeout_ms = {}",
        monitor.state(),
        config.sample_timeout_ms
    );
    assert!(reached_near_at.is_some());
    assert!(!left_near_after_reaching_it);
    assert_eq!(monitor.state(), ProximityState::Near);

    // Control: the absence timeout works only when the seam reports "no reading".
    *property.lock().unwrap() = None;
    let silent_from = now_ms;
    let mut away_after_ms = None;
    for _ in 0..60 {
        monitor.poll(now_ms).await;
        if monitor.state() == ProximityState::Away {
            away_after_ms = Some(now_ms - silent_from);
            break;
        }
        now_ms += 1_000;
    }
    println!("control, no reading: away after {away_after_ms:?} ms");
    assert!(matches!(away_after_ms, Some(ms) if ms <= config.sample_timeout_ms + 1_000));
}

#[tokio::test]
async fn f003_one_weak_reading_read_again_satisfies_window_and_dwell() {
    let config = ProximityConfig::default();
    let property = Arc::new(Mutex::new(Some(-50_i16)));
    let adapter = PropertyBluez {
        rssi: Arc::clone(&property),
    };
    let mut monitor = ProximityMonitor::new(
        adapter,
        paired_device(),
        ProximityConfig::default(),
        Duration::from_millis(60),
        0,
    )
    .unwrap();
    let mut now_ms = 0_u64;
    for _ in 0..10 {
        monitor.poll(now_ms).await;
        now_ms += 1_000;
    }
    assert_eq!(monitor.state(), ProximityState::Near);
    // One single weak advertisement updates the property once; nothing else is received.
    *property.lock().unwrap() = Some(-95);
    let weak_from = now_ms;
    let mut away_after_ms = None;
    for _ in 0..60 {
        monitor.poll(now_ms).await;
        if monitor.state() == ProximityState::Away {
            away_after_ms = Some(now_ms - weak_from);
            break;
        }
        now_ms += 1_000;
    }
    println!(
        "one weak reading read again each second: away after {away_after_ms:?} ms (window {}, \
         away dwell {} ms)",
        config.window, config.away_dwell_ms
    );
    assert!(away_after_ms.is_some());
}

// ---------------------------------------------------------------------------------------------
// F-006: the branch of `main.rs` that leaves a key mode without a `KeyUnlock`.
// ---------------------------------------------------------------------------------------------

#[test]
fn f006_the_only_failing_policy_input_is_refused_when_the_configuration_loads() {
    let modes = ["key_only", "key_and_face", "fallback"];
    for name in modes {
        for lock_on_removal in [false, true] {
            assert!(
                KeyPolicy::new(KeyMode::parse(name).unwrap(), false, lock_on_removal).is_ok(),
                "{name} without plain_stick"
            );
        }
        let with_stick = KeyPolicy::new(KeyMode::parse(name).unwrap(), true, false);
        let parsed =
            DaemonConfig::from_toml_str(&format!("[hwkey]\nmode = \"{name}\"\nplain_stick = true\n"));
        println!(
            "mode {name} + plain_stick: KeyPolicy::new ok = {}, config load ok = {}",
            with_stick.is_ok(),
            parsed.is_ok()
        );
        // Whenever the policy cannot be built, the configuration was refused first.
        if with_stick.is_err() {
            assert!(parsed.is_err(), "{name}: main.rs:326 cannot see this input");
        }
        let plain = DaemonConfig::from_toml_str(&format!("[hwkey]\nmode = \"{name}\"\n"));
        println!("mode {name} alone: config load ok = {}", plain.is_ok());
    }
    assert!(KeyPolicy::new(KeyMode::parse("key_only").unwrap(), true, false).is_err());
    assert!(KeyPolicy::new(KeyMode::parse("fallback").unwrap(), true, false).is_err());
}

#[tokio::test]
async fn f006_a_key_mode_without_a_key_unlock_is_answered_by_the_face_alone() {
    for (i, name) in ["key_only", "key_and_face"].into_iter().enumerate() {
        let mode = KeyMode::parse(name).unwrap();
        let fx = fixture(ElevationPolicy::default(), Some(mode)).await;
        let resp = send(&fx, auth_request(fx.uid, "swaylock", 0x40 + i as u8)).await;
        println!(
            "with_key_mode({name}) and no KeyUnlock: {:?}/{:?}",
            resp.verdict, resp.reason_class
        );
        assert_eq!(resp.verdict, Verdict::Allow, "mode `{name}`");
        assert_eq!(resp.reason_class, ReasonClass::FaceMatch, "mode `{name}`");
    }
}
