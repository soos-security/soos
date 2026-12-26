//! Contractual integration tests for daemon full pipeline integration (Issue #12 / #19).
//!
//! Covers:
//! - #12.1: CameraManager startup & HealthState readiness reporting
//! - #12.2: VisionPipeline request handling, deadline propagation & stale frame checks
//! - #12.3: BiometricStore template loading & missing enrollment handling
//! - #12.4: EvidenceStore intrusion snapshot capture on PasswordFailed event
//! - #12.5: Policy engine evaluation & per-UID rate limiting
//! - #12.6: End-to-end multi-verdict verification (Allow, Deny, Unavailable, ProtocolError)

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::{disclosed_reason, ConnectionDispatcher, ReasonDisclosure};
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::PipelineComponents;
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{
    AttackType, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector, PadResult,
};
use soos_policy::{AuthorizationEngine, RateLimitConfig, RateLimiter, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{
    Event, EventKind, ReasonClass, Request, RequestKind, Response, StatusResponse, Verdict,
    CURRENT_VERSION,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

/// Helper building a test pipeline environment backed by temporary directories.
#[allow(
    dead_code,
    reason = "Test fixture preserves store handles and vector state for test extensions"
)]
struct TestPipelineFixture {
    pub dispatcher: Arc<ConnectionDispatcher>,
    pub health: Arc<HealthState>,
    pub bio_store: Arc<BiometricStore>,
    pub evidence_store: Arc<EvidenceStore>,
    pub camera: Arc<MockCameraManager>,
    pub detector: Arc<MockFaceDetector>,
    pub pad: Arc<MockPadDetector>,
    pub sock_path: std::path::PathBuf,
    pub enrolled_vector: Vec<f32>,
    pub current_uid: u32,
    _temp_dir: tempfile::TempDir,
}

impl TestPipelineFixture {
    pub async fn new(enroll_current_user: bool, rate_limit_max: u32) -> Self {
        Self::new_with_format(enroll_current_user, rate_limit_max, PixelFormat::Rgb24).await
    }

    /// Builds the fixture with a mock camera emitting frames in `format`. The PAD-gate tests
    /// read the detailed reason on the wire, so this fixture discloses it to every peer
    /// (GitHub #573); [`Self::new_with_disclosure`] builds the production default.
    pub async fn new_with_format(
        enroll_current_user: bool,
        rate_limit_max: u32,
        format: PixelFormat,
    ) -> Self {
        Self::build(
            enroll_current_user,
            rate_limit_max,
            format,
            ReasonDisclosure::AllPeers,
        )
        .await
    }

    /// Builds the fixture with an explicit reason-disclosure policy (GitHub #573).
    pub async fn new_with_disclosure(
        enroll_current_user: bool,
        rate_limit_max: u32,
        disclosure: ReasonDisclosure,
    ) -> Self {
        Self::build(
            enroll_current_user,
            rate_limit_max,
            PixelFormat::Rgb24,
            disclosure,
        )
        .await
    }

