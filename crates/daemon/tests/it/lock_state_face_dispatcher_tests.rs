//! Contract tests of `RequestKind::LockStateFace` on the dispatcher read path and of the
//! face-in-view producer of the consensus (GitHub #840, owner decisions of 2026-12-20, spec
//! `AI/architect_spec_lock_eyes_face_signal.md` §2.2 and §2.3; matrix LEF3 and LEF4).
//!
//! - LEF3: `LockStateFace` is served by the `LockState` read path: same readers (local seat
//!   session), same neutral answer (`face_in_view` false), same quota; a plain `LockState`
//!   request is still answered with the four-field `LockStateResponse`; a PAM `Auth` scan
//!   raises the bit when the detector saw a face (live or spoof) and never without one.
//! - LEF4: `observe_faces` marks a scan for every detector hit (one face, several faces, a
//!   quality-gate rejection, a presentation-attack failure) and never for no face or a face
//!   below the detector confidence; without `observe_faces` nothing is marked.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{build_pipeline, Enrollment, PipelineOptions, PipelineParts};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::consensus::{observe_faces, run_face_consensus, ConsensusContext};
use soos_daemon::dispatcher::{ConnectionDispatcher, ReasonDisclosure};
use soos_daemon::health::HealthState;
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::lock_state::{
    LockStateBoard, ScanEnd, FACE_IN_VIEW_REVEAL_DELAY_MS, LOCK_STATE_MAX_REQUESTS_PER_SEC,
    NOT_RECOGNIZED_REVEAL_FLOOR_MS,
};
use soos_daemon::pipeline::{current_monotonic_nanos, DECISION_BUDGET_MS};
use soos_daemon::session::SessionValidator;
use soos_inference_ort::{
    AttackType, BoundingBox, EmbeddingExtractor, FaceDetection, FaceDetector,
    MockEmbeddingExtractor, MockFaceDetector, MockPadDetector, PadDetector, PadResult,
};
use soos_policy::ThresholdConfig;
use soos_protocol::codec::{decode, encode};
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    LockStateFaceResponse, LockStateResponse, LockWidgetState, ReasonClass, Request, RequestKind,
    Response, Verdict, CURRENT_VERSION,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

const MS: u64 = 1_000_000;
const FLOOR_NS: u64 = NOT_RECOGNIZED_REVEAL_FLOOR_MS * MS;

fn peer_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn now() -> u64 {
    current_monotonic_nanos().unwrap()
}

fn request(kind: RequestKind, uid: u32, nonce: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind,
        request_id: [nonce; 32],
        uid_hint: uid,
        service: "soos-lockstatus".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn auth_request(uid: u32, nonce: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [nonce; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn write_local_seat_session(dir: &Path, uid: u32) {
    std::fs::write(
        dir.join("7"),
        format!("UID={uid}\nACTIVE=1\nREMOTE=0\nSEAT=seat0\nCLASS=user\n"),
    )
    .unwrap();
}

struct Harness {
    parts: PipelineParts,
    board: LockStateBoard,
    sock: PathBuf,
    _sock_dir: tempfile::TempDir,
}

/// `sessions`: `None` = session enforcement off (mock harness), `Some(with_session)` = a
/// validator over an empty or populated sessions directory.
async fn harness(sessions: Option<bool>) -> Harness {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(peer_uid(), Enrollment::LiveIdentity)];
    let parts = build_pipeline(options).await;
    let board = LockStateBoard::new();
    let sock_dir = tempfile::tempdir().unwrap();
    let sessions_dir = sock_dir.path().join("sessions");
    std::fs::create_dir_all(&sessions_dir).unwrap();
    let mut dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: sessions_dir.clone(),
        },
        Arc::new(HealthState::new()),
        parts.components.clone(),
    )
    .with_inference_gate(InferenceGate::new(1, Duration::from_millis(80)))
    .with_lock_state_board(board.clone())
    .with_reason_disclosure(ReasonDisclosure::AllPeers);
    if let Some(with_session) = sessions {
        if with_session {
            write_local_seat_session(&sessions_dir, peer_uid());
        }
        dispatcher =
            dispatcher.with_session_validator(SessionValidator::with_sessions_dir(sessions_dir));
    }
    let sock = sock_dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let dispatcher = Arc::new(dispatcher);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = Arc::clone(&dispatcher);
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });
    Harness {
        parts,
        board,
        sock,
        _sock_dir: sock_dir,
    }
}

