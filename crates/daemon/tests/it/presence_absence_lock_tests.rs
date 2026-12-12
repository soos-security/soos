//! Contract tests of GitHub #811, the maximum security mode (matrix ABL2–ABL6): the
//! `[presence] absence_lock*` keys of `daemon.toml`, and the presence worker's absence watch
//! over the mock camera and `MockPresenceLogind`: off is unchanged with zero camera wakes; an
//! absence longer than the delay locks exactly once; a short miss does not; a camera error, a
//! foreign face alone, a PAD failure and a closed lid lock after the delay; the owner coming
//! back re-arms; the lock goes only to sessions still unlocked and is never retried; the mode
//! never calls `UnlockSession` and records no attempt.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::{
    build_worker, fast_presence_config, session, sid, PipelineOptions, ScriptedAccountGuard,
    WorkerFixture, MS_NS,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::presence::absence_lock::{AbsenceLockConfig, AbsenceLockMode, MissCause};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::logind::PresenceLogindError;
use soos_daemon::presence::worker::{AbsenceOutcome, PresenceTick, SkipReason};
use soos_daemon::presence::PRESENCE_DISABLE_FLAG;
use soos_inference_ort::{AttackType, PadResult};

const UID: u32 = 1000;
const DELAY_S: u64 = 8;

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

fn on() -> AbsenceLockConfig {
    AbsenceLockConfig {
        mode: AbsenceLockMode::On,
        delay_s: DELAY_S,
    }
}

/// A worker over one bound, **unlocked** session "2" of UID 1000 ("alice"), enrolled with the
/// mock-frame identity; `config` is applied with `with_absence_lock` when given.
async fn watcher(
    clock: fn() -> Result<u64, DaemonError>,
    config: Option<AbsenceLockConfig>,
) -> WorkerFixture<ScriptedAccountGuard> {
    let fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    let WorkerFixture {
        worker,
        logind,
        display,
        gate,
        switch_dir,
        parts,
    } = fx;
    let worker = match config {
        Some(config) => worker.with_absence_lock(config),
        None => worker,
    };
    logind.set_sessions(vec![session("2", UID, "alice", false)]);
    WorkerFixture {
        worker,
        logind,
        display,
        gate,
        switch_dir,
        parts,
    }
}

fn watched(outcome: AbsenceOutcome) -> PresenceTick {
    PresenceTick::Watched(outcome)
}

fn locked(cause: MissCause) -> PresenceTick {
    watched(AbsenceOutcome::Locked { cause, sessions: 1 })
}

/// The owner is seen once, then the scene changes through `absent`; ticks `ticks` times, the
/// clock shifted by `step_ms` before each. Returns the ticks after the sighting.
async fn seen_then_absent(
    fx: &mut WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
    absent: impl FnOnce(&WorkerFixture<ScriptedAccountGuard>),
    ticks: usize,
    step_ms: u64,
) -> Vec<PresenceTick> {
    assert_eq!(
        fx.worker.tick().await,
        watched(AbsenceOutcome::Seen),
        "the owner in front of the camera is seen"
    );
    absent(fx);
    let mut out = Vec::new();
    for _ in 0..ticks {
        advance(offset, step_ms);
        out.push(fx.worker.tick().await);
    }
    out
}

fn count_locks(ticks: &[PresenceTick]) -> usize {
    ticks
        .iter()
        .filter(|t| matches!(t, PresenceTick::Watched(AbsenceOutcome::Locked { .. })))
        .count()
}