    async fn build(
        enroll_current_user: bool,
        rate_limit_max: u32,
        format: PixelFormat,
        disclosure: ReasonDisclosure,
    ) -> Self {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();

        let temp_dir = tempdir().expect("Failed to create tempdir");
        let sock_path = temp_dir.path().join("test_daemon.sock");
        let bio_dir = temp_dir.path().join("biometrics");
        let ev_dir = temp_dir.path().join("evidence");

        let bio_key = BioMasterKey::generate().expect("Generate bio key");
        let bio_store = Arc::new(BiometricStore::new(&bio_dir, bio_key).expect("BioStore init"));

        let ev_key = EvMasterKey::generate().expect("Generate ev key");
        let ev_config = EvidenceConfig {
            enabled: true,
            base_dir: ev_dir.clone(),
            retention_days: 7,
            daily_cap_per_uid: 3,
            key_path: temp_dir.path().join("evidence.key"),
        };
        std::fs::create_dir_all(&ev_dir).expect("Create ev dir");
        let evidence_store = Arc::new(EvidenceStore::new(ev_config, ev_key));

        let camera_config = CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(320, 240)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(format)
            .warmup_frames(0)
            .build();

        let camera = Arc::new(MockCameraManager::new(camera_config));
        // Wait for mock camera thread to stabilize and output initial frame
        let mut frame_opt = None;
        for _ in 0..100 {
            if let Some(f) = camera.latest_frame() {
                frame_opt = Some(f);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let frame = frame_opt.expect("Mock camera should have frame");

        // Configure neural inference mocks
        let detector = Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95));
        let pad = Arc::new(MockPadDetector::new_live());
        let extractor = Arc::new(MockEmbeddingExtractor::new(512));

        let vision_config = VisionPipelineConfig {
            min_face_confidence: 0.70,
            match_threshold: 0.45,
            pad_threshold: 0.80,
            target_width: 112,
            target_height: 112,
            // GitHub #632: the mock detector's centered box is sized for a 640x480
            // frame while this fixture's mock camera captures a smaller one; the
            // PAD-context-scale gate is unrelated to what this test exercises.
            min_pad_context_scale: 0.0,
            // Only the #169 tests of the infrared policy use grey frames (ADR 2026-12-26).
            allow_monochrome: format == PixelFormat::Grey,
            ..Default::default()
        };
        let vision = Arc::new(VisionPipeline::new(
            detector.clone(),
            pad.clone(),
            extractor,
            vision_config,
        ));

        let output = vision.process_frame(&frame).expect("Process frame");
        let enrolled_vector = output.embedding.as_slice().to_vec();

        let current_uid = nix::unistd::getuid().as_raw();
        if enroll_current_user {
            let template = BiometricTemplate::new(
                current_uid,
                "mock-model".into(),
                "1.0".into(),
                1,
                zeroize::Zeroizing::new(enrolled_vector.clone()),
            )
            .expect("Valid template");
            bio_store.enroll(&template).expect("Enrollment failed");
        }

        let threshold_cfg = ThresholdConfig::default();
        let rate_cfg = RateLimitConfig::new(rate_limit_max, 60_000_000_000);
        let rate_limiter = RateLimiter::new(rate_cfg);
        let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
            threshold_cfg,
            rate_limiter,
        )));

        let components = PipelineComponents {
            camera: camera.clone(),
            vision,
            biometric_store: bio_store.clone(),
            evidence_store: evidence_store.clone(),
            policy,
        };

        let health = Arc::new(HealthState::new());
        health.set_socket_ready(true);
        health.set_camera_ready(camera.is_ready());
        health.set_models_verified(true);

        let disp_config = DispatcherConfig {
            max_concurrent_connections: 8,
            // Fixture timing only: the decision stays capped by DECISION_BUDGET_MS (900 ms);
            // 500 ms starved the 3-capture consensus on a loaded host (GitHub #280, user-approved).
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: std::path::PathBuf::from("/run/systemd/sessions"),
        };

        let dispatcher = Arc::new(
            ConnectionDispatcher::with_pipeline(disp_config, health.clone(), components)
                .with_reason_disclosure(disclosure),
        );

        Self {
            dispatcher,
            health,
            bio_store,
            evidence_store,
            camera,
            detector,
            pad,
            sock_path,
            enrolled_vector,
            current_uid,
            _temp_dir: temp_dir,
        }
    }

    pub fn start_listener(&self) -> UnixListener {
        UnixListener::bind(&self.sock_path).expect("Bind listener failed")
    }
}

impl Drop for TestPipelineFixture {
    fn drop(&mut self) {
        self.camera.stop();
    }
}

async fn send_req(sock_path: &std::path::Path, req: Request) -> Response {
    let mut client = UnixStream::connect(sock_path)
        .await
        .expect("Connect client failed");

    let encoded = encode(&req).expect("Encode request");
    client.write_all(&encoded).await.expect("Write request");
    client.flush().await.expect("Flush client");

    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("Read len");
    let resp_len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + resp_len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("Read body");

    decode::<Response>(&buf).expect("Decode response")
}

// ---------------------------------------------------------------------------
// Sub-issue #12.1: CameraManager Integration & HealthState
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_12_1_camera_startup_reports_readiness_to_health() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    assert!(fixture.camera.is_ready(), "Mock camera must be ready");

    let status = fixture.health.snapshot();
    assert!(
        status.camera_ready,
        "Camera readiness must be reflected in HealthState"
    );
    assert!(status.is_healthy, "Overall health must be healthy");
}

