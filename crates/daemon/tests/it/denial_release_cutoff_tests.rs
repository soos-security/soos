//! Contract tests of the denial release cut-off (review VPAD-01, GitHub #631; ADR 2026-12-26
//! "A Face Denial Never Waits for a Late Inference"; matrix DRC1–DRC8).
//!
//! Every face denial is released at the request deadline. A non-match runs captures until that
//! deadline, so its last inference could overrun it and delay the answer, while a
//! presentation-attack veto, decided at the first capture, never did: late answers told the two
//! apart on a loaded PC. A PAM (`Interactive`) run now stops waiting for its inference at the
//! deadline. The blocking job cannot be cancelled: it ends on its own, keeps the inference slot
//! until then, and its result is dropped.
//!
//! The overrun is simulated by a [`STALL`] inside one inference, far longer than any budget
//! used here, so "answered before the stalled inference ended" needs no tight tolerance.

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

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{build_pipeline, Enrollment, PipelineOptions, PipelineParts, MS_NS};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::consensus::{run_face_consensus, ConsensusContext, ConsensusRun};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, MAX_INFERENCE_ESTIMATE_MS,
    RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::lock_state::LockStateBoard;
use soos_daemon::pipeline::{current_boot_nanos, current_monotonic_nanos};
use soos_inference_ort::{AttackType, FaceDetector, PadResult};
use soos_policy::{ConsensusDecision, FrameClass, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};

/// Duration of the overrunning inference.
const STALL: Duration = Duration::from_secs(3);

/// Decision budget of every run: enough for the captures before the stalled one, and less than
/// [`STALL`] by a margin no scheduling delay of a loaded machine reaches.
const BUDGET_MS: u64 = 1000;

/// Stalls the `nth` inference (1-based) for `stall`.
fn stall_inference(parts: &PipelineParts, nth: usize, stall: Duration) {
    let calls = AtomicUsize::new(0);
    parts.set_extractor_hook(move || {
        if calls.fetch_add(1, Ordering::SeqCst) + 1 == nth {
            std::thread::sleep(stall);
        }
    });
}

/// Runs one consensus with [`BUDGET_MS`]; returns it with its duration.
async fn consensus(
    parts: &PipelineParts,
    gate: &InferenceGate,
    priority: InferencePriority,
) -> (ConsensusRun, Duration) {
    let ctx = ConsensusContext {
        camera: &parts.components.camera,
        vision: &parts.components.vision,
        inference: gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock: current_boot_nanos,
        priority,
        uid: 1000,
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    let started = Instant::now();
    let now_ns = current_monotonic_nanos().unwrap();
    let deadline = RequestDeadline::compute(
        now_ns,
        now_ns + (BUDGET_MS + RESPONSE_WRITE_MARGIN_MS) * MS_NS,
        started,
        Duration::from_secs(30),
    );
    let run = run_face_consensus(&ctx, &parts.frame_embedding, deadline).await;
    (run, started.elapsed())
}

fn gate() -> InferenceGate {
    InferenceGate::new(1, Duration::from_millis(1))
}

/// DRC1: a PAM run whose inference overruns the deadline is finalized at the deadline, not when
/// the inference ends, and not before the deadline either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_interactive_run_ends_at_the_deadline_not_after_its_inference() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    stall_inference(&parts, 1, STALL);
    let (run, elapsed) = consensus(&parts, &gate(), InferencePriority::Interactive).await;
    assert!(
        elapsed < STALL,
        "the run waited for the overrunning inference: {elapsed:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(BUDGET_MS),
        "the run ended before its deadline: {elapsed:?}"
    );
    assert!(
        matches!(
            run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(None),
                frames_evaluated: 0,
                last_capture_stale: false,
                ..
            }
        ),
        "{run:?}"
    );
}

