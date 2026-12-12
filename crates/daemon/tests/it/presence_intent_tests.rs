//! Contract tests of GitHub #680 for the double-blink presence intent gesture (matrix DBI19 to
//! DBI21): the `[presence] presence_intent` key of `daemon.toml`, the presence worker with the
//! mock eye-state backend over the mock camera (a double blink by the same owner unlocks; an
//! identity change, a missing face, a PAD failure, a single blink, a timeout, a non-finite eye
//! value, a model failure or a missing model never unlock), the `"none"` regression, the
//! lock-screen prompt and the reveal floor of an intent scan.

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

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{
    build_worker, fast_presence_config, locked_session, sid, PipelineOptions, ScriptedAccountGuard,
    MS_NS,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::intent_burst::INTENT_BURST_BUDGET_MS;
use soos_daemon::lock_state::{
    LockStateBoard, ScanEnd, MAX_SCANNING_MS, NOT_RECOGNIZED_REVEAL_FLOOR_MS,
};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_inference_ort::{
    AttackType, EyeOpenness, EyeStateEstimator, MockEyeStateEstimator, PadResult,
};
use soos_intent::{IntentGesture, PresenceIntent, INTENT_WINDOW_MS};
use soos_protocol::types::{LockWidgetState, ReasonClass};

const UID: u32 = 1000;

const OPEN: EyeOpenness = EyeOpenness {
    left: 0.9,
    right: 0.9,
};
const CLOSED: EyeOpenness = EyeOpenness {
    left: 0.05,
    right: 0.05,
};

/// Consensus captures of an allowed scan (k = 3); the burst starts after them.
const CONSENSUS_CAPTURES: usize = 3;

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn accepted(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml)
        .unwrap_or_else(|e| panic!("`{toml}` must be accepted, got {e:?}"))
}

fn refused(toml: &str, key: &str, value_text: Option<&str>) {
    match DaemonConfig::from_toml_str(toml) {
        Err(DaemonError::Config(msg)) => {
            assert!(
                msg.contains(key),
                "error for `{toml}` must name `{key}`: {msg}"
            );
            if let Some(value) = value_text {
                assert!(
                    !msg.contains(value),
                    "error for `{toml}` must never echo the value: {msg}"
                );
            }
        }
        Err(other) => panic!("`{toml}` must yield DaemonError::Config, got {other:?}"),
        Ok(_) => panic!("`{toml}` must be refused, but was accepted"),
    }
}

/// Open, closed, open, closed, open: two closure onsets 400 ms apart (inside 150..600 ms),
/// timed from the first eye-state call, i.e. the first frame of the burst.
fn double_blink() -> Arc<MockEyeStateEstimator> {
    Arc::new(MockEyeStateEstimator::new_timeline(vec![
        (400, OPEN),
        (200, CLOSED),
        (200, OPEN),
        (200, CLOSED),
        (1, OPEN),
    ]))
}

/// One natural blink, then open eyes.
fn single_blink() -> Arc<MockEyeStateEstimator> {
    Arc::new(MockEyeStateEstimator::new_timeline(vec![
        (400, OPEN),
        (200, CLOSED),
        (1, OPEN),
    ]))
}

fn constant(value: EyeOpenness) -> Arc<MockEyeStateEstimator> {
    Arc::new(MockEyeStateEstimator::new_constant(value))
}

struct IntentFixture {
    fx: common::WorkerFixture<ScriptedAccountGuard>,
    /// Lock-screen states read by the extractor hook during the scan.
    seen: Arc<Mutex<Vec<LockWidgetState>>>,
}

/// Runs with the 1-based count of the embedding extraction in progress.
type OnExtraction = Box<dyn Fn(usize) + Send + Sync>;

fn nothing(_: &common::PipelineParts) -> OnExtraction {
    Box::new(|_| {})
}