// ---------------------------------------------------------------------------
// Sub-issue #12.2: VisionPipeline Handler & Latency Budget / Deadlines
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_12_2_deadline_exceeded_returns_unavailable_timeout() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("Connect client failed");

    // Request with deadline in the past (1 nanosecond)
    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [42u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: 1, // Past deadline
    };

    let encoded = encode(&req).expect("Encode request");
    client.write_all(&encoded).await.expect("Write request");
    client.flush().await.expect("Flush client");

    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("Read len");
    let resp_len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + resp_len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("Read body");

    let resp: Response = decode(&buf).expect("Decode response");
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::Timeout);
}

// ---------------------------------------------------------------------------
// Sub-issue #12.3: BiometricStore Template Loading
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_12_3_missing_enrollment_returns_unavailable() {
    // Fixture without enrolling current user
    let fixture = TestPipelineFixture::new(false, 5).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("Connect client failed");

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [12u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };

    let encoded = encode(&req).expect("Encode request");
    client.write_all(&encoded).await.expect("Write request");
    client.flush().await.expect("Flush client");

    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("Read len");
    let resp_len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + resp_len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("Read body");

    let resp: Response = decode(&buf).expect("Decode response");
    assert_eq!(
        resp.verdict,
        Verdict::Unavailable,
        "Missing enrollment must return Unavailable"
    );
    assert_eq!(resp.reason_class, ReasonClass::InternalError);
}

// ---------------------------------------------------------------------------
// Sub-issue #12.4: EvidenceStore Intrusion Capture on PasswordFailed Event
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_12_4_password_failed_event_captures_evidence_snapshot() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("Connect client failed");

    // Contract migration (GitHub #175): an unprivileged peer may only report for itself.
    let target_uid = fixture.current_uid;

    let event = Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordFailed,
        request_id: Some([7u8; 32]),
        uid: Some(target_uid),
        service: "gdm".into(),
        timestamp_monotonic_ns: 1_000_000,
    };

    let encoded = encode(&event).expect("Encode event");
    client.write_all(&encoded).await.expect("Write event");
    client.flush().await.expect("Flush event");

    // Client drops stream after fire-and-forget
    drop(client);

    // Wait for server task to finish handling the connection
    let _ = handle.await;
    // Setup migration (GitHub #310): the PasswordFailed evidence write now runs on the
    // blocking pool; wait for the tracked write before inspecting the store.
    let _ = fixture
        .dispatcher
        .evidence_writes()
        .drain(Duration::from_secs(5))
        .await;

    // Verify snapshot file exists in evidence directory
    let mut found_snapshots = 0;
    for entry in std::fs::read_dir(&fixture.evidence_store.config().base_dir).expect("Read dir") {
        let entry = entry.expect("Dir entry");
        if entry.path().is_dir() {
            let date_str = entry.file_name().to_string_lossy().to_string();
            let files = fixture
                .evidence_store
                .list_snapshots_for_date(&date_str)
                .expect("List snapshots");
            found_snapshots += files.len();
            for file in files {
                let record = fixture
                    .evidence_store
                    .load_snapshot(&file)
                    .expect("Load snapshot");
                assert_eq!(
                    record.uid, target_uid,
                    "Snapshot must be associated with target UID from Event payload"
                );
            }
        }
    }
    assert_eq!(
        found_snapshots, 1,
        "Evidence store must contain 1 snapshot after PasswordFailed event"
    );
}

