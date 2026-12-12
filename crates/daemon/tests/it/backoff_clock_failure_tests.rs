//! The escalating face back-off (GitHub #507) must fail closed when `CLOCK_REALTIME` cannot
//! be read (post-merge candid review of PR #677, finding F2).
//!
//! The back-off is keyed on `CLOCK_REALTIME` nanoseconds. Before this contract, a failed
//! read fell back to `0`: the gate check then saw every recorded cool-down as long expired
//! (so a cooling-down UID was scanned again), and a veto recorded at `0` decayed at once (so
//! the escalation was lost). Now:
//! - a failed read at the gate refuses the `Auth` with `Unavailable`/`InternalError` (the
//!   PAM module answers `PAM_IGNORE`, the password still works), before any scan;
//! - the veto is recorded at the instant read by that gate, or at a later successful read,
//!   so a failed read at record time never loses the escalation.
//!
//! Harness idiom: `crates/daemon/tests/it/denial_timing_oracle_tests.rs` (a real
//! `ConnectionDispatcher` over a real `UnixListener`, every capture a presentation attack).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions, unwrap and indexing"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::{current_monotonic_nanos, PipelineComponents};
use soos_daemon::DaemonError;
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{AttackType, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{
    AuthorizationEngine, FaceBackoffConfig, RateLimitConfig, RateLimiter, ThresholdConfig,
};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

/// A fixed, plausible `CLOCK_REALTIME` instant (2026-12-03).
const FIXED_UNIX_NS: u64 = 1_796_342_400_000_000_000;

const CLIENT_BUDGET_MS: u64 = 1000;

fn failing_unix_clock() -> Result<u64, DaemonError> {
    Err(DaemonError::Clock("injected CLOCK_REALTIME failure".into()))
}

/// Calls to [`gate_only_unix_clock`]; only the test that injects it touches it.
static GATE_ONLY_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Succeeds on every even call and fails on every odd one. Each spoof-vetoed `Auth` reads
/// the clock exactly twice -- once at the back-off gate (even: succeeds) and once to record
/// the veto (odd: fails) -- so every veto is recorded through a failed read.
fn gate_only_unix_clock() -> Result<u64, DaemonError> {
    if GATE_ONLY_CALLS
        .fetch_add(1, Ordering::SeqCst)
        .is_multiple_of(2)
    {
        Ok(FIXED_UNIX_NS)
    } else {
        Err(DaemonError::Clock(
            "injected CLOCK_REALTIME failure at record".into(),
        ))
    }
}

struct Fixture {
    sock_path: std::path::PathBuf,
    uid: u32,
    _temp_dir: tempfile::TempDir,
    camera: Arc<MockCameraManager>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.camera.stop();
    }
}