/// The mode never unlocks and never spends an authentication attempt.
fn assert_never_unlocks(fx: &WorkerFixture<ScriptedAccountGuard>, label: &str) {
    assert_eq!(fx.logind.unlock_calls(), 0, "{label}: never UnlockSession");
    assert_eq!(fx.parts.tracked_uids(), 0, "{label}: no attempt recorded");
}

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
                assert!(!msg.contains(value), "error must not echo the value: {msg}");
            }
        }
        other => panic!("`{toml}` must be refused, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------
// ABL2 — configuration
// ---------------------------------------------------------------------------------------

#[test]
fn test_abl2_absence_lock_is_off_by_default() {
    let config = accepted("");
    assert_eq!(config.presence_absence_lock, AbsenceLockConfig::default());
    assert_eq!(config.presence_absence_lock.mode, AbsenceLockMode::Off);
    assert_eq!(config.presence_absence_lock.delay_s, 8);
    assert_eq!(
        DaemonConfig::default().presence_absence_lock,
        AbsenceLockConfig::default()
    );
    assert_eq!(
        accepted("[presence]\nenabled = true\n").presence_absence_lock,
        AbsenceLockConfig::default()
    );
}

#[test]
fn test_abl2_documented_values_parse() {
    let config = accepted("[presence]\nabsence_lock = \"on\"\n");
    assert_eq!(config.presence_absence_lock.mode, AbsenceLockMode::On);
    assert_eq!(config.presence_absence_lock.delay_s, 8);
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);
    for delay in [3, 8, 45, 120] {
        let config = accepted(&format!(
            "[presence]\nabsence_lock = \"on\"\nabsence_lock_delay_s = {delay}\n"
        ));
        assert_eq!(config.presence_absence_lock.delay_s, delay);
        let off = accepted(&format!(
            "[presence]\nabsence_lock = \"off\"\nabsence_lock_delay_s = {delay}\n"
        ));
        assert_eq!(off.presence_absence_lock.mode, AbsenceLockMode::Off);
        assert!(off.warnings.is_empty(), "{:?}", off.warnings);
    }
}

#[test]
fn test_abl2_invalid_values_are_refused_naming_the_key() {
    for (value, shown) in [
        ("\"On\"", Some("On")),
        ("\"maximum\"", Some("maximum")),
        ("\"\"", None),
        ("true", None),
        ("1", None),
    ] {
        refused(
            &format!("[presence]\nabsence_lock = {value}\n"),
            "absence_lock",
            shown,
        );
    }
    for (value, shown) in [
        ("0", None),
        ("2", None),
        ("121", Some("121")),
        ("-8", Some("-8")),
        ("99999", Some("99999")),
        ("\"8\"", None),
        ("8.5", Some("8.5")),
        ("true", None),
    ] {
        refused(
            &format!("[presence]\nabsence_lock_delay_s = {value}\n"),
            "absence_lock_delay_s",
            shown,
        );
    }
}

#[test]
fn test_abl2_unknown_absence_keys_are_hard_errors() {
    for key in [
        "absence_lock_delay",
        "absense_lock",
        "absence_locks",
        "absence_lock_delay_ms",
        "abs",
    ] {
        refused(
            &format!("[presence]\n{key} = \"on\"\n"),
            key,
            Some("\"on\""),
        );
    }
    // Other unknown [presence] keys keep their warning (GitHub #522): unchanged.
    let config = accepted("[presence]\nenable = false\n");
    assert!(config
        .warnings
        .iter()
        .any(|w| w.contains("presence.enable")));
}

/// Candid review of #811, MINOR 2: the typo guard compares case-insensitively, catches any
/// key containing `absen`, and refuses the keys outside `[presence]`.
#[test]
fn test_abl2_typo_guard_is_case_insensitive_and_table_aware() {
    for key in [
        "Absence_Lock",
        "ABSENCE_LOCK_DELAY_S",
        "AbsenseLock",
        "my_absence_lock",
        "lock_on_absence",
    ] {
        refused(
            &format!("[presence]\n{key} = \"on\"\n"),
            key,
            Some("\"on\""),
        );
    }
    for (toml, key) in [
        ("absence_lock = \"on\"\n", "absence_lock"),
        (
            "absence_lock_delay_s = 8\n[presence]\n",
            "absence_lock_delay_s",
        ),
        ("[pipeline]\nabsence_lock = \"on\"\n", "absence_lock"),
        ("[auth]\nabsence_lock_delay_s = 8\n", "absence_lock_delay_s"),
        ("[proximity]\nabsence_lock = \"on\"\n", "absence_lock"),
    ] {
        refused(toml, key, Some("\"on\""));
    }
    // The two real keys in `[presence]` stay accepted.
    let config = accepted("[presence]\nabsence_lock = \"on\"\nabsence_lock_delay_s = 10\n");
    assert_eq!(config.presence_absence_lock.delay_s, 10);
}

