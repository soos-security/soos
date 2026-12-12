//! Contract tests of GitHub #532 (security review finding G203-01): a face consensus run
//! that a system suspend interrupts never finishes as `Allow` after resume.
//!
//! `CLOCK_MONOTONIC` and the `Instant` outer bound do not count time spent in suspend, so
//! before this fix a run frozen after two passing captures kept its budget after resume and
//! could record its third, final pass on a pre-suspend image (an inference that was in
//! flight at freeze time, or a stale driver buffer published after thaw). The run now records
//! `CLOCK_BOOTTIME` and `CLOCK_MONOTONIC` when it starts and, at the top of every iteration
//! and after every inference returns (before the capture is recorded), finalizes as `Pending`
//! when the boot clock ran ahead of the monotonic clock by more than
//! `MAX_SUSPEND_GAP_NS` (matrix CSG1–CSG8).
//!
//! A suspend is simulated by advancing an injected boot clock (real `CLOCK_BOOTTIME` plus an
//! offset) from the extractor hook, i.e. while an inference is running, with the monotonic
//! clock left untouched.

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

use common::{
    build_pipeline, build_worker, fast_presence_config, locked_session, Enrollment,
    PipelineOptions, PipelineParts, StaticAccountGuard, MS_NS,
};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::consensus::{
    run_face_consensus, suspend_gap_exceeded, ConsensusContext, ConsensusRun, MAX_SUSPEND_GAP_NS,
};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::pipeline::{current_boot_nanos, current_monotonic_nanos, DECISION_BUDGET_MS};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_daemon::DaemonError;
use soos_policy::{ConsensusDecision, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, Response, Verdict, CURRENT_VERSION};

/// A simulated suspend: far above the tolerance (10 s of boot time, no monotonic time).
const SUSPEND_NS: u64 = 10_000 * MS_NS;

/// `$clock` reads the real `CLOCK_BOOTTIME` plus the offset `$offset` (one pair per test:
/// the clocks are plain `fn` pointers and the test binary runs tests in parallel).
macro_rules! boot_clock {
    ($offset:ident, $clock:ident) => {
        static $offset: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        fn $clock() -> Result<u64, DaemonError> {
            current_boot_nanos()
                .map(|now| now.saturating_add($offset.load(std::sync::atomic::Ordering::SeqCst)))
        }
    };
}

fn boot_clock_failure() -> Result<u64, DaemonError> {
    Err(DaemonError::Clock("injected boot clock failure".into()))
}

fn describe(run: &ConsensusRun) -> String {
    match run {
        ConsensusRun::Decided {
            decision,
            frames_evaluated,
            consecutive_passing,
            ..
        } => format!(
            "Decided({decision:?}, frames {frames_evaluated}, consecutive {consecutive_passing})"
        ),
        ConsensusRun::Aborted {
            verdict, reason, ..
        } => format!("Aborted({verdict:?}, {reason:?})"),
        ConsensusRun::Preempted => "Preempted".to_string(),
    }
}

fn scan_deadline() -> RequestDeadline {
    RequestDeadline::compute(
        current_monotonic_nanos().unwrap(),
        0,
        Instant::now(),
        Duration::from_millis(DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS),
    )
}

const BOTH: [InferencePriority; 2] = [
    InferencePriority::Interactive,
    InferencePriority::Background,
];

async fn consensus(
    parts: &PipelineParts,
    priority: InferencePriority,
    boot_clock: fn() -> Result<u64, DaemonError>,
) -> ConsensusRun {
    let gate = InferenceGate::new(1, Duration::from_millis(80));
    let ctx = ConsensusContext {
        camera: &parts.components.camera,
        vision: &parts.components.vision,
        inference: &gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock,
        priority,
        uid: 1000,
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    run_face_consensus(&ctx, &parts.frame_embedding, scan_deadline()).await
}

/// Advances `offset` by [`SUSPEND_NS`] inside the `nth` inference (1-based): the suspend
/// lands while that inference is in flight.
fn suspend_during_inference(
    parts: &PipelineParts,
    nth: usize,
    offset: &'static std::sync::atomic::AtomicU64,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    parts.set_extractor_hook(move || {
        if calls.fetch_add(1, Ordering::SeqCst) + 1 == nth {
            offset.fetch_add(SUSPEND_NS, Ordering::SeqCst);
        }
    });
}

// ---------------------------------------------------------------------------------------
// CSG1: the gap rule
// ---------------------------------------------------------------------------------------