/// A presence worker with `gesture` and `eye_state`; the extractor hook records the lock-screen
/// state of the owner at every capture and runs the hook `on_extraction` builds from the
/// pipeline parts.
async fn intent_worker(
    clock: fn() -> Result<u64, DaemonError>,
    gesture: Option<IntentGesture>,
    eye_state: Option<Arc<MockEyeStateEstimator>>,
    on_extraction: impl FnOnce(&common::PipelineParts) -> OnExtraction,
) -> IntentFixture {
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    let board = LockStateBoard::new();
    let backend = eye_state.map(|eye| eye as Arc<dyn EyeStateEstimator>);
    fx.worker = fx
        .worker
        .with_lock_state_board(board.clone())
        .with_intent(gesture, backend);
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let count = Arc::new(AtomicUsize::new(0));
    let on_extraction = on_extraction(&fx.parts);
    {
        let seen = Arc::clone(&seen);
        let board = board.clone();
        fx.parts.set_extractor_hook(move || {
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            if let Ok(now) = clock() {
                seen.lock().unwrap().push(board.view(UID, now).state);
            }
            on_extraction(n);
        });
    }
    IntentFixture { fx, seen }
}

async fn tick_past_grace(
    fx: &mut common::WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
) -> PresenceTick {
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    offset.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    fx.worker.tick().await
}

fn unlocked() -> PresenceTick {
    PresenceTick::Scanned(ScanOutcome::Unlocked {
        session: sid("2"),
        uid: UID,
    })
}

// ---------------------------------------------------------------------------------------
// DBI19 — configuration
// ---------------------------------------------------------------------------------------

/// DBI19: without the key, and with `"none"`, there is no gesture (the default, opt-in).
#[test]
fn test_dbi19_presence_intent_defaults_to_none() {
    assert_eq!(accepted("").presence_intent, PresenceIntent::None);
    assert_eq!(
        DaemonConfig::default().presence_intent,
        PresenceIntent::None
    );
    let config = accepted("[presence]\npresence_intent = \"none\"\n");
    assert_eq!(config.presence_intent, PresenceIntent::None);
    assert_eq!(config.presence_intent.gesture(), None);
}

/// DBI19: `"double_blink"` is the only gesture offered, and a known key.
#[test]
fn test_dbi19_presence_intent_double_blink_is_accepted() {
    let config = accepted("[presence]\npresence_intent = \"double_blink\"\n");
    assert_eq!(config.presence_intent, PresenceIntent::DoubleBlink);
    assert_eq!(
        config.presence_intent.gesture(),
        Some(IntentGesture::DoubleBlink)
    );
    assert!(
        !config
            .warnings
            .iter()
            .any(|w| w.contains("presence_intent")),
        "presence_intent is a known key: {:?}",
        config.warnings
    );
}

/// DBI19: `"long_close"` (not offered, owner decision 2026-12-12), other spellings and unknown
/// values are refused, naming the key and never echoing the value.
#[test]
fn test_dbi19_unknown_presence_intent_values_are_refused() {
    for value in [
        "long_close",
        "Double_Blink",
        "DOUBLE_BLINK",
        " double_blink",
        "wink",
        "s3cr3t-gesture",
        "",
    ] {
        let value_text = (value.len() > 3).then_some(value);
        refused(
            &format!("[presence]\npresence_intent = \"{value}\"\n"),
            "presence_intent",
            value_text,
        );
    }
    refused("[presence]\npresence_intent = true\n", "", None);
    refused("[presence]\npresence_intent = 2\n", "", None);
}

// ---------------------------------------------------------------------------------------
// DBI20 — presence worker with the mock eye-state backend
// ---------------------------------------------------------------------------------------

/// DBI20: a double blink by the same matched owner unlocks; the locked screen read "Blink twice
/// to unlock" on every capture of the scan, never "Scanning".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_double_blink_by_the_same_owner_unlocks() {
    test_clock!(OFFSET, clock);
    let eye = double_blink();
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(Arc::clone(&eye)),
        nothing,
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, unlocked());
    assert_eq!(ix.fx.logind.unlock_calls(), 1);
    assert!(eye.calls() >= 5, "the burst read the eyes on every frame");
    assert!(
        ix.fx.parts.inferences() > CONSENSUS_CAPTURES,
        "the burst evaluated frames after the consensus"
    );
    let seen = ix.seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(
        seen.iter()
            .all(|state| *state == LockWidgetState::AwaitingIntent),
        "the prompt shows from the scan start: {seen:?}"
    );
}