#[test]
fn test_abl2_on_needs_presence_enabled() {
    refused(
        "[presence]\nenabled = false\nabsence_lock = \"on\"\n",
        "absence_lock",
        None,
    );
    let off = accepted("[presence]\nenabled = false\nabsence_lock = \"off\"\n");
    assert!(!off.presence.enabled);
}

// ---------------------------------------------------------------------------------------
// ABL3 — off is unchanged
// ---------------------------------------------------------------------------------------

/// ABL3: with the mode off (explicitly, or never configured) an unlocked owner session ends
/// every tick with `NoLockedSession`, exactly as before GitHub #811: zero camera wakes,
/// captures, inferences, attempts, lid reads, session re-checks and lock calls, and the same
/// logind traffic as a worker built without the mode.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl3_off_is_unchanged_with_zero_camera_wakes() {
    test_clock!(OFFSET_OFF, clock_off);
    test_clock!(OFFSET_NONE, clock_none);
    let mut off = watcher(
        clock_off,
        Some(AbsenceLockConfig {
            mode: AbsenceLockMode::Off,
            delay_s: 3,
        }),
    )
    .await;
    let mut none = watcher(clock_none, None).await;
    // The owner leaves: nothing may notice it.
    off.parts.detector.set_detections(Vec::new());
    none.parts.detector.set_detections(Vec::new());
    for _ in 0..12 {
        advance(&OFFSET_OFF, 2000);
        advance(&OFFSET_NONE, 2000);
        let a = off.worker.tick().await;
        let b = none.worker.tick().await;
        assert_eq!(a, PresenceTick::Skipped(SkipReason::NoLockedSession));
        assert_eq!(a, b, "off is the pre-#811 tick");
    }
    for (fx, label) in [(&off, "off"), (&none, "never configured")] {
        assert_eq!(fx.parts.camera.wakes(), 0, "{label}: no camera wake");
        assert_eq!(fx.parts.camera.captures(), 0, "{label}: no capture");
        assert_eq!(fx.parts.inferences(), 0, "{label}: no inference");
        assert_eq!(fx.logind.lid_calls(), 0, "{label}: no lid read");
        assert_eq!(fx.logind.state_calls(), 0, "{label}: no session re-check");
        assert_eq!(fx.logind.lock_calls(), 0, "{label}: never locks");
        assert_never_unlocks(fx, label);
    }
    assert_eq!(off.logind.seat_calls(), none.logind.seat_calls());
}

/// ABL3: the off worker still unlocks a locked session as before (the mode changes nothing on
/// the presence unlock path).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl3_off_and_on_keep_the_presence_unlock_path() {
    for config in [None, Some(on())] {
        test_clock!(OFFSET, clock);
        let mut fx = watcher(clock, config).await;
        fx.logind
            .set_sessions(vec![common::locked_session("2", UID, "alice")]);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::InGrace)
        );
        advance(&OFFSET, 1000);
        assert!(matches!(
            fx.worker.tick().await,
            PresenceTick::Scanned(soos_daemon::presence::worker::ScanOutcome::Unlocked { .. })
        ));
        assert_eq!(
            fx.logind.lock_calls(),
            0,
            "a locked session is never watched"
        );
    }
}

// ---------------------------------------------------------------------------------------
// ABL4 — delay, grace, once per absence, re-arm
// ---------------------------------------------------------------------------------------