/// DRC2: the capture that would complete the consensus is never recorded when its inference
/// overruns the deadline: the run stays `Pending` and never becomes `Allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_overrunning_final_capture_never_allows() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    stall_inference(&parts, 3, STALL);
    let (run, elapsed) = consensus(&parts, &gate(), InferencePriority::Interactive).await;
    assert!(elapsed < STALL, "{elapsed:?}");
    assert!(
        matches!(
            run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(Some(FrameClass::Passing)),
                frames_evaluated: 2,
                consecutive_passing: 2,
                ..
            }
        ),
        "{run:?}"
    );
}

/// DRC3: the abandoned inference keeps the single slot until it really ends (never two at
/// once), then frees it, and its measured duration (one sample, clamped to
/// `MAX_INFERENCE_ESTIMATE_MS`, weight 1/4) still raises the latency estimate.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_abandoned_inference_keeps_its_slot_and_is_measured() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    stall_inference(&parts, 1, STALL);
    let gate = gate();
    let _ = consensus(&parts, &gate, InferencePriority::Interactive).await;
    assert_eq!(
        gate.available_permits(),
        0,
        "the slot was released while the inference still runs"
    );
    let permit = gate.acquire_within(STALL * 5).await;
    assert!(permit.is_some(), "the slot is never released");
    assert!(
        gate.estimate() >= Duration::from_millis(MAX_INFERENCE_ESTIMATE_MS / 4),
        "the overrun was not measured: {:?}",
        gate.estimate()
    );
}

/// DRC4: the presence scanner (`Background`) answers nobody, so it still waits for its
/// inference and keeps the result.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_background_run_still_waits_for_its_inference() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    stall_inference(&parts, 3, STALL);
    let (run, elapsed) = consensus(&parts, &gate(), InferencePriority::Background).await;
    assert!(elapsed >= STALL, "{elapsed:?}");
    assert!(
        matches!(
            run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::Allow,
                frames_evaluated: 3,
                ..
            }
        ),
        "{run:?}"
    );
}

/// Answer to one `Auth` through a real dispatcher with the production reason disclosure:
/// verdict, reason, and milliseconds between the request and the issued response.
async fn auth(parts: &PipelineParts, uid: u32) -> (Verdict, ReasonClass, u64) {
    auth_on_board(parts, uid, LockStateBoard::new()).await
}

/// [`auth`] publishing its scan on `board`.
async fn auth_on_board(
    parts: &PipelineParts,
    uid: u32,
    board: LockStateBoard,
) -> (Verdict, ReasonClass, u64) {
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(true);
    health.set_models_verified(true);
    let config = DispatcherConfig {
        max_concurrent_connections: 4,
        connection_timeout: Duration::from_secs(30),
        enforce_active_session: false,
        logind_sessions_dir: parts.temp.path().to_path_buf(),
    };
    let dispatcher = ConnectionDispatcher::with_pipeline(config, health, parts.components.clone())
        .with_lock_state_board(board);
    let sock_path = parts.temp.path().join("drc.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = dispatcher.handle_connection(stream).await;
        }
    });

    let start_ns = current_monotonic_nanos().unwrap();
    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [0x44; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: start_ns + (BUDGET_MS + RESPONSE_WRITE_MARGIN_MS) * MS_NS,
    };
    let mut client = UnixStream::connect(&sock_path).await.unwrap();
    client.write_all(&encode(&request).unwrap()).await.unwrap();
    let mut buf = Vec::new();
    client.read_to_end(&mut buf).await.unwrap();
    let response = decode::<Response>(&buf).unwrap();
    (
        response.verdict,
        response.reason_class,
        response.issued_monotonic_ns.saturating_sub(start_ns) / MS_NS,
    )
}

async fn auth_parts(uid: u32) -> PipelineParts {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(uid, Enrollment::LiveIdentity)];
    build_pipeline(options).await
}