/// GitHub #181 (STO-08): the daemon stores a self-describing frame snapshot (dimensions and
/// pixel format of the captured V4L2 buffer) under a `.frame.enc` name.
#[tokio::test]
async fn test_181_password_failed_snapshot_records_frame_metadata() {
    let fixture = TestPipelineFixture::new_with_format(true, 5, PixelFormat::Yuyv).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    let handle = tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("Connect client failed");
    let event = Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordFailed,
        request_id: Some([9u8; 32]),
        uid: Some(fixture.current_uid),
        service: "gdm".into(),
        timestamp_monotonic_ns: 1_000_000,
    };
    let encoded = encode(&event).expect("Encode event");
    client.write_all(&encoded).await.expect("Write event");
    client.flush().await.expect("Flush event");
    drop(client);
    let _ = handle.await;
    // Setup migration (GitHub #310): the PasswordFailed evidence write now runs on the
    // blocking pool; wait for the tracked write before inspecting the store.
    let _ = fixture
        .dispatcher
        .evidence_writes()
        .drain(Duration::from_secs(5))
        .await;

    let mut records = Vec::new();
    for entry in std::fs::read_dir(&fixture.evidence_store.config().base_dir).expect("Read dir") {
        let entry = entry.expect("Dir entry");
        if entry.path().is_dir() {
            let date_str = entry.file_name().to_string_lossy().to_string();
            for file in fixture
                .evidence_store
                .list_snapshots_for_date(&date_str)
                .expect("List snapshots")
            {
                let name = file.file_name().unwrap().to_string_lossy().to_string();
                assert!(name.ends_with(".frame.enc"), "unexpected name {name}");
                records.push(fixture.evidence_store.load_snapshot(&file).expect("Load"));
            }
        }
    }
    assert_eq!(records.len(), 1, "exactly one snapshot expected");
    let record = &records[0];
    let meta = record
        .frame
        .as_ref()
        .expect("frame metadata must be stored");
    assert_eq!((meta.width, meta.height), (320, 240));
    assert_eq!(
        meta.pixel_format,
        soos_evidence_store::EvidencePixelFormat::Yuyv
    );
    assert_eq!(record.image_data.len(), 320 * 240 * 2);
    assert_eq!(
        record.to_rgb24().expect("decodable").len(),
        320 * 240 * 3,
        "the stored frame must be reconstructible as RGB"
    );
}