async fn read_frame(stream: &mut UnixStream) -> Vec<u8> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.expect("read length");
    let size = u32::from_be_bytes(len) as usize;
    let mut frame = vec![0u8; 4 + size];
    frame[..4].copy_from_slice(&len);
    stream.read_exact(&mut frame[4..]).await.expect("read body");
    frame
}

async fn raw_answer(sock: &Path, req: &Request) -> Vec<u8> {
    let mut stream = UnixStream::connect(sock).await.expect("connect");
    stream
        .write_all(&encode_request(req).expect("encode"))
        .await
        .expect("write");
    read_frame(&mut stream).await
}

async fn ask_face(sock: &Path, nonce: u8) -> LockStateFaceResponse {
    let frame = raw_answer(
        sock,
        &request(RequestKind::LockStateFace, peer_uid(), nonce),
    )
    .await;
    assert!(
        decode::<Response>(&frame).is_err() && decode::<LockStateResponse>(&frame).is_err(),
        "a face answer has exactly one interpretation"
    );
    decode::<LockStateFaceResponse>(&frame).expect("a LockStateFaceResponse")
}

fn face_answer(state: LockWidgetState, sequence: u64, face_in_view: bool) -> LockStateFaceResponse {
    LockStateFaceResponse {
        version: CURRENT_VERSION,
        state,
        sequence,
        remote_view: false,
        face_in_view,
    }
}

/// A scan of the peer UID begun `ago_ms` ago with a face hit `hit_ms` after its start.
fn latch_face(
    board: &LockStateBoard,
    ago_ms: u64,
    hit_ms: u64,
) -> soos_daemon::lock_state::ScanGuard {
    let begin = now() - ago_ms * MS;
    let scan = board.begin_scan(peer_uid(), begin);
    scan.face_marker().mark(begin + hit_ms * MS, None);
    scan
}