/// CSG1: the tolerance is 50 ms.
#[test]
fn test_csg_tolerance_is_fifty_milliseconds() {
    assert_eq!(MAX_SUSPEND_GAP_NS, 50 * MS_NS);
}

/// CSG1: only an excess of boot time over monotonic time strictly above the tolerance is a
/// suspend; equal clocks, the tolerance itself and a monotonic clock ahead are not.
#[test]
fn test_csg_gap_rule_boundaries() {
    let (mono0, boot0) = (5_000 * MS_NS, 9_000 * MS_NS);
    assert!(
        !suspend_gap_exceeded(mono0, boot0, mono0, boot0),
        "no time passed"
    );
    assert!(
        !suspend_gap_exceeded(mono0, boot0, mono0 + 700 * MS_NS, boot0 + 700 * MS_NS),
        "both clocks advanced together"
    );
    assert!(
        !suspend_gap_exceeded(
            mono0,
            boot0,
            mono0 + 5 * MS_NS,
            boot0 + 5 * MS_NS + MAX_SUSPEND_GAP_NS
        ),
        "a gap equal to the tolerance is tolerated"
    );
    assert!(
        suspend_gap_exceeded(
            mono0,
            boot0,
            mono0 + 5 * MS_NS,
            boot0 + 5 * MS_NS + MAX_SUSPEND_GAP_NS + 1
        ),
        "a gap above the tolerance is a suspend"
    );
    assert!(
        suspend_gap_exceeded(mono0, boot0, mono0 + 5 * MS_NS, boot0 + SUSPEND_NS),
        "the issue's regression case: boot +10 s, monotonic +5 ms"
    );
    assert!(
        !suspend_gap_exceeded(mono0, boot0, mono0 + 900 * MS_NS, boot0 + 100 * MS_NS),
        "a monotonic clock ahead of the boot clock is never a suspend"
    );
}

/// CSG1: a boot clock that went backwards is treated as a suspend (fail closed).
#[test]
fn test_csg_boot_clock_backwards_fails_closed() {
    assert!(suspend_gap_exceeded(
        5_000 * MS_NS,
        9_000 * MS_NS,
        5_010 * MS_NS,
        8_000 * MS_NS
    ));
}

// ---------------------------------------------------------------------------------------
// CSG2–CSG5: run_face_consensus
// ---------------------------------------------------------------------------------------

/// CSG2: a suspend while the third (final) inference is in flight never yields `Allow`: the
/// run finalizes as `Pending` without recording that capture, for both callers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_suspend_during_final_inference_never_allows() {
    boot_clock!(OFFSET, clock);
    for priority in BOTH {
        OFFSET.store(0, Ordering::SeqCst);
        let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
        suspend_during_inference(&parts, 3, &OFFSET);
        let run = consensus(&parts, priority, clock).await;
        match &run {
            ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(_),
                frames_evaluated,
                consecutive_passing,
                ..
            } => {
                assert_eq!(
                    *frames_evaluated, 2,
                    "{priority:?}: the post-suspend capture is never recorded"
                );
                assert!(*consecutive_passing < 3, "{priority:?}");
            }
            other => panic!("{priority:?}: expected Pending, got {}", describe(other)),
        }
        assert_eq!(
            parts.inferences(),
            3,
            "{priority:?}: no inference after the gap"
        );
    }
}

/// CSG3: a suspend during an earlier inference ends the run at once (`Pending`, no further
/// capture is evaluated), for both callers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_suspend_during_second_inference_finalizes_pending() {
    boot_clock!(OFFSET, clock);
    for priority in BOTH {
        OFFSET.store(0, Ordering::SeqCst);
        let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
        suspend_during_inference(&parts, 2, &OFFSET);
        let run = consensus(&parts, priority, clock).await;
        assert!(
            matches!(
                run,
                ConsensusRun::Decided {
                    decision: ConsensusDecision::Pending(_),
                    frames_evaluated: 1,
                    ..
                }
            ),
            "{priority:?}: expected Pending after 1 recorded capture, got {}",
            describe(&run)
        );
        assert_eq!(
            parts.inferences(),
            2,
            "{priority:?}: no inference after the gap"
        );
    }
}