// ---------------------------------------------------------------------------
// Sub-issue #12.5: Policy Engine Integration & Rate Limiting
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_12_5_rate_limit_exceeded_returns_protocol_error_rate_limited() {
    // Configure rate limit of max 2 attempts
    let fixture = TestPipelineFixture::new(true, 2).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    let server_handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let d = disp.clone();
            tokio::spawn(async move {
                let _ = d.handle_connection(stream).await;
            });
        }
    });

    let send_auth = || async {
        let mut client = UnixStream::connect(&fixture.sock_path)
            .await
            .expect("Connect client failed");

        let req = Request {
            version: CURRENT_VERSION,
            kind: RequestKind::Auth,
            request_id: [99u8; 32],
            uid_hint: fixture.current_uid,
            service: "swaylock".into(),
            deadline_monotonic_ns: u64::MAX,
        };

        let encoded = encode(&req).expect("Encode request");
        client.write_all(&encoded).await.expect("Write request");
        client.flush().await.expect("Flush client");

        let mut len_bytes = [0u8; 4];
        client.read_exact(&mut len_bytes).await.expect("Read len");
        let resp_len = u32::from_be_bytes(len_bytes) as usize;
        let mut buf = vec![0u8; 4 + resp_len];
        buf[..4].copy_from_slice(&len_bytes);
        client.read_exact(&mut buf[4..]).await.expect("Read body");

        decode::<Response>(&buf).expect("Decode response")
    };

    // Attempt 1 -> Allow
    let resp1 = send_auth().await;
    assert_eq!(
        resp1.verdict,
        Verdict::Allow,
        "Attempt 1 failed: verdict={:?}, reason={:?}",
        resp1.verdict,
        resp1.reason_class
    );

    // Attempt 2 -> Allow
    let resp2 = send_auth().await;
    assert_eq!(
        resp2.verdict,
        Verdict::Allow,
        "Attempt 2 failed: verdict={:?}, reason={:?}",
        resp2.verdict,
        resp2.reason_class
    );

    // Attempt 3 -> Rate limit exceeded!
    let resp3 = send_auth().await;
    assert_eq!(
        resp3.verdict,
        Verdict::ProtocolError,
        "Exceeded rate limit must return ProtocolError"
    );
    assert_eq!(resp3.reason_class, ReasonClass::RateLimited);

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Sub-issue #12.6: End-to-End Verification — All 4 Verdict Paths
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_12_6_all_four_verdict_paths() {
    let fixture = TestPipelineFixture::new(true, 10).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    let server_handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let d = disp.clone();
            tokio::spawn(async move {
                let _ = d.handle_connection(stream).await;
            });
        }
    });

    // Path 1: Allow (Nominal matching authentication)
    let req_allow = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [1u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let resp_allow = send_req(&fixture.sock_path, req_allow).await;
    assert_eq!(resp_allow.verdict, Verdict::Allow);
    assert_eq!(resp_allow.reason_class, ReasonClass::FaceMatch);

    // Path 2: ProtocolError (Mismatched spoofed UID)
    if fixture.current_uid != 0 {
        let req_spoof = Request {
            version: CURRENT_VERSION,
            kind: RequestKind::Auth,
            request_id: [2u8; 32],
            uid_hint: 99999, // Mismatched UID
            service: "swaylock".into(),
            deadline_monotonic_ns: u64::MAX,
        };
        let resp_spoof = send_req(&fixture.sock_path, req_spoof).await;
        assert_eq!(resp_spoof.verdict, Verdict::ProtocolError);
        assert_eq!(resp_spoof.reason_class, ReasonClass::UidMismatch);
    }

    // Path 3: Unavailable (Expired deadline)
    let req_unavail = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [3u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: 1, // expired
    };
    let resp_unavail = send_req(&fixture.sock_path, req_unavail).await;
    assert_eq!(resp_unavail.verdict, Verdict::Unavailable);
    assert_eq!(resp_unavail.reason_class, ReasonClass::Timeout);

    // Path 4: Diagnostic Status query (Non-biometric status response)
    let mut client = UnixStream::connect(&fixture.sock_path)
        .await
        .expect("Connect client failed");
    let req_status = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Status,
        request_id: [4u8; 32],
        uid_hint: fixture.current_uid,
        service: "admin".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let encoded = encode(&req_status).expect("Encode status req");
    client.write_all(&encoded).await.expect("Write status req");
    client.flush().await.expect("Flush client");

    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("Read len");
    let resp_len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + resp_len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("Read body");

    let status_resp: StatusResponse = decode(&buf).expect("Decode status resp");
    assert!(status_resp.socket_ready);
    assert!(status_resp.camera_ready);
    assert!(status_resp.is_healthy);

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Sub-issue #12.7: Frozen Camera Frame Staleness Check
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_12_7_frozen_camera_returns_unavailable_stale_frame() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let listener = fixture.start_listener();

    let disp = fixture.dispatcher.clone();
    let server_handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let d = disp.clone();
            tokio::spawn(async move {
                let _ = d.handle_connection(stream).await;
            });
        }
    });

    // Freeze frame generation so no new frames or timestamp updates occur
    fixture.camera.set_frozen(true);

    // Wait for frame age to exceed MAX_FRAME_AGE_NS (150ms)
    tokio::time::sleep(Duration::from_millis(160)).await;

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [127u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };

    let resp = send_req(&fixture.sock_path, req).await;
    assert_eq!(
        resp.verdict,
        Verdict::Unavailable,
        "Stale camera frame must result in Verdict::Unavailable"
    );
    assert_eq!(
        resp.reason_class,
        ReasonClass::StaleFrame,
        "Stale camera frame must return ReasonClass::StaleFrame"
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Issue #15: Presentation Attack Detection (PAD) — Anti-Spoofing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_15_pad_presentation_attack_spoof_returns_deny_pad_failed() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let listener = fixture.start_listener();

    // Inject presentation attack spoof into PAD mock
    fixture
        .pad
        .set_result(PadResult::spoof(0.04, AttackType::PrintPhoto));

    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [15u8; 32],
        uid_hint: fixture.current_uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };

    let resp = send_req(&fixture.sock_path, req).await;
    assert_eq!(
        resp.verdict,
        Verdict::Deny,
        "PAD failure must result in Verdict::Deny"
    );
    assert_eq!(
        resp.reason_class,
        ReasonClass::PadFailed,
        "PAD failure must yield ReasonClass::PadFailed"
    );
}

