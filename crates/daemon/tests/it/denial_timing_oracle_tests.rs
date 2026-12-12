//! Contractual, *measured* distinguishability test for GitHub #631 / VPAD-01 (security
//! review 2026-11-10, `AI/architect_spec_face_backoff.md` §6, §8 "The distinguishability
//! test (explicitly required)", layer 2).
//!
//! §8 explicitly flags that an assertion that a constant exists proves nothing: this test
//! drives the real `ConnectionDispatcher` over a real `UnixListener` (the harness idiom of
//! `crates/daemon/tests/it/rate_limit_reservation_tests.rs`) and measures real response latency
//! for two classes of denied `Auth` request against the *same* dispatcher:
//! - a PAD-failing (spoof-vetoed) pipeline: today, the consensus loop ends after the first
//!   evaluated capture (`ConsensusDecision::SpoofVetoed`), so the response is issued after
//!   about one mock inference;
//! - a live-but-non-matching pipeline: the consensus loop never reaches a decision, so it
//!   keeps evaluating captures until the request deadline.
//!
//! The measurement is `response.issued_monotonic_ns - request_start_ns`, both read through
//! the dispatcher's injectable monotonic clock (`ConnectionDispatcher::with_clock_fn`): this
//! is the instant the daemon itself stamped the response (`stamp_response`,
//! `dispatcher.rs`), not a client-side wall-clock guess. There is deliberately no injectable
//! `Instant` (spec §11 item 3: `RequestDeadline::remaining` calls `Instant::now()`
//! internally) and no manipulation of the clock offset is needed here: the hold this test
//! proves the existence of is a real, bounded sleep against the real deadline, so the
//! monotonic clock function is passed through unmodified (`current_monotonic_nanos`) and
//! real elapsed wall-clock time *is* the injected-clock measurement.
//!
//! Tolerance rationale (`TOLERANCE_MS`): the spec's own latency table (§6) gives a pre-fix
//! gap on the order of ~80ms (spoof, ~1 inference) vs. ~870ms+ (non-match, near-full
//! client budget) on the packaged `system-auth` line. On this harness the mocked inference
//! pipeline has no real model latency at all, so the pre-fix gap is essentially the whole
//! client budget (a few milliseconds for the spoof class vs. the full ~250ms budget for the
//! non-match class). A tolerance of a few tens of milliseconds against a multi-hundred-ms
//! floor is generous for CI jitter while remaining far below that gap, so it cannot mask the
//! fix *not* being present.
//!
//! Running this test against the pre-fix dispatcher (today, before
//! `hold_denial_until_floor` exists) is **expected to fail** assertions (a) and (b) below:
//! the spoof class returns after about one mock inference (a few milliseconds) instead of at
//! the floor (~250ms), while the non-match class runs close to the full budget. That failure
//! is this phase's Red evidence; this file does not need the pre-fix code checked out
//! separately to record it; it already compiles and runs against the current dispatcher.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions, unwrap and indexing"
)]

use crate::common;