/// CSG4: an injected boot clock without any suspend still allows after exactly `k = 3`
/// passing captures (no false positive), for both callers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_steady_boot_clock_still_allows() {
    boot_clock!(OFFSET, clock);
    for priority in BOTH {
        let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
        let run = consensus(&parts, priority, clock).await;
        assert!(
            matches!(
                run,
                ConsensusRun::Decided {
                    decision: ConsensusDecision::Allow,
                    frames_evaluated: 3,
                    consecutive_passing: 3,
                    ..
                }
            ),
            "{priority:?}: expected Allow, got {}",
            describe(&run)
        );
    }
}

/// CSG5: a boot clock that cannot be read aborts the run (`Unavailable` / `InternalError`,
/// error reported) before any inference.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_boot_clock_failure_aborts_before_any_inference() {
    for priority in BOTH {
        let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
        let run = consensus(&parts, priority, boot_clock_failure).await;
        match &run {
            ConsensusRun::Aborted {
                verdict,
                reason,
                completion_error,
            } => {
                assert_eq!(*verdict, Verdict::Unavailable, "{priority:?}");
                assert_eq!(
                    *reason,
                    soos_protocol::types::ReasonClass::InternalError,
                    "{priority:?}"
                );
                assert!(
                    completion_error.is_some(),
                    "{priority:?}: the clock error is reported"
                );
            }
            other => panic!("{priority:?}: expected Aborted, got {}", describe(other)),
        }
        assert_eq!(parts.inferences(), 0, "{priority:?}");
    }
}

// ---------------------------------------------------------------------------------------
// CSG8: clock read order
// ---------------------------------------------------------------------------------------

/// Simulated preemption of the worker thread for [`PREEMPTION_NS`] (above the tolerance).
const PREEMPTION_NS: u64 = MAX_SUSPEND_GAP_NS + 5 * MS_NS;
/// Time the simulated preemption added to both clocks (no suspend: they move together).
static PREEMPTED_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Whether the last clock read was a monotonic read.
static LAST_READ_MONO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Boot clock reads so far, and whether the one-shot preemption already happened.
static BOOT_READS: AtomicUsize = AtomicUsize::new(0);
static PREEMPTION_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The camera's view of the preempted monotonic clock (frames are restamped with it; it
/// records no read).
fn preempted_frame_clock() -> Result<u64, DaemonError> {
    current_monotonic_nanos().map(|now| now.saturating_add(PREEMPTED_NS.load(Ordering::SeqCst)))
}

fn preempted_mono_clock() -> Result<u64, DaemonError> {
    let now = current_monotonic_nanos()?.saturating_add(PREEMPTED_NS.load(Ordering::SeqCst));
    LAST_READ_MONO.store(true, Ordering::SeqCst);
    Ok(now)
}

/// The thread is preempted once, right before the first boot clock read after the start pair
/// that directly follows a monotonic read; the delay then shows on both clocks.
fn preempted_boot_clock() -> Result<u64, DaemonError> {
    let after_mono = LAST_READ_MONO.swap(false, Ordering::SeqCst);
    let nth = BOOT_READS.fetch_add(1, Ordering::SeqCst) + 1;
    if after_mono && nth > 1 && !PREEMPTION_DONE.swap(true, Ordering::SeqCst) {
        PREEMPTED_NS.fetch_add(PREEMPTION_NS, Ordering::SeqCst);
    }
    current_boot_nanos().map(|now| now.saturating_add(PREEMPTED_NS.load(Ordering::SeqCst)))
}

/// CSG8: a worker thread preempted (longer than the tolerance) between two clock reads of
/// the suspend check is not taken for a suspend: the check reads the boot clock before the
/// monotonic clock, so the delay counts as monotonic time. Without a suspend the run still
/// allows, for both callers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_preemption_between_clock_reads_is_not_a_suspend() {
    for priority in BOTH {
        PREEMPTED_NS.store(0, Ordering::SeqCst);
        LAST_READ_MONO.store(false, Ordering::SeqCst);
        BOOT_READS.store(0, Ordering::SeqCst);
        PREEMPTION_DONE.store(false, Ordering::SeqCst);
        let parts = build_pipeline(PipelineOptions::new(preempted_frame_clock)).await;
        let gate = InferenceGate::new(1, Duration::from_millis(80));
        let ctx = ConsensusContext {
            camera: &parts.components.camera,
            vision: &parts.components.vision,
            inference: &gate,
            thresholds: ThresholdConfig::default(),
            clock: preempted_mono_clock,
            boot_clock: preempted_boot_clock,
            priority,
            uid: 1000,
            min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
        };
        let run = run_face_consensus(&ctx, &parts.frame_embedding, scan_deadline()).await;
        assert!(
            PREEMPTION_DONE.load(Ordering::SeqCst),
            "{priority:?}: the preemption was simulated"
        );
        assert!(
            matches!(
                run,
                ConsensusRun::Decided {
                    decision: ConsensusDecision::Allow,
                    frames_evaluated: 3,
                    consecutive_passing: 3,
                    ..
                }
            ),
            "{priority:?}: expected Allow, got {}",
            describe(&run)
        );
    }
}