// ---------------------------------------------------------------------------------------
// LEF3: read path
// ---------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_face_request_reads_idle_without_a_scan() {
    let h = harness(None).await;
    assert_eq!(
        ask_face(&h.sock, 1).await,
        face_answer(LockWidgetState::Idle, 0, false)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_face_request_reads_the_latched_bit_beside_the_scan_state() {
    let h = harness(None).await;
    let _scan = latch_face(&h.board, 1_000, 100);
    assert_eq!(
        ask_face(&h.sock, 2).await,
        face_answer(LockWidgetState::Scanning, 1, true)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_no_local_seat_session_reads_the_neutral_answer() {
    let without = harness(Some(false)).await;
    let _scan = latch_face(&without.board, 1_000, 100);
    assert_eq!(
        ask_face(&without.sock, 3).await,
        face_answer(LockWidgetState::Idle, 0, false)
    );
    let with = harness(Some(true)).await;
    let _scan = latch_face(&with.board, 1_000, 100);
    assert_eq!(
        ask_face(&with.sock, 4).await,
        face_answer(LockWidgetState::Scanning, 1, true)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_plain_lock_state_answer_is_unchanged() {
    let h = harness(None).await;
    let _scan = latch_face(&h.board, 1_000, 100);
    let frame = raw_answer(&h.sock, &request(RequestKind::LockState, peer_uid(), 5)).await;
    assert_eq!(
        frame.len() - 4,
        4,
        "version, state, sequence 1, remote_view"
    );
    assert_eq!(
        decode::<LockStateResponse>(&frame).expect("the four-field answer"),
        LockStateResponse {
            version: CURRENT_VERSION,
            state: LockWidgetState::Scanning,
            sequence: 1,
            remote_view: false,
        }
    );
    assert!(decode::<LockStateFaceResponse>(&frame).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_other_uid_is_refused() {
    let uid = peer_uid();
    if uid == 0 {
        return;
    }
    let h = harness(None).await;
    let frame = raw_answer(&h.sock, &request(RequestKind::LockStateFace, uid + 1, 6)).await;
    let resp = decode::<Response>(&frame).expect("a refusal");
    assert_eq!(
        (resp.verdict, resp.reason_class),
        (Verdict::ProtocolError, ReasonClass::UidMismatch)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_face_and_plain_requests_share_one_quota() {
    let h = harness(None).await;
    let mut stream = UnixStream::connect(&h.sock).await.expect("connect");
    let mut answered = 0u32;
    let mut refused = 0u32;
    for nonce in 0..(LOCK_STATE_MAX_REQUESTS_PER_SEC as u8 + 2) {
        let kind = if nonce % 2 == 0 {
            RequestKind::LockState
        } else {
            RequestKind::LockStateFace
        };
        stream
            .write_all(&encode_request(&request(kind, peer_uid(), nonce)).unwrap())
            .await
            .unwrap();
        let frame = read_frame(&mut stream).await;
        if let Ok(resp) = decode::<Response>(&frame) {
            assert_eq!(
                (resp.verdict, resp.reason_class),
                (Verdict::ProtocolError, ReasonClass::RateLimited)
            );
            refused += 1;
        } else {
            answered += 1;
        }
    }
    assert_eq!(answered, LOCK_STATE_MAX_REQUESTS_PER_SEC);
    assert_eq!(refused, 2, "the two kinds draw on one per-UID quota");
}

/// Samples the face bit of the peer UID from `begin_ns` until `until_ns`; returns
/// `(first_true_offset_ms, last_true_offset_ms)`.
async fn sample_face(board: &LockStateBoard, begin_ns: u64, until_ns: u64) -> Option<(u64, u64)> {
    let mut first = None;
    let mut last = None;
    while now() < until_ns {
        let at = now();
        if board.face_in_view(peer_uid(), at) {
            let off = (at - begin_ns) / MS;
            first.get_or_insert(off);
            last = Some(off);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    first.zip(last)
}

async fn auth_then_sample(h: &Harness, nonce: u8) -> (Response, Option<(u64, u64)>) {
    let begin = now();
    let mut stream = UnixStream::connect(&h.sock).await.expect("connect");
    stream
        .write_all(&encode(&auth_request(peer_uid(), nonce)).expect("encode"))
        .await
        .expect("write");
    let board = h.board.clone();
    let sampler =
        tokio::spawn(async move { sample_face(&board, begin, begin + FLOOR_NS + 600 * MS).await });
    let resp = decode::<Response>(&read_frame(&mut stream).await).expect("auth response");
    (resp, sampler.await.unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_auth_scan_with_a_live_face_raises_the_bit_until_the_reveal() {
    let h = harness(None).await;
    let (resp, seen) = auth_then_sample(&h, 0x41).await;
    assert_eq!(resp.verdict, Verdict::Allow, "precondition: a live match");
    let (first, last) = seen.expect("the bit was raised during the scan");
    assert!(
        first >= FACE_IN_VIEW_REVEAL_DELAY_MS,
        "never before the reveal delay: {first} ms"
    );
    assert!(
        last < NOT_RECOGNIZED_REVEAL_FLOOR_MS + 300,
        "cleared at the reveal: last seen at {last} ms"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_auth_scan_with_a_spoof_raises_the_bit_like_a_live_face() {
    let h = harness(None).await;
    h.parts
        .pad
        .set_result(PadResult::spoof(0.04, AttackType::PrintPhoto));
    let (resp, seen) = auth_then_sample(&h, 0x42).await;
    assert_ne!(resp.verdict, Verdict::Allow, "precondition: a veto");
    let (first, last) = seen.expect("a spoof is a face in view too");
    assert!(first >= FACE_IN_VIEW_REVEAL_DELAY_MS);
    assert!(
        last + 300 >= NOT_RECOGNIZED_REVEAL_FLOOR_MS,
        "an early veto keeps the bit until the reveal floor: last seen at {last} ms"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef3_auth_scan_without_a_face_never_raises_the_bit() {
    let h = harness(None).await;
    h.parts.detector.set_detections(Vec::new());
    let (resp, seen) = auth_then_sample(&h, 0x43).await;
    assert_ne!(resp.verdict, Verdict::Allow);
    assert_eq!(seen, None, "no face, no bit");
}

// ---------------------------------------------------------------------------------------
// LEF4: the consensus producer
// ---------------------------------------------------------------------------------------

const W: u32 = 640;
const H: u32 = 480;

fn detection(x0: f32, y0: f32, side: f32, score: f32) -> FaceDetection {
    let bbox = BoundingBox::new(x0, y0, x0 + side, y0 + side);
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&bbox);
    FaceDetection::with_landmarks(bbox, score, landmarks)
}

/// Runs one interactive consensus over a mock camera with `detections` and `pad`, wrapped in
/// `observe_faces` when `observed`, and returns whether the scan's face bit was set.
async fn consensus_marks(detections: Vec<FaceDetection>, pad: PadResult, observed: bool) -> bool {
    consensus_marks_in(PixelFormat::Rgb24, detections, pad, observed).await
}

/// [`consensus_marks`] with a mock camera that streams `format`.
async fn consensus_marks_in(
    format: PixelFormat,
    detections: Vec<FaceDetection>,
    pad: PadResult,
    observed: bool,
) -> bool {
    let camera = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(W, H)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(format)
            .warmup_frames(0)
            .build(),
    ));
    for _ in 0..200 {
        if camera.latest_frame().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let detector: Arc<dyn FaceDetector> =
        Arc::new(MockFaceDetector::new_with_detections(detections));
    let pad: Arc<dyn PadDetector> = Arc::new(MockPadDetector::new_with_result(pad));
    let extractor: Arc<dyn EmbeddingExtractor> = Arc::new(MockEmbeddingExtractor::new(512));
    let vision = Arc::new(VisionPipeline::new(
        detector,
        pad,
        extractor,
        VisionPipelineConfig {
            min_face_confidence: 0.70,
            match_threshold: 0.45,
            pad_threshold: 0.80,
            target_width: 112,
            target_height: 112,
            ..Default::default()
        },
    ));
    let gate = InferenceGate::new(1, Duration::from_millis(80));
    let camera_manager: Arc<dyn CameraManager> = camera.clone();
    let ctx = ConsensusContext {
        camera: &camera_manager,
        vision: &vision,
        inference: &gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock: soos_daemon::pipeline::current_boot_nanos,
        priority: InferencePriority::Interactive,
        uid: 1000,
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    let template = vec![0.0442_f32; 512];
    let board = LockStateBoard::new();
    let begin = now();
    let scan = board.begin_scan(1000, begin);
    let deadline = RequestDeadline::compute(
        now(),
        0,
        Instant::now(),
        Duration::from_millis(DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS),
    );
    if observed {
        let _run = observe_faces(
            scan.face_marker(),
            run_face_consensus(&ctx, &template, deadline),
        )
        .await;
    } else {
        let _run = run_face_consensus(&ctx, &template, deadline).await;
    }
    camera.stop();
    scan.finish(ScanEnd::NotRecognized, Some(now()));
    // Read inside the running phase, well after any reveal delay.
    board.face_in_view(1000, begin + FLOOR_NS - MS)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_one_live_face_is_a_hit() {
    assert!(
        consensus_marks(
            vec![detection(220.0, 120.0, 200.0, 0.95)],
            PadResult::live(0.99),
            true
        )
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_a_presentation_attack_is_a_hit() {
    assert!(
        consensus_marks(
            vec![detection(220.0, 120.0, 200.0, 0.95)],
            PadResult::spoof(0.04, AttackType::PrintPhoto),
            true
        )
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_several_faces_are_a_hit() {
    assert!(
        consensus_marks(
            vec![
                detection(40.0, 120.0, 200.0, 0.95),
                detection(380.0, 120.0, 200.0, 0.95)
            ],
            PadResult::live(0.99),
            true
        )
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_a_quality_gate_rejection_is_a_hit() {
    // A 24 px face is below the minimum face size: an unusable capture, still a face in view.
    assert!(
        consensus_marks(
            vec![detection(300.0, 220.0, 24.0, 0.95)],
            PadResult::live(0.99),
            true
        )
        .await
    );
}

/// A picture without colour is refused after the detection (ADR 2026-12-26 "Colour Cameras Only
/// Until Infrared Is Proven"): an unusable capture, still a face in view.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cco11_a_face_without_colour_is_a_hit() {
    assert!(
        consensus_marks_in(
            PixelFormat::Grey,
            vec![detection(220.0, 120.0, 200.0, 0.95)],
            PadResult::live(0.99),
            true
        )
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_no_face_is_not_a_hit() {
    assert!(!consensus_marks(Vec::new(), PadResult::live(0.99), true).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_a_face_below_the_detector_confidence_is_not_a_hit() {
    assert!(
        !consensus_marks(
            vec![detection(220.0, 120.0, 200.0, 0.30)],
            PadResult::live(0.99),
            true
        )
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_lef4_without_observe_faces_nothing_is_marked() {
    assert!(
        !consensus_marks(
            vec![detection(220.0, 120.0, 200.0, 0.95)],
            PadResult::live(0.99),
            false
        )
        .await
    );
}