/// ABL4: an absence longer than the delay locks exactly once, not before the delay, only the
/// owner's unlocked session; no attempt, no unlock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl4_absence_longer_than_the_delay_locks_exactly_once() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
    let seen_at = clock().unwrap();
    fx.parts.detector.set_detections(Vec::new());
    let mut ticks = Vec::new();
    let mut lock_at = None;
    for _ in 0..8 {
        advance(&OFFSET, 2500);
        let tick = fx.worker.tick().await;
        if tick == locked(MissCause::Absent) {
            lock_at = Some(clock().unwrap());
        } else {
            assert_eq!(tick, watched(AbsenceOutcome::Missed(MissCause::Absent)));
        }
        ticks.push(tick);
    }
    assert_eq!(
        count_locks(&ticks),
        1,
        "exactly one lock per absence: {ticks:?}"
    );
    assert!(
        lock_at.unwrap() - seen_at >= DELAY_S * 1_000_000_000,
        "not before the delay"
    );
    assert_eq!(fx.logind.lock_calls(), 1);
    assert_eq!(fx.logind.locked_ids(), vec![sid("2")]);
    assert_never_unlocks(&fx, "absence");
}

/// ABL4: misses shorter than the delay never lock; the owner coming back restarts the count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl4_short_miss_does_not_lock() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    for _ in 0..3 {
        assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
        // The owner turns away (the camera sees a face that does not match).
        fx.parts.other_identity.store(true, Ordering::SeqCst);
        // About 2 x (1 s shift + the ~1 s sample): well under the 8 s delay.
        for _ in 0..2 {
            advance(&OFFSET, 1000);
            assert_eq!(
                fx.worker.tick().await,
                watched(AbsenceOutcome::Missed(MissCause::Absent))
            );
        }
        fx.parts.other_identity.store(false, Ordering::SeqCst);
        advance(&OFFSET, 1000);
    }
    assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
    assert_eq!(fx.logind.lock_calls(), 0, "a short miss never locks");
    assert_never_unlocks(&fx, "short miss");
}

/// ABL4: after a lock the watch stays quiet while the owner is away (the session may stay
/// unlocked when no locker runs), and is armed again once the owner is seen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl4_owner_coming_back_rearms() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    let first = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.other_identity.store(true, Ordering::SeqCst),
        6,
        3000,
    )
    .await;
    assert_eq!(count_locks(&first), 1, "{first:?}");
    assert_eq!(fx.logind.lock_calls(), 1);
    fx.parts.other_identity.store(false, Ordering::SeqCst);
    advance(&OFFSET, 1000);
    let second = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.other_identity.store(true, Ordering::SeqCst),
        6,
        3000,
    )
    .await;
    assert_eq!(count_locks(&second), 1, "re-armed by the owner: {second:?}");
    assert_eq!(fx.logind.lock_calls(), 2);
    assert_never_unlocks(&fx, "re-arm");
}

/// ABL4: a session locked meanwhile (for example by the walk-away lock, or by the owner) ends
/// the followed period; the next unlocked period starts with the owner counted as seen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl4_a_locked_session_ends_the_period() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
    fx.parts.detector.set_detections(Vec::new());
    advance(&OFFSET, 3000);
    assert_eq!(
        fx.worker.tick().await,
        watched(AbsenceOutcome::Missed(MissCause::Absent))
    );
    // Locked by something else, then unlocked again by the owner's password.
    fx.logind
        .set_sessions(vec![common::locked_session("2", UID, "alice")]);
    advance(&OFFSET, 3000);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    fx.logind
        .set_sessions(vec![session("2", UID, "alice", false)]);
    advance(&OFFSET, 3000);
    assert_eq!(
        fx.worker.tick().await,
        watched(AbsenceOutcome::Missed(MissCause::Absent)),
        "a new period: the owner counts as seen at its start, so no immediate lock"
    );
    assert_eq!(fx.logind.lock_calls(), 0);
}