/// A dispatcher whose every capture is a presentation attack, with a back-off that charges
/// a cool-down from the first veto (`free_vetoes: 0`) and the given `CLOCK_REALTIME` hook.
async fn fixture(unix_clock: fn() -> Result<u64, DaemonError>) -> Fixture {
    let temp_dir = tempdir().expect("tempdir");
    let sock_path = temp_dir.path().join("backoff_clock_failure.sock");

    let bio_store = Arc::new(
        BiometricStore::new(
            temp_dir.path().join("biometrics"),
            BioMasterKey::generate().expect("bio key"),
        )
        .expect("bio store"),
    );
    let ev_dir = temp_dir.path().join("evidence");
    std::fs::create_dir_all(&ev_dir).expect("ev dir");
    let evidence_store = Arc::new(EvidenceStore::new(
        EvidenceConfig {
            enabled: false,
            base_dir: ev_dir,
            retention_days: 7,
            daily_cap_per_uid: 3,
            key_path: temp_dir.path().join("evidence.key"),
        },
        EvMasterKey::generate().expect("ev key"),
    ));

    let camera = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            // 640x480, the canvas `MockFaceDetector::new_centered_face` assumes, so the
            // GitHub #632 context-scale gate stays out of the way.
            .resolution(640, 480)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(PixelFormat::Rgb24)
            .warmup_frames(0)
            .build(),
    ));
    let mut frame = None;
    for _ in 0..200 {
        frame = camera.latest_frame();
        if frame.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let frame = frame.expect("mock camera frame");

    let vision_config = VisionPipelineConfig {
        min_face_confidence: 0.70,
        match_threshold: 0.45,
        pad_threshold: 0.80,
        target_width: 112,
        target_height: 112,
        ..Default::default()
    };
    let probe_vision = VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        vision_config.clone(),
    );
    let embedding = probe_vision
        .process_frame(&frame)
        .expect("probe frame")
        .embedding
        .as_slice()
        .to_vec();

    let uid = nix::unistd::getuid().as_raw();
    let template = BiometricTemplate::new(
        uid,
        "mock-model".into(),
        "1.0".into(),
        1,
        zeroize::Zeroizing::new(embedding),
    )
    .expect("template");
    bio_store.enroll(&template).expect("enroll");

    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_spoof(AttackType::ScreenReplay, 0.05)),
        Arc::new(MockEmbeddingExtractor::new(512)),
        vision_config,
    ));

    let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
        ThresholdConfig::default(),
        RateLimiter::new(RateLimitConfig::new(1000, 60_000_000_000)),
    )));

    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(true);
    health.set_models_verified(true);

    let dispatcher = Arc::new(
        ConnectionDispatcher::with_pipeline(
            DispatcherConfig {
                max_concurrent_connections: 8,
                connection_timeout: Duration::from_secs(2),
                enforce_active_session: false,
                logind_sessions_dir: temp_dir.path().to_path_buf(),
            },
            health,
            PipelineComponents::new(camera.clone(), vision, bio_store, evidence_store, policy),
        )
        .with_unix_clock_fn(unix_clock)
        .with_face_backoff_store(Arc::new(FaceBackoffStore::new_in_memory(
            FaceBackoffConfig {
                free_vetoes: 0,
                ..FaceBackoffConfig::default()
            },
        ))),
    );

    let listener = UnixListener::bind(&sock_path).expect("bind");
    let disp = dispatcher.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = disp.clone();
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });

    Fixture {
        sock_path,
        uid,
        _temp_dir: temp_dir,
        camera,
    }
}

async fn send_auth(fixture: &Fixture, tag: u8) -> Response {
    let start_ns = current_monotonic_nanos().expect("clock");
    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [tag; 32],
        uid_hint: fixture.uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: start_ns.saturating_add(CLIENT_BUDGET_MS * 1_000_000),
    };
    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("connect");
    client
        .write_all(&encode(&req).expect("encode"))
        .await
        .expect("write");
    client.flush().await.expect("flush");
    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("read len");
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("read body");
    decode::<Response>(&buf).expect("decode response")
}

/// A `CLOCK_REALTIME` failure at the back-off gate refuses face (`Unavailable` /
/// `InternalError`, so `PAM_IGNORE` and the password) instead of treating the gate as open:
/// the presentation attack is never even scanned.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_unix_clock_failure_at_the_gate_refuses_auth_before_any_scan() {
    let fx = fixture(failing_unix_clock).await;
    for tag in 0x20..0x23 {
        let resp = send_auth(&fx, tag).await;
        assert_eq!(
            (resp.verdict, resp.reason_class),
            (Verdict::Unavailable, ReasonClass::InternalError),
            "an unreadable CLOCK_REALTIME must refuse face, never open the back-off gate"
        );
    }
}

/// A `CLOCK_REALTIME` failure when recording a veto never loses it: the veto is recorded at
/// the instant read by the gate, so the next attempt is refused by the cool-down.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_unix_clock_failure_at_record_time_keeps_the_veto() {
    let fx = fixture(gate_only_unix_clock).await;
    let first = send_auth(&fx, 0x30).await;
    assert_eq!(
        first.verdict,
        Verdict::Deny,
        "the first presentation attack is scanned and vetoed"
    );
    // The veto is recorded on the blocking pool after the response is written.
    let mut second = send_auth(&fx, 0x31).await;
    for tag in 0x32..0x40 {
        if second.reason_class == ReasonClass::RateLimited {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        second = send_auth(&fx, tag).await;
    }
    assert_eq!(
        (second.verdict, second.reason_class),
        (Verdict::ProtocolError, ReasonClass::RateLimited),
        "a veto recorded through a failed clock read must still start the cool-down"
    );
}