/// DBI20: the owner's face replaced by another identity in the middle of the gesture never
/// unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_identity_change_mid_burst_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(double_blink()),
        |parts| {
            let other = Arc::clone(&parts.other_identity);
            Box::new(move |n| {
                if n == CONSENSUS_CAPTURES + 2 {
                    other.store(true, Ordering::SeqCst);
                }
            })
        },
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
}

/// DBI20: the face leaving the frame in the middle of the gesture never unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_missing_face_mid_burst_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(double_blink()),
        |parts| {
            let detector = Arc::clone(&parts.detector);
            Box::new(move |n| {
                if n == CONSENSUS_CAPTURES + 2 {
                    detector.set_detections(Vec::new());
                }
            })
        },
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
}

/// DBI20: a presentation attack in the middle of the gesture is a veto (same back-off and cap
/// as a consensus veto) and never unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_pad_failure_mid_burst_is_a_veto() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(double_blink()),
        |parts| {
            let pad = Arc::clone(&parts.pad);
            Box::new(move |n| {
                if n == CONSENSUS_CAPTURES + 2 {
                    pad.set_result(PadResult::spoof(0.05, AttackType::PrintPhoto));
                }
            })
        },
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::SpoofVetoed));
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
}

/// DBI20: one natural blink never unlocks; the burst expires.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_single_blink_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(single_blink()),
        nothing,
    )
    .await;
    let started = Instant::now();
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
    assert!(
        started.elapsed() >= Duration::from_millis(INTENT_WINDOW_MS),
        "the burst ran its window before expiring"
    );
}

/// DBI20: eyes open for the whole burst (no gesture) time out and never unlock; the burst is
/// bounded by its budget.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_timeout_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(constant(OPEN)),
        nothing,
    )
    .await;
    assert_eq!(
        ix.fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    let started = Instant::now();
    let tick = ix.fx.worker.tick().await;
    let elapsed = started.elapsed();
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
    assert!(
        elapsed < Duration::from_millis(NOT_RECOGNIZED_REVEAL_FLOOR_MS + INTENT_BURST_BUDGET_MS),
        "the scan is bounded: {elapsed:?}"
    );
}

/// DBI20: a non-finite eye value never unlocks (fail closed, never "no intent required").
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_non_finite_eye_value_never_unlocks() {
    for value in [
        EyeOpenness {
            left: f32::NAN,
            right: 0.9,
        },
        EyeOpenness {
            left: 0.9,
            right: f32::INFINITY,
        },
        EyeOpenness {
            left: -0.5,
            right: 0.9,
        },
    ] {
        test_clock!(OFFSET, clock);
        let mut ix = intent_worker(
            clock,
            Some(IntentGesture::DoubleBlink),
            Some(constant(value)),
            nothing,
        )
        .await;
        let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
        assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
        assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
    }
}

/// DBI20: an eye-state model failure aborts the scan without an unlock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_eye_model_failure_never_unlocks() {
    test_clock!(OFFSET, clock);
    let eye = double_blink();
    eye.set_fail_next(true);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(Arc::clone(&eye)),
        nothing,
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Aborted(ReasonClass::ModelUnavailable))
    );
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
}

/// DBI20: the gesture configured without an eye-state model (the shipped state until the model
/// lands) never unlocks and never wakes the camera.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_gesture_without_a_model_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(clock, Some(IntentGesture::DoubleBlink), None, nothing).await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Aborted(ReasonClass::ModelUnavailable))
    );
    assert_eq!(ix.fx.logind.unlock_calls(), 0, "never an unlock");
    assert_eq!(ix.fx.parts.inferences(), 0, "no capture evaluated");
}

