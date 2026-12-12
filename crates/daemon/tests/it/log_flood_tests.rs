//! Contractual test for the journal flood through well-framed invalid requests (security
//! review 2026-11-10, DRUN-03, GitHub #521; matrix row DAL16; candid review of 2026-12-02).
//!
//! Contract:
//! - A flood of well-framed requests that the daemon refuses before any biometric work (wrong
//!   protocol version, `deadline_monotonic_ns = 1`, a UID mismatch, a rate-limited `Auth`), one
//!   request per connection, produces at most the throttle burst of lines per window, counted
//!   at every level the daemon emits by default (`log_level = info`: INFO, WARN and ERROR).
//! - The per-response "Rendered authentication response" line is not emitted at `info`.
//! - Security outcome lines (an `Allow` consensus, a presentation-attack veto) are never
//!   throttled: they are emitted even after the flood spent the rejection budget.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::log_throttle::LogThrottle;
use soos_daemon::pipeline::PipelineComponents;
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{
    AttackType, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector, PadResult,
};
use soos_policy::{AuthorizationEngine, RateLimitConfig, RateLimiter, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;
use tracing_subscriber::fmt::MakeWriter;

/// Rejection lines the test throttle lets through in its (single, 600 s) window.
const BURST: u32 = 4;

/// Connections per flood kind.
const FLOOD: usize = 120;

/// The `Allow` consensus outcome line (`dispatcher.rs`, step 8f).
const ALLOW_LINE: &str = "Face verification consensus reached";

/// The presentation-attack veto outcome line (`consensus.rs`).
const SPOOF_LINE: &str = "Presentation attack detected";

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn contents(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn request(version: u8, uid: u32, deadline: u64, tag: u8) -> Request {
    Request {
        version,
        kind: RequestKind::Auth,
        request_id: [tag; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: deadline,
    }
}

/// Sends one request on a fresh connection and returns the decoded response, if any.
async fn send_one(sock_path: &PathBuf, req: &Request) -> Option<Response> {
    let mut client = UnixStream::connect(sock_path).await.expect("connect");
    client
        .write_all(&encode(req).expect("encode"))
        .await
        .expect("write");
    client.flush().await.expect("flush");
    let mut len_bytes = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(10), client.read_exact(&mut len_bytes))
        .await
        .ok()?
        .ok()?;
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.ok()?;
    decode::<Response>(&buf).ok()
}

/// DAL16 (#521): well-framed invalid requests over many connections give a bounded number of
/// lines at every default level, and the outcome lines are never throttled.
#[tokio::test]
async fn test_dal16_well_framed_invalid_request_flood_gives_bounded_lines() {
    let temp_dir = tempdir().expect("tempdir");
    let sock_path = temp_dir.path().join("flood.sock");
    let uid = nix::unistd::getuid().as_raw();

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
            .resolution(320, 240)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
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
        // GitHub #632: the mock detector's centered box is sized for a 640x480
        // frame while this fixture's mock camera captures a smaller one; the
        // PAD-context-scale gate is unrelated to what this test exercises.
        min_pad_context_scale: 0.0,
        ..Default::default()
    };
    let pad = Arc::new(MockPadDetector::new_live());
    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        pad.clone(),
        Arc::new(MockEmbeddingExtractor::new(512)),
        vision_config,
    ));
    let output = vision.process_frame(&frame).expect("enrollment frame");
    let template = BiometricTemplate::new(
        uid,
        "mock-model".into(),
        "1.0".into(),
        1,
        zeroize::Zeroizing::new(output.embedding.as_slice().to_vec()),
    )
    .expect("template");
    bio_store.enroll(&template).expect("enroll");

    // Two attempts per minute: one `Allow`, one spoof veto, then every `Auth` is rate-limited.
    let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
        ThresholdConfig::default(),
        RateLimiter::new(RateLimitConfig::new(2, 60_000_000_000)),
    )));
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(true);
    health.set_models_verified(true);
    let dispatcher = Arc::new(
        ConnectionDispatcher::with_pipeline(
            DispatcherConfig {
                max_concurrent_connections: 8,
                connection_timeout: Duration::from_secs(5),
                enforce_active_session: false,
                logind_sessions_dir: temp_dir.path().to_path_buf(),
            },
            health,
            PipelineComponents::new(camera.clone(), vision, bio_store, evidence_store, policy),
        )
        .with_rejection_log_throttle(LogThrottle::new(Duration::from_secs(600), BURST)),
    );

    // Capture at the daemon's default level (`log_level = info`): every INFO, WARN and ERROR
    // line counts. The fixture lines above are emitted before the capture starts.
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let listener = UnixListener::bind(&sock_path).expect("bind");
    let server = {
        let dispatcher = Arc::clone(&dispatcher);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                dispatcher.serve_connection(stream).await;
            }
        })
    };

    let mismatch_uid = if uid == u32::MAX - 1 { 1 } else { uid + 1 };
    // Phase 1: refused before any attempt is reserved.
    for i in 0..FLOOD {
        let tag = i as u8;
        let wrong_version = request(CURRENT_VERSION.wrapping_add(1), uid, u64::MAX, tag);
        let resp = send_one(&sock_path, &wrong_version).await.expect("answer");
        assert_eq!(resp.verdict, Verdict::ProtocolError);
        let stale = request(CURRENT_VERSION, uid, 1, tag);
        let resp = send_one(&sock_path, &stale).await.expect("answer");
        assert_eq!(resp.verdict, Verdict::Unavailable);
        if uid != 0 {
            let mismatch = request(CURRENT_VERSION, mismatch_uid, u64::MAX, tag);
            let resp = send_one(&sock_path, &mismatch).await.expect("answer");
            assert_eq!(resp.verdict, Verdict::ProtocolError);
        }
    }

    // Phase 2: the outcome lines after the rejection budget is spent.
    let allow = send_one(&sock_path, &request(CURRENT_VERSION, uid, u64::MAX, 0xA1))
        .await
        .expect("answer");
    assert_eq!(allow.verdict, Verdict::Allow, "matching live face");
    pad.set_result(PadResult::spoof(0.04, AttackType::PrintPhoto));
    let spoof = send_one(&sock_path, &request(CURRENT_VERSION, uid, u64::MAX, 0xA2))
        .await
        .expect("answer");
    assert_ne!(spoof.verdict, Verdict::Allow, "spoof vetoed");

    // Phase 3: rate-limited `Auth` requests.
    for i in 0..FLOOD {
        let resp = send_one(
            &sock_path,
            &request(CURRENT_VERSION, uid, u64::MAX, i as u8),
        )
        .await
        .expect("answer");
        assert_eq!(resp.verdict, Verdict::ProtocolError, "rate-limited");
    }

    server.abort();
    camera.stop();

    let logs = buffer.contents();
    let lines: Vec<&str> = logs.lines().filter(|l| !l.trim().is_empty()).collect();
    let allow_lines = lines.iter().filter(|l| l.contains(ALLOW_LINE)).count();
    let spoof_lines = lines.iter().filter(|l| l.contains(SPOOF_LINE)).count();
    assert_eq!(
        allow_lines, 1,
        "the Allow outcome line is never throttled:\n{logs}"
    );
    assert_eq!(
        spoof_lines, 1,
        "the spoof outcome line is never throttled:\n{logs}"
    );
    assert!(
        !logs.contains("Rendered authentication response"),
        "the per-response line is not emitted at info:\n{logs}"
    );
    // Lines of the two real attempts (outcome lines and what the biometric path of an enrolled
    // account logs) are bounded by the attempt quota, not by the flood.
    let other_lines = lines
        .iter()
        .filter(|l| !l.contains(ALLOW_LINE) && !l.contains(SPOOF_LINE))
        .count();
    let flood_requests = FLOOD * 3 + FLOOD;
    assert!(
        other_lines <= BURST as usize + 2,
        "{flood_requests} refused requests must give at most the burst ({BURST}) of lines plus \
         one outcome line per real attempt, got {other_lines}:\n{logs}"
    );
}