// ---------------------------------------------------------------------------
// Issue #48: Multi-frame evaluation & lock screen stability
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_48_multi_frame_evaluation_recovers_from_initial_no_face_to_allow() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let listener = fixture.start_listener();

    // Start with zero faces detected (user looking away / camera adjusting)
    fixture.detector.set_detections(Vec::new());

    let detector_clone = fixture.detector.clone();
    tokio::spawn(async move {
        // After 40ms, simulate user turning toward the camera / exposure settling
        tokio::time::sleep(Duration::from_millis(40)).await;
        let w = 640.0;
        let h = 480.0;
        let box_ = soos_inference_ort::BoundingBox::new(w * 0.25, h * 0.2, w * 0.75, h * 0.8);
        let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
        detector_clone.set_detections(vec![soos_inference_ort::FaceDetection::with_landmarks(
            box_, 0.95, landmarks,
        )]);
    });

    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [48u8; 32],
        uid_hint: fixture.current_uid,
        service: "gdm-password".into(),
        deadline_monotonic_ns: u64::MAX,
    };

    let resp = send_req(&fixture.sock_path, req).await;
    assert_eq!(
        resp.verdict,
        Verdict::Allow,
        "Multi-frame evaluation must recover from initial empty capture and return Verdict::Allow"
    );
    assert_eq!(
        resp.reason_class,
        ReasonClass::FaceMatch,
        "Multi-frame evaluation must yield ReasonClass::FaceMatch"
    );
}

// ---------------------------------------------------------------------------
// GitHub #147 (PAD-02): Multi-frame PAD consensus and spoof veto
// ---------------------------------------------------------------------------

fn auth_request(uid: u32, tag: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [tag; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn spawn_single_connection_server(fixture: &TestPipelineFixture) {
    let listener = fixture.start_listener();
    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_147_alternating_live_spoof_pad_never_allows() {
    let fixture = TestPipelineFixture::new(true, 5).await;

    // The PAD model flickers between live and spoof on every evaluated frame. Under
    // "first passing frame wins" the very first live frame would authorize.
    fixture.pad.set_result_sequence(vec![
        PadResult::live(0.98),
        PadResult::spoof(0.04, AttackType::PrintPhoto),
    ]);

    spawn_single_connection_server(&fixture);
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 147)).await;

    assert_ne!(
        resp.verdict,
        Verdict::Allow,
        "alternating live/spoof frames must never authorize"
    );
    assert_eq!(resp.verdict, Verdict::Deny);
    assert_eq!(resp.reason_class, ReasonClass::PadFailed);
    assert!(resp.verdict.should_ignore());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_147_spoof_frame_vetoes_subsequent_live_frames_for_whole_request() {
    let fixture = TestPipelineFixture::new(true, 5).await;

    // One spoof frame followed by a long run of live, matching frames: the request
    // must stay vetoed even though k consecutive live frames follow.
    let mut sequence = vec![PadResult::spoof(0.10, AttackType::ScreenReplay)];
    sequence.extend(std::iter::repeat_n(PadResult::live(0.99), 40));
    fixture.pad.set_result_sequence(sequence);

    spawn_single_connection_server(&fixture);
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 148)).await;

    assert_eq!(
        resp.verdict,
        Verdict::Deny,
        "a spoof-classified frame must veto Allow for the entire request"
    );
    assert_eq!(resp.reason_class, ReasonClass::PadFailed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_147_live_frame_below_pad_threshold_vetoes_request() {
    let fixture = TestPipelineFixture::new(true, 5).await;

    // Classified live but with a liveness score under the configured PAD threshold (0.80).
    fixture
        .pad
        .set_result_sequence(vec![PadResult::live(0.98), PadResult::live(0.50)]);

    spawn_single_connection_server(&fixture);
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 149)).await;

    assert_eq!(resp.verdict, Verdict::Deny);
    assert_eq!(resp.reason_class, ReasonClass::PadFailed);
}