// ---------------------------------------------------------------------------------------
// CSG6: PAM `Auth` through the dispatcher
// ---------------------------------------------------------------------------------------

async fn auth_roundtrip(
    parts: &PipelineParts,
    uid: u32,
    boot_clock: fn() -> Result<u64, DaemonError>,
) -> Response {
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(true);
    health.set_models_verified(true);
    let config = DispatcherConfig {
        max_concurrent_connections: 4,
        connection_timeout: Duration::from_secs(5),
        enforce_active_session: false,
        logind_sessions_dir: std::path::PathBuf::from("/run/systemd/sessions"),
    };
    let dispatcher = Arc::new(
        ConnectionDispatcher::with_pipeline(config, health, parts.components.clone())
            .with_boot_clock_fn(boot_clock),
    );
    let sock_path = parts.temp.path().join("csg.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = dispatcher.handle_connection(stream).await;
        }
    });

    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [0x53; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut client = UnixStream::connect(&sock_path).await.unwrap();
    client.write_all(&encode(&request).unwrap()).await.unwrap();
    client.flush().await.unwrap();
    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.unwrap();
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.unwrap();
    decode::<Response>(&buf).unwrap()
}

async fn auth_parts(uid: u32) -> PipelineParts {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(uid, Enrollment::LiveIdentity)];
    build_pipeline(options).await
}

/// CSG6: a PAM `Auth` whose final inference straddles a suspend is never `Allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_dispatcher_auth_suspend_during_final_inference_never_allows() {
    boot_clock!(OFFSET, clock);
    let uid = nix::unistd::getuid().as_raw();
    let parts = auth_parts(uid).await;
    suspend_during_inference(&parts, 3, &OFFSET);
    let response = auth_roundtrip(&parts, uid, clock).await;
    assert_ne!(
        response.verdict,
        Verdict::Allow,
        "reason={:?}",
        response.reason_class
    );
    assert_eq!(parts.inferences(), 3, "no inference after the gap");
}

/// CSG6: the same `Auth` with a steady injected boot clock is allowed (the dispatcher really
/// reads the injected boot clock, and the guard has no false positive).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_dispatcher_auth_steady_boot_clock_allows() {
    boot_clock!(OFFSET, clock);
    let uid = nix::unistd::getuid().as_raw();
    let parts = auth_parts(uid).await;
    let response = auth_roundtrip(&parts, uid, clock).await;
    assert_eq!(
        response.verdict,
        Verdict::Allow,
        "reason={:?}",
        response.reason_class
    );
}

/// CSG6: the dispatcher's boot clock is consulted: a failing one refuses face `Auth`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_dispatcher_auth_boot_clock_failure_never_allows() {
    let uid = nix::unistd::getuid().as_raw();
    let parts = auth_parts(uid).await;
    let response = auth_roundtrip(&parts, uid, boot_clock_failure).await;
    assert_ne!(response.verdict, Verdict::Allow);
    assert_eq!(parts.inferences(), 0);
}

// ---------------------------------------------------------------------------------------
// CSG7: presence auto-unlock
// ---------------------------------------------------------------------------------------

/// CSG7: a presence scan whose final inference straddles a suspend never unlocks
/// (`NoMatch`, no `UnlockSession` call).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_csg_presence_suspend_during_final_inference_never_unlocks() {
    test_clock!(MONO_OFFSET, mono_clock);
    boot_clock!(OFFSET, clock);
    let fx = build_worker(
        PipelineOptions::new(mono_clock),
        fast_presence_config(),
        StaticAccountGuard(AccountState::Usable),
    )
    .await;
    let mut fx = common::WorkerFixture {
        worker: fx.worker.with_boot_clock_fn(clock),
        ..fx
    };
    fx.logind
        .set_sessions(vec![locked_session("2", 1000, "alice")]);
    suspend_during_inference(&fx.parts, 3, &OFFSET);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    MONO_OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Scanned(ScanOutcome::NoMatch)
    );
    assert_eq!(fx.logind.unlock_calls(), 0);
}