fn assert_plain_denial_at_the_floor(what: &str, answer: (Verdict, ReasonClass, u64)) {
    let (verdict, reason, issued_ms) = answer;
    assert_eq!(
        (verdict, reason),
        (Verdict::Deny, ReasonClass::ScoreBelowThreshold),
        "{what}"
    );
    assert!(
        issued_ms >= BUDGET_MS && u128::from(issued_ms) < STALL.as_millis(),
        "{what}: issued {issued_ms} ms after the request"
    );
}

/// DRC5: through the dispatcher, an `Auth` whose completing inference overruns is a plain
/// non-match, issued at the release floor without waiting for that inference.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_dispatcher_answers_a_plain_denial_at_the_floor() {
    let uid = nix::unistd::getuid().as_raw();
    let parts = auth_parts(uid).await;
    stall_inference(&parts, 3, STALL);
    assert_plain_denial_at_the_floor("third capture", auth(&parts, uid).await);
}

/// DRC6: the answer never says that a capture was abandoned. The embedding runs only after the
/// presentation-attack check passed, so only a live face can overrun there: an owner, a
/// stranger and a spoof must get the same verdict and reason even when the very first capture
/// is the abandoned one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_abandoned_first_capture_answers_like_a_spoof() {
    let uid = nix::unistd::getuid().as_raw();

    let spoof = auth_parts(uid).await;
    spoof
        .pad
        .set_result(PadResult::spoof(0.05, AttackType::ScreenReplay));
    // A root peer receives the detailed reason of the veto (`ReasonDisclosure::RootOnly`).
    let (verdict, reason, _) = auth(&spoof, uid).await;
    let vetoed = if uid == 0 {
        ReasonClass::PadFailed
    } else {
        ReasonClass::ScoreBelowThreshold
    };
    assert_eq!((verdict, reason), (Verdict::Deny, vetoed), "spoof");

    for (what, stranger) in [("owner", false), ("stranger", true)] {
        let parts = auth_parts(uid).await;
        parts.other_identity.store(stranger, Ordering::SeqCst);
        stall_inference(&parts, 1, STALL);
        assert_plain_denial_at_the_floor(what, auth(&parts, uid).await);
    }
}

/// DRC7: captures without a face before the abandoned one do not show through either: the
/// reason is not `NoFace`, which a spoof seen at the same instant would not get.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_abandoned_capture_after_empty_ones_answers_like_a_spoof() {
    let uid = nix::unistd::getuid().as_raw();
    let parts = auth_parts(uid).await;
    let face = parts
        .detector
        .detect(&vec![0; 640 * 480 * 3], 640, 480)
        .unwrap();
    parts.detector.set_detections(Vec::new());
    stall_inference(&parts, 1, STALL);
    let detector = Arc::clone(&parts.detector);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(BUDGET_MS / 3)).await;
        detector.set_detections(face);
    });
    assert_plain_denial_at_the_floor("after empty captures", auth(&parts, uid).await);
    assert_eq!(parts.inferences(), 1, "the face was reached and stalled");
}

/// DRC8: the face-in-view bit of the lock screen (GitHub #840) does not tell them apart either:
/// a spoof veto sets it, so an abandoned capture sets it too, and `LockStateFace` still never
/// depends on the presentation-attack result.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_drc_abandoned_capture_sets_the_face_bit_like_a_spoof() {
    let uid = nix::unistd::getuid().as_raw();
    for (what, spoof) in [("spoof", true), ("live", false)] {
        let parts = auth_parts(uid).await;
        if spoof {
            parts
                .pad
                .set_result(PadResult::spoof(0.05, AttackType::ScreenReplay));
        }
        stall_inference(&parts, 1, STALL);
        let board = LockStateBoard::new();
        let (verdict, ..) = auth_on_board(&parts, uid, board.clone()).await;
        assert_eq!(verdict, Verdict::Deny, "{what}");
        assert!(
            board.face_in_view(uid, current_monotonic_nanos().unwrap()),
            "{what}: face-in-view bit"
        );
    }
}