// ---------------------------------------------------------------------------------------
// ABL5 — fail closed
// ---------------------------------------------------------------------------------------

/// ABL5: a camera that does not become ready (missing, held by another process, in error)
/// locks after the delay; no inference runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl5_camera_error_locks_after_the_delay() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    let ticks = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.camera.never_ready.store(true, Ordering::SeqCst),
        5,
        3000,
    )
    .await;
    let inferences_before = 3;
    assert_eq!(
        ticks[0],
        watched(AbsenceOutcome::Missed(MissCause::CameraUnavailable))
    );
    assert_eq!(count_locks(&ticks), 1, "{ticks:?}");
    assert!(ticks.contains(&locked(MissCause::CameraUnavailable)));
    assert_eq!(
        fx.parts.inferences(),
        inferences_before,
        "no inference without a frame"
    );
    assert_never_unlocks(&fx, "camera error");
}

/// ABL5: a different face alone in the frame locks after the delay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl5_foreign_face_alone_locks_after_the_delay() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    let ticks = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.other_identity.store(true, Ordering::SeqCst),
        5,
        3000,
    )
    .await;
    assert_eq!(ticks[0], watched(AbsenceOutcome::Missed(MissCause::Absent)));
    assert_eq!(count_locks(&ticks), 1, "{ticks:?}");
    assert!(ticks.contains(&locked(MissCause::Absent)));
    assert_never_unlocks(&fx, "foreign face");
}

/// ABL5: a presentation-attack verdict locks after the delay (and records no attempt).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl5_pad_failure_locks_after_the_delay() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    let ticks = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| {
            fx.parts
                .pad
                .set_result(PadResult::spoof(0.99, AttackType::PrintPhoto));
        },
        5,
        3000,
    )
    .await;
    assert_eq!(
        ticks[0],
        watched(AbsenceOutcome::Missed(MissCause::PresentationAttack))
    );
    assert_eq!(count_locks(&ticks), 1, "{ticks:?}");
    assert!(ticks.contains(&locked(MissCause::PresentationAttack)));
    assert_never_unlocks(&fx, "PAD failure");
}

/// ABL5: a closed lid counts as absence without waking the camera.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl5_closed_lid_locks_without_a_camera_wake() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
    let wakes = fx.parts.camera.wakes();
    fx.logind.set_lid(Ok(true));
    let mut ticks = Vec::new();
    for _ in 0..4 {
        advance(&OFFSET, 3000);
        ticks.push(fx.worker.tick().await);
    }
    assert_eq!(
        ticks[0],
        watched(AbsenceOutcome::Missed(MissCause::LidClosed))
    );
    assert!(ticks.contains(&locked(MissCause::LidClosed)), "{ticks:?}");
    assert_eq!(
        fx.parts.camera.wakes(),
        wakes,
        "the lid closed: no camera wake"
    );
    assert_never_unlocks(&fx, "lid closed");
}

// ---------------------------------------------------------------------------------------
// ABL6 — the lock action and the stops
// ---------------------------------------------------------------------------------------

/// ABL6: a session the fresh re-check shows already locked (the walk-away lock got there
/// first) is not locked again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_already_locked_session_is_not_locked_twice() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    fx.logind
        .queue_session_state(Ok(Some(common::locked_session("2", UID, "alice"))));
    let ticks = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.detector.set_detections(Vec::new()),
        5,
        3000,
    )
    .await;
    assert!(
        ticks.contains(&watched(AbsenceOutcome::Locked {
            cause: MissCause::Absent,
            sessions: 0
        })),
        "{ticks:?}"
    );
    assert_eq!(
        fx.logind.state_requests(),
        vec![sid("2")],
        "one fresh re-check"
    );
    assert_eq!(fx.logind.lock_calls(), 0, "no second lock");
}