/// DBI20 regression: with `presence_intent = "none"` the presence path is unchanged: the owner
/// unlocks after the consensus alone, the eye-state backend is never called and the locked
/// screen reads "Scanning".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi20_none_leaves_presence_unchanged() {
    test_clock!(OFFSET, clock);
    let eye = constant(CLOSED);
    let config = accepted("[presence]\npresence_intent = \"none\"\n");
    let mut ix = intent_worker(
        clock,
        config.presence_intent.gesture(),
        Some(Arc::clone(&eye)),
        nothing,
    )
    .await;
    let tick = tick_past_grace(&mut ix.fx, &OFFSET).await;
    assert_eq!(tick, unlocked());
    assert_eq!(ix.fx.logind.unlock_calls(), 1);
    assert_eq!(eye.calls(), 0, "no burst without a gesture");
    assert_eq!(
        ix.fx.parts.inferences(),
        CONSENSUS_CAPTURES,
        "the unchanged consensus"
    );
    let seen = ix.seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(
        seen.iter().all(|state| *state == LockWidgetState::Scanning),
        "{seen:?}"
    );
}

// ---------------------------------------------------------------------------------------
// DBI21 — lock-screen prompt, reveal floor and hold of an intent scan
// ---------------------------------------------------------------------------------------

/// DBI21: an intent scan reads `AwaitingIntent` until its end is revealed, no earlier than the
/// regular floor plus the burst budget; a recognized end reads `Idle`; a scan running past
/// `MAX_SCANNING_MS` reads `Idle`.
#[test]
fn test_dbi21_board_intent_scan_reads_the_prompt() {
    const START: u64 = 1_000 * MS_NS;
    let board = LockStateBoard::new();
    let guard = board.begin_intent_scan(UID, START, INTENT_BURST_BUDGET_MS);
    assert_eq!(
        board.view(UID, START).state,
        LockWidgetState::AwaitingIntent
    );
    guard.finish(ScanEnd::NotRecognized, Some(START + 10 * MS_NS));
    let reveal = START + (NOT_RECOGNIZED_REVEAL_FLOOR_MS + INTENT_BURST_BUDGET_MS) * MS_NS;
    assert_eq!(
        board.view(UID, reveal - 1).state,
        LockWidgetState::AwaitingIntent,
        "an early end stays hidden behind the prompt"
    );
    assert_eq!(
        board.view(UID, reveal).state,
        LockWidgetState::NotRecognized
    );

    let board = LockStateBoard::new();
    let guard = board.begin_intent_scan(UID, START, INTENT_BURST_BUDGET_MS);
    guard.finish(ScanEnd::Recognized, Some(START + 10 * MS_NS));
    assert_eq!(board.view(UID, reveal).state, LockWidgetState::Idle);

    let board = LockStateBoard::new();
    let _running = board.begin_intent_scan(UID, START, INTENT_BURST_BUDGET_MS);
    assert_eq!(
        board.view(UID, START + MAX_SCANNING_MS * MS_NS + 1).state,
        LockWidgetState::Idle
    );
    // The longest intent scan fits under MAX_SCANNING_MS.
    const {
        assert!(NOT_RECOGNIZED_REVEAL_FLOOR_MS + INTENT_BURST_BUDGET_MS < MAX_SCANNING_MS);
    }
    assert_eq!(INTENT_BURST_BUDGET_MS, INTENT_WINDOW_MS + 90);
}

/// DBI21: after an intent scan that did not unlock, the worker holds the next scan until the
/// scan start plus the reveal floor plus the burst budget, never longer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dbi21_worker_hold_covers_the_burst() {
    test_clock!(OFFSET, clock);
    let mut ix = intent_worker(
        clock,
        Some(IntentGesture::DoubleBlink),
        Some(constant(EyeOpenness {
            left: f32::NAN,
            right: f32::NAN,
        })),
        nothing,
    )
    .await;
    assert_eq!(
        ix.fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    let before_scan = Instant::now();
    let tick = ix.fx.worker.tick().await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::IntentNotConfirmed));
    let hold = ix.fx.worker.post_scan_hold(&tick);
    let elapsed = before_scan.elapsed();
    let floor = Duration::from_millis(NOT_RECOGNIZED_REVEAL_FLOOR_MS + INTENT_BURST_BUDGET_MS);
    assert!(hold <= floor, "{hold:?}");
    assert!(
        hold + elapsed + Duration::from_millis(5) >= floor,
        "the next scan starts no earlier than floor + burst after this one: hold {hold:?}, \
         scan {elapsed:?}"
    );
}