/// GitHub #169 (PAD-03): a Grey (IR) capture scored live above the RGB threshold but below
/// the stricter IR threshold must never take the RGB path: the request is vetoed as a spoof.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_169_grey_frames_use_stricter_ir_pad_threshold() {
    let fixture = TestPipelineFixture::new_with_format(true, 5, PixelFormat::Grey).await;

    // 0.90 >= vision pad_threshold (0.80) and >= policy pad_threshold (0.85),
    // but below the IR liveness threshold.
    fixture.pad.set_result(PadResult::live(0.90));

    spawn_single_connection_server(&fixture);
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 169)).await;

    assert_eq!(
        resp.verdict,
        Verdict::Deny,
        "Grey frames must be scored against the IR threshold: reason={:?}",
        resp.reason_class
    );
    assert_eq!(resp.reason_class, ReasonClass::PadFailed);
}

/// GitHub #169 (PAD-03): Grey captures that pass the IR gate and the IR threshold still
/// authorize, so the IR sensor stays usable under the conservative policy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_169_grey_frames_above_ir_threshold_allow() {
    let fixture = TestPipelineFixture::new_with_format(true, 5, PixelFormat::Grey).await;
    fixture.pad.set_result(PadResult::live(0.99));

    spawn_single_connection_server(&fixture);
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 170)).await;

    assert_eq!(
        resp.verdict,
        Verdict::Allow,
        "reason={:?}",
        resp.reason_class
    );
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_147_k_consecutive_live_frames_allow_within_budget() {
    let fixture = TestPipelineFixture::new(true, 5).await;
    let pad_calls_before = fixture.pad.call_count();

    spawn_single_connection_server(&fixture);
    let started = std::time::Instant::now();
    let resp = send_req(&fixture.sock_path, auth_request(fixture.current_uid, 150)).await;
    let elapsed = started.elapsed();

    assert_eq!(
        resp.verdict,
        Verdict::Allow,
        "k consecutive live matching frames must authorize: reason={:?}",
        resp.reason_class
    );
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);

    let pad_calls = fixture.pad.call_count() - pad_calls_before;
    assert!(
        pad_calls >= soos_policy::DEFAULT_PAD_CONSENSUS_REQUIRED,
        "Allow requires at least k={} evaluated frames, observed {}",
        soos_policy::DEFAULT_PAD_CONSENSUS_REQUIRED,
        pad_calls
    );
    assert!(
        elapsed <= Duration::from_millis(soos_daemon::pipeline::DECISION_BUDGET_MS),
        "consensus must be reached within DECISION_BUDGET_MS, took {elapsed:?}"
    );
}

// ---------------------------------------------------------------------------
// GitHub #573 (review finding PROT-01): no PAD-versus-match oracle on the wire
// ---------------------------------------------------------------------------

async fn auth_once(fixture: &TestPipelineFixture, tag: u8) -> soos_protocol::types::Response {
    let listener = fixture.start_listener();
    let disp = fixture.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });
    send_req(&fixture.sock_path, auth_request(fixture.current_uid, tag)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_573_non_root_peer_cannot_tell_a_pad_rejection_from_a_non_match() {
    if fixture_uid_is_root() {
        return;
    }
    // A presentation attack rejected by the PAD gate.
    let spoof = TestPipelineFixture::new_with_disclosure(true, 5, ReasonDisclosure::RootOnly).await;
    spoof
        .pad
        .set_result(PadResult::spoof(0.04, AttackType::PrintPhoto));
    let spoof_resp = auth_once(&spoof, 173).await;

    assert_eq!(spoof_resp.verdict, Verdict::Deny);
    assert_eq!(
        spoof_resp.reason_class,
        ReasonClass::ScoreBelowThreshold,
        "a non-root peer receives a PAD rejection as a non-match"
    );
    assert_ne!(spoof_resp.reason_class, ReasonClass::PadFailed);
    // A genuine non-match is `(Deny, ScoreBelowThreshold)` (LKS10 and the matcher), so the
    // spoof reply is byte-for-byte the reply of a face that simply did not match.
    let root_view = disclosed_reason(ReasonDisclosure::RootOnly, 0, ReasonClass::PadFailed);
    assert_eq!(
        root_view,
        ReasonClass::PadFailed,
        "root keeps the detail for diagnostics"
    );
}

fn fixture_uid_is_root() -> bool {
    nix::unistd::getuid().is_root()
}