/// ABL6: a failing lock call is reported once and never retried for the same absence.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_failed_lock_is_not_retried() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    fx.logind.set_lock_result(Err(PresenceLogindError::call(
        "org.freedesktop.DBus.Error.AccessDenied",
    )));
    let ticks = seen_then_absent(
        &mut fx,
        &OFFSET,
        |fx| fx.parts.detector.set_detections(Vec::new()),
        6,
        3000,
    )
    .await;
    let failures = ticks
        .iter()
        .filter(|t| **t == watched(AbsenceOutcome::LockFailed(MissCause::Absent)))
        .count();
    assert_eq!(failures, 1, "{ticks:?}");
    assert_eq!(fx.logind.lock_calls(), 1, "never retried in a loop");
    assert_never_unlocks(&fx, "failed lock");
}

/// ABL6: a hanging lock call is bounded by `ABSENCE_LOCK_ACTION_TIMEOUT_MS`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_hanging_lock_is_bounded() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    fx.logind.0.hang_lock.store(true, Ordering::SeqCst);
    assert_eq!(fx.worker.tick().await, watched(AbsenceOutcome::Seen));
    fx.parts.detector.set_detections(Vec::new());
    advance(&OFFSET, 9000);
    let started = std::time::Instant::now();
    let tick = fx.worker.tick().await;
    assert_eq!(tick, watched(AbsenceOutcome::LockFailed(MissCause::Absent)));
    assert!(
        started.elapsed() < std::time::Duration::from_millis(6000),
        "one sample plus the bounded lock call"
    );
}

/// ABL6: the kill switch stops the watch before any camera wake; two owners at once are
/// ambiguous and not watched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_kill_switch_and_ambiguity_stop_the_watch() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    std::fs::write(fx.switch_dir.join(PRESENCE_DISABLE_FLAG), "").unwrap();
    for _ in 0..12 {
        advance(&OFFSET, 2000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::KillSwitch)
        );
    }
    assert_eq!(fx.parts.camera.wakes(), 0);
    assert_eq!(fx.logind.lock_calls(), 0);
    std::fs::remove_file(fx.switch_dir.join(PRESENCE_DISABLE_FLAG)).unwrap();

    let mut other = fx.logind.0.sessions.lock().unwrap().clone().unwrap();
    other.push(session("3", 1001, "bob", false));
    fx.logind.set_sessions(other);
    for _ in 0..6 {
        advance(&OFFSET, 2000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::AmbiguousCandidates)
        );
    }
    assert_eq!(fx.parts.camera.wakes(), 0);
    assert_eq!(fx.logind.lock_calls(), 0);
}

/// ABL6 (candid review of #811, MAJOR 1): the per-user presence opt-in covers the watch: an
/// owner who has not opted in is never sampled and never locked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_owner_without_presence_opt_in_is_not_watched() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    fx.parts.store.set_presence_enabled(UID, false).unwrap();
    fx.parts.detector.set_detections(Vec::new());
    for _ in 0..8 {
        advance(&OFFSET, 3000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::PresenceNotEnabled)
        );
    }
    assert_eq!(fx.parts.camera.wakes(), 0, "never sampled");
    assert_eq!(fx.parts.camera.captures(), 0);
    assert_eq!(fx.parts.inferences(), 0);
    assert_eq!(fx.logind.lid_calls(), 0);
    assert_eq!(fx.logind.lock_calls(), 0, "never locked");
    assert_never_unlocks(&fx, "no opt-in");
}

/// ABL6: an owner without a template is not watched (nothing to match): no wake, no lock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_abl6_owner_without_template_is_not_watched() {
    test_clock!(OFFSET, clock);
    let mut fx = watcher(clock, Some(on())).await;
    fx.logind
        .set_sessions(vec![session("4", 1002, "carol", false)]);
    for _ in 0..8 {
        advance(&OFFSET, 2000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::NotEnrolled)
        );
    }
    assert_eq!(fx.parts.camera.wakes(), 0);
    assert_eq!(fx.logind.lock_calls(), 0);
}
