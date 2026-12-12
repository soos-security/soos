//! Contractual test: with evidence enabled, a `PasswordFailed` event sent while no camera
//! capture exists consumes no quota (security review 2026-11-10, EVID-02 verifier fix note,
//! GitHub #529; matrix row DAL15).
//!
//! Contract: the dispatcher checks the camera before the event gate records the event, so a
//! flood sent while the camera is cold cannot use up the quota that a later failure (camera
//! warm) needs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::AsyncWriteExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{BiometricStore, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::limits::PeerLimitsConfig;
use soos_daemon::pipeline::PipelineComponents;
use soos_daemon::subordinate_ids::SubordinateIdSource;
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{AuthorizationEngine, RateLimitConfig, RateLimiter, ThresholdConfig};
use soos_protocol::codec::encode;
use soos_protocol::types::{Event, EventKind, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn dispatcher_config() -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections: 4,
        connection_timeout: Duration::from_millis(2000),
        enforce_active_session: false,
        logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
    }
}

async fn wait_for_frame(camera: &MockCameraManager) {
    for _ in 0..200 {
        if camera.latest_frame().is_some() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the mock camera produced no frame");
}

fn evidence_pipeline(
    temp: &Path,
    camera: Arc<MockCameraManager>,
) -> (PipelineComponents, Arc<EvidenceStore>) {
    let bio_key = BioMasterKey::generate().expect("bio key");
    let bio_store =
        Arc::new(BiometricStore::new(temp.join("biometrics"), bio_key).expect("bio store"));
    let ev_dir = temp.join("evidence");
    std::fs::create_dir_all(&ev_dir).expect("evidence dir");
    let evidence_store = Arc::new(EvidenceStore::new(
        EvidenceConfig {
            enabled: true,
            base_dir: ev_dir,
            retention_days: 1,
            daily_cap_per_uid: 100,
            key_path: temp.join("evidence.key"),
        },
        EvMasterKey::generate().expect("evidence key"),
    ));
    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(320, 240, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        VisionPipelineConfig::default(),
    ));
    let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
        ThresholdConfig::default(),
        RateLimiter::new(RateLimitConfig::new(5, 60_000_000_000)),
    )));
    let components = PipelineComponents {
        camera,
        vision,
        biometric_store: bio_store,
        evidence_store: Arc::clone(&evidence_store),
        policy,
    };
    (components, evidence_store)
}

fn count_snapshots(store: &EvidenceStore) -> usize {
    let mut total = 0;
    for entry in std::fs::read_dir(&store.config().base_dir).expect("read dir") {
        let entry = entry.expect("entry");
        if entry.path().is_dir() {
            let date = entry.file_name().to_string_lossy().to_string();
            total += store.list_snapshots_for_date(&date).expect("list").len();
        }
    }
    total
}

/// Sends `count` self-reported `PasswordFailed` events, one connection each, and waits until
/// the dispatcher has handled every one of them and drained the evidence writes.
async fn send_events(
    dispatcher: &Arc<ConnectionDispatcher>,
    sock_path: &Path,
    count: u8,
    base: u8,
) {
    let listener = UnixListener::bind(sock_path).expect("bind");
    let disp = Arc::clone(dispatcher);
    let server = tokio::spawn(async move {
        for _ in 0..count {
            if let Ok((stream, _)) = listener.accept().await {
                let _ = disp.handle_connection(stream).await;
            }
        }
    });
    let uid = nix::unistd::getuid().as_raw();
    for nonce in 0..count {
        let mut client = UnixStream::connect(sock_path).await.expect("connect");
        let event = Event {
            version: CURRENT_VERSION,
            kind: EventKind::PasswordFailed,
            request_id: Some([base.wrapping_add(nonce); 32]),
            uid: Some(uid),
            service: "swaylock".into(),
            timestamp_monotonic_ns: 1,
        };
        client
            .write_all(&encode(&event).expect("encode"))
            .await
            .expect("write");
        client.flush().await.expect("flush");
        drop(client);
    }
    tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("server finished")
        .expect("server task");
    let _ = dispatcher
        .evidence_writes()
        .drain(Duration::from_secs(5))
        .await;
    let _ = std::fs::remove_file(sock_path);
}

#[tokio::test]
async fn test_dal15_events_without_a_camera_capture_consume_no_quota() {
    let dir = tempdir().expect("tempdir");
    let camera_config = CameraConfigBuilder::new()
        .device_path("/dev/null")
        .resolution(320, 240)
        .fps(30)
        .idle_timeout(Duration::from_secs(60))
        .format(PixelFormat::Rgb24)
        .warmup_frames(0)
        .build();
    let camera = Arc::new(MockCameraManager::new(camera_config));
    wait_for_frame(&camera).await;
    let (components, evidence_store) = evidence_pipeline(dir.path(), Arc::clone(&camera));
    let dispatcher = Arc::new(
        ConnectionDispatcher::with_pipeline(
            dispatcher_config(),
            Arc::new(HealthState::new()),
            components,
        )
        .with_subordinate_id_source(SubordinateIdSource::disabled())
        .with_peer_limits(PeerLimitsConfig {
            max_events_per_window: 2,
            event_window: Duration::from_secs(60),
            ..PeerLimitsConfig::default()
        }),
    );
    let sock_path = dir.path().join("events.sock");

    // Camera cold: no capture exists, so nothing is stored and no quota may be consumed.
    camera.set_starved(true);
    assert!(
        camera.latest_frame().is_none(),
        "starved camera has no frame"
    );
    send_events(&dispatcher, &sock_path, 4, 0).await;
    assert_eq!(
        count_snapshots(&evidence_store),
        0,
        "no capture without a frame"
    );

    // Camera warm again: the quota (2 per window) must still be whole.
    camera.set_starved(false);
    wait_for_frame(&camera).await;
    send_events(&dispatcher, &sock_path, 3, 100).await;
    assert_eq!(
        count_snapshots(&evidence_store),
        2,
        "events sent while the camera was cold must not have used the event quota"
    );
}