use std::sync::Arc;
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use common::template_with_similarity;
use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey as BioMasterKey};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::{current_monotonic_nanos, PipelineComponents};
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{AttackType, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{
    AuthorizationEngine, FaceBackoffConfig, RateLimitConfig, RateLimiter, ThresholdConfig,
};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, Response, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

/// Client budget given to every request in this test (the client deadline sent over the
/// wire), chosen comfortably larger than any mock-inference overhead so the floor is
/// unambiguous.
const CLIENT_BUDGET_MS: u64 = 300;

/// Mirrors `RESPONSE_WRITE_MARGIN_MS` (`crates/daemon/src/inference.rs`): `RequestDeadline`
/// subtracts this from the client budget, so the expected floor is `CLIENT_BUDGET_MS -
/// RESPONSE_WRITE_MARGIN_MS`.
const RESPONSE_WRITE_MARGIN_MS: u64 = 50;

/// See the tolerance rationale in the file doc comment.
const TOLERANCE_MS: i64 = 40;

const SAMPLES: usize = 6;

#[derive(Clone, Copy)]
enum Scene {
    /// Every capture is classified as a presentation attack: `SpoofVetoed` after the first
    /// evaluated frame.
    Spoof,
    /// Every capture is live but never matches the enrolled template: the consensus never
    /// completes, so the loop runs until the request deadline.
    NonMatch,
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

async fn fixture(scene: Scene) -> Fixture {
    let temp_dir = tempdir().expect("tempdir");
    let sock_path = temp_dir.path().join("denial_timing_oracle.sock");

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
            // Must match the 640x480 canvas `MockFaceDetector::new_centered_face` assumes
            // below: a smaller frame leaves the detector's box taller/wider than the frame
            // itself, which trips the GitHub #632 pre-PAD context-scale gate
            // (`FaceTooClose`) and turns this latency-oracle test into a context-scale test
            // by accident.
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

    // A throwaway, always-live pipeline computes the frame's embedding so both scenes
    // enroll a template in the same embedding space, whatever the runtime scene's own PAD
    // behaviour is (the Spoof scene's own vision pipeline never scores a live PAD result,
    // so it cannot be used to compute the enrollment embedding itself).
    let probe_vision = VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        vision_config.clone(),
    );
    let frame_embedding = probe_vision
        .process_frame(&frame)
        .expect("probe frame")
        .embedding
        .as_slice()
        .to_vec();

    let uid = nix::unistd::getuid().as_raw();
    let template = match scene {
        // Irrelevant to the outcome (PAD always vetoes first), kept at similarity 1.0 for
        // simplicity.
        Scene::Spoof => frame_embedding.clone(),
        // Orthogonal to the runtime embedding: cosine similarity ~0.0, reliably below
        // match_threshold = 0.45 for the whole run.
        Scene::NonMatch => template_with_similarity(&frame_embedding, 0.0),
    };
    let enroll_template = BiometricTemplate::new(
        uid,
        "mock-model".into(),
        "1.0".into(),
        1,
        zeroize::Zeroizing::new(template),
    )
    .expect("template");
    bio_store.enroll(&enroll_template).expect("enroll");

    let pad = match scene {
        Scene::Spoof => Arc::new(MockPadDetector::new_spoof(AttackType::ScreenReplay, 0.05)),
        Scene::NonMatch => Arc::new(MockPadDetector::new_live()),
    };
    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        pad,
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
            PipelineComponents::new(
                camera.clone(),
                vision,
                bio_store,
                evidence_store,
                policy.clone(),
            ),
        )
        // Explicit per spec §8's test-hook row: the response's issuance instant is read
        // through this same injected clock, not an implicit one.
        .with_clock_fn(current_monotonic_nanos)
        // GitHub #631 (VPAD-01, measured here) and GitHub #507 (the escalating spoof
        // back-off) are independent mechanisms; the default back-off config would charge a
        // cool-down starting at the fixture's 4th `SpoofVetoed` sample
        // (`FaceBackoffConfig::DEFAULT_FREE_VETOES == 3`) and that cool-down refusal is
        // deliberately *not* held (spec §2.7(b): a refusal before a scan starts does not
        // depend on what was presented to the camera), which would make later spoof samples
        // return near-instantly for a reason unrelated to the latency floor under test here.
        // `free_vetoes: u32::MAX` keeps every veto of this fixture's `SAMPLES` run free.
        .with_face_backoff_store(Arc::new(FaceBackoffStore::new_in_memory(
            FaceBackoffConfig {
                free_vetoes: u32::MAX,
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

fn auth_request(uid: u32, tag: u8, deadline_monotonic_ns: u64) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [tag; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns,
    }
}

async fn send_auth(sock_path: &std::path::Path, req: Request) -> Response {
    let mut client = UnixStream::connect(sock_path).await.expect("connect");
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

/// Runs `SAMPLES` sequential requests against `fixture`, returning
/// `response.issued_monotonic_ns - request_start_ns` for each, in milliseconds. Sequential
/// (not concurrent) so each sample is an independent, uncontended measurement.
async fn measure(fixture: &Fixture) -> Vec<i64> {
    let mut samples = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES {
        let request_start_ns = current_monotonic_nanos().expect("clock");
        let deadline_monotonic_ns =
            request_start_ns.saturating_add(CLIENT_BUDGET_MS.saturating_mul(1_000_000));
        let req = auth_request(fixture.uid, 0x10 + i as u8, deadline_monotonic_ns);
        let resp = send_auth(&fixture.sock_path, req).await;
        let elapsed_ns = i64::try_from(resp.issued_monotonic_ns)
            .unwrap_or(i64::MAX)
            .saturating_sub(i64::try_from(request_start_ns).unwrap_or(i64::MAX));
        samples.push(elapsed_ns / 1_000_000);
    }
    samples
}

fn median_ms(mut values: Vec<i64>) -> f64 {
    values.sort_unstable();
    let n = values.len();
    assert!(n > 0);
    if n % 2 == 1 {
        values[n / 2] as f64
    } else {
        (values[n / 2 - 1] as f64 + values[n / 2] as f64) / 2.0
    }
}

/// GitHub #631 / VPAD-01: a spoof-vetoed request and a live-but-non-matching request must be
/// indistinguishable by response latency. See the file doc comment for the full rationale
/// and the explicit, documented pre-fix failure expectation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_vpad01_spoof_and_non_match_denials_are_latency_indistinguishable() {
    let spoof_fixture = fixture(Scene::Spoof).await;
    let spoof_samples = measure(&spoof_fixture).await;

    let non_match_fixture = fixture(Scene::NonMatch).await;
    let non_match_samples = measure(&non_match_fixture).await;

    let floor_ms = i64::try_from(CLIENT_BUDGET_MS - RESPONSE_WRITE_MARGIN_MS).unwrap();

    // (a) Every sample of both classes is at or above the common floor (minus a small
    // allowance for the clock reading taken client-side, before the connection is even
    // made, and for scheduling jitter). Pre-fix, the spoof class answers after about one
    // mock inference -- a few milliseconds -- which is far below this floor: this
    // assertion is EXPECTED TO FAIL against the current (pre-#631) dispatcher.
    for (label, samples) in [("spoof", &spoof_samples), ("non_match", &non_match_samples)] {
        for &sample in samples {
            assert!(
                sample >= floor_ms - TOLERANCE_MS,
                "{label}: sample {sample}ms is below the floor {floor_ms}ms (tolerance \
                 {TOLERANCE_MS}ms); samples={samples:?}"
            );
        }
    }

    // (b) The two sample sets are statistically indistinguishable: the medians must be
    // close. Pre-fix, the medians differ by roughly the whole client budget (spoof returns
    // almost immediately, non-match runs close to the full budget): EXPECTED TO FAIL
    // against the current dispatcher.
    let spoof_median = median_ms(spoof_samples.clone());
    let non_match_median = median_ms(non_match_samples.clone());
    assert!(
        (spoof_median - non_match_median).abs() <= TOLERANCE_MS as f64,
        "median(spoof)={spoof_median}ms median(non_match)={non_match_median}ms differ by \
         more than the {TOLERANCE_MS}ms tolerance; spoof_samples={spoof_samples:?} \
         non_match_samples={non_match_samples:?}"
    );

    // (c) The fastest sample of each class must not diverge by more than the tolerance
    // either (a single very fast spoof response is exactly the oracle GitHub #631 closes).
    let spoof_min = *spoof_samples.iter().min().unwrap();
    let non_match_min = *non_match_samples.iter().min().unwrap();
    assert!(
        non_match_min - spoof_min <= TOLERANCE_MS,
        "min(spoof)={spoof_min}ms is below min(non_match)={non_match_min}ms by more than \
         the {TOLERANCE_MS}ms tolerance -- a fast spoof outlier is exactly the timing oracle \
         GitHub #631 closes; spoof_samples={spoof_samples:?} \
         non_match_samples={non_match_samples:?}"
    );
}
