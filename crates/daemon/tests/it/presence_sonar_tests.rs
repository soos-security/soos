//! Contract tests of GitHub #819 PR 3, the experimental sonar of the absence watch (matrix
//! SPI2, SPI5–SPI8): the `[presence] sonar_*` keys of `daemon.toml`, and the presence worker's
//! absence watch over the mock camera, `MockPresenceLogind` and a mock sonar (reports written
//! straight into the shared `SonarBoard`): off is unchanged; a fresh `Present` keeps the camera
//! off only until the camera must confirm again; stale, unknown, absent, leaving, approaching
//! and another UID's reports are camera-only; the sonar never unlocks, a lock always follows a
//! camera miss, and the presence unlock path ignores the sonar.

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
    build_worker, fast_presence_config, session, PipelineOptions, ScriptedAccountGuard,
    WorkerFixture, MS_NS,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::presence::absence_lock::{AbsenceLockConfig, AbsenceLockMode, MissCause};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{AbsenceOutcome, PresenceTick, ScanOutcome, SkipReason};
use soos_daemon::sonar_report::SonarBoard;
use soos_presence_core::sonar::{SonarConfig, SonarVerdict};

const UID: u32 = 1000;
const BOUND_S: u64 = 10;

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

fn absence_on() -> AbsenceLockConfig {
    AbsenceLockConfig {
        mode: AbsenceLockMode::On,
        delay_s: 8,
    }
}

fn sonar_on() -> SonarConfig {
    SonarConfig {
        enabled: true,
        max_unconfirmed_s: BOUND_S,
    }
}

/// A worker over one bound, unlocked session "2" of UID 1000 with the absence lock on, and the
/// sonar `sonar` (when given) reading `board`; both clocks are `clock`.
async fn watcher(
    clock: fn() -> Result<u64, DaemonError>,
    sonar: Option<SonarConfig>,
    board: &SonarBoard,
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
    let worker = worker
        .with_boot_clock_fn(clock)
        .with_absence_lock(absence_on());
    let worker = match sonar {
        Some(config) => worker.with_sonar(config, board.clone()),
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

/// The mock sonar: the helper's latest verdict, received now.
fn report(board: &SonarBoard, clock: fn() -> Result<u64, DaemonError>, verdict: SonarVerdict) {
    board.record(UID, verdict, clock().unwrap());
}

fn seen() -> PresenceTick {
    PresenceTick::Watched(AbsenceOutcome::Seen)
}

fn camera_off() -> PresenceTick {
    PresenceTick::Skipped(SkipReason::SonarCameraOff)
}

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

const ON: &str = "[presence]\nabsence_lock = \"on\"\n";

// ---------------------------------------------------------------------------------------
// SPI2 — configuration
// ---------------------------------------------------------------------------------------

#[test]
fn test_spi2_sonar_is_off_by_default() {
    for config in [
        accepted(""),
        accepted(ON),
        DaemonConfig::default(),
        DaemonConfig::runtime_default(),
    ] {
        assert_eq!(config.presence_sonar, SonarConfig::default());
        assert!(!config.presence_sonar.enabled);
        assert_eq!(config.presence_sonar.max_unconfirmed_s, 60);
    }
}

#[test]
fn test_spi2_documented_values_parse() {
    let config = accepted(&format!("{ON}sonar_enabled = true\n"));
    assert!(config.presence_sonar.enabled);
    assert_eq!(config.presence_sonar.max_unconfirmed_s, 60);
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);
    for bound in [10, 60, 300] {
        let config = accepted(&format!(
            "{ON}sonar_enabled = true\nsonar_max_unconfirmed_s = {bound}\n"
        ));
        assert_eq!(config.presence_sonar.max_unconfirmed_s, bound);
        let off = accepted(&format!(
            "[presence]\nsonar_enabled = false\nsonar_max_unconfirmed_s = {bound}\n"
        ));
        assert!(!off.presence_sonar.enabled);
        assert!(off.warnings.is_empty(), "{:?}", off.warnings);
    }
}

#[test]
fn test_spi2_invalid_values_are_refused_naming_the_key() {
    for value in ["\"true\"", "1", "\"on\"", "0"] {
        refused(
            &format!("{ON}sonar_enabled = {value}\n"),
            "sonar_enabled",
            None,
        );
    }
    for (value, shown) in [
        ("0", None),
        ("9", None),
        ("301", Some("301")),
        ("-60", Some("-60")),
        ("\"60\"", None),
        ("60.5", Some("60.5")),
        ("true", None),
    ] {
        refused(
            &format!("{ON}sonar_max_unconfirmed_s = {value}\n"),
            "sonar_max_unconfirmed_s",
            shown,
        );
    }
}

#[test]
fn test_spi2_unknown_sonar_keys_are_hard_errors() {
    for key in [
        "sonar",
        "sonar_enable",
        "Sonar_Enabled",
        "sonar_max_unconfirmed",
        "sonar_max_unconfirmed_ms",
        "use_sonar",
    ] {
        refused(&format!("[presence]\n{key} = true\n"), key, None);
    }
    for (toml, key) in [
        ("sonar_enabled = true\n", "sonar_enabled"),
        ("[pipeline]\nsonar_enabled = true\n", "sonar_enabled"),
        (
            "[proximity]\nsonar_max_unconfirmed_s = 60\n",
            "sonar_max_unconfirmed_s",
        ),
    ] {
        refused(toml, key, None);
    }
}

#[test]
fn test_spi2_on_needs_the_absence_lock() {
    refused("[presence]\nsonar_enabled = true\n", "sonar_enabled", None);
    refused(
        "[presence]\nabsence_lock = \"off\"\nsonar_enabled = true\n",
        "sonar_enabled",
        None,
    );
    refused(
        "[presence]\nenabled = false\nabsence_lock = \"on\"\nsonar_enabled = true\n",
        "absence_lock",
        None,
    );
}

// ---------------------------------------------------------------------------------------
// SPI5 — off is unchanged
// ---------------------------------------------------------------------------------------

/// SPI5: with the sonar off (explicitly, or never configured), the absence watch is the #811
/// watch: every due tick samples the camera even while the board says `Present`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi5_off_is_the_camera_only_watch() {
    test_clock!(OFFSET_OFF, clock_off);
    test_clock!(OFFSET_NONE, clock_none);
    let board = SonarBoard::new();
    let mut off = watcher(clock_off, Some(SonarConfig::default()), &board).await;
    let mut none = watcher(clock_none, None, &board).await;
    for _ in 0..6 {
        report(&board, clock_off, SonarVerdict::Present);
        let a = off.worker.tick().await;
        let b = none.worker.tick().await;
        assert_eq!(a, seen());
        assert_eq!(a, b, "off is the camera-only watch");
        advance(&OFFSET_OFF, 2000);
        advance(&OFFSET_NONE, 2000);
    }
    assert!(off.parts.camera.captures() > 0);
    assert_eq!(
        off.logind.lid_calls(),
        none.logind.lid_calls(),
        "one sample per due tick in both"
    );
    assert_never_unlocks(&off, "off");
}

// ---------------------------------------------------------------------------------------
// SPI6 — a fresh Present keeps the camera off within the bound only
// ---------------------------------------------------------------------------------------

/// SPI6: after a camera match, a fresh `Present` keeps the camera off on the due ticks, and the
/// camera confirms the owner again once `sonar_max_unconfirmed_s` has passed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi6_present_keeps_the_camera_off_until_the_bound() {
    test_clock!(OFFSET, clock);
    let board = SonarBoard::new();
    let mut fx = watcher(clock, Some(sonar_on()), &board).await;
    report(&board, clock, SonarVerdict::Present);
    assert_eq!(
        fx.worker.tick().await,
        seen(),
        "the first sample needs the camera"
    );
    let confirmed_at = clock().unwrap();
    let mut off_ticks = 0;
    let mut confirmed_again = None;
    for _ in 0..12 {
        advance(&OFFSET, 2000);
        report(&board, clock, SonarVerdict::Present);
        let captures = fx.parts.camera.captures();
        let tick = fx.worker.tick().await;
        if tick == camera_off() {
            off_ticks += 1;
            assert_eq!(fx.parts.camera.captures(), captures, "no capture when off");
        } else {
            assert_eq!(tick, seen());
            confirmed_again = Some(clock().unwrap());
            break;
        }
    }
    assert!(off_ticks >= 3, "the camera stayed off: {off_ticks}");
    let again = confirmed_again.expect("the camera confirms within the bound");
    assert!(
        again - confirmed_at <= (BOUND_S + 3) * 1_000_000_000,
        "confirmation at most one tick after the bound"
    );
    assert_eq!(fx.logind.lock_calls(), 0);
    assert_never_unlocks(&fx, "present");
}

// ---------------------------------------------------------------------------------------
// SPI7 — stale, unknown, absent, leaving, approaching, another UID: camera-only
// ---------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi7_other_verdicts_stale_and_foreign_reports_are_camera_only() {
    for case in [
        "absent",
        "leaving",
        "approaching",
        "unknown",
        "stale",
        "other_uid",
        "none",
    ] {
        test_clock!(OFFSET, clock);
        let board = SonarBoard::new();
        let mut fx = watcher(clock, Some(sonar_on()), &board).await;
        report(&board, clock, SonarVerdict::Present);
        assert_eq!(fx.worker.tick().await, seen(), "{case}");
        if case == "stale" {
            report(&board, clock, SonarVerdict::Present);
        }
        for _ in 0..4 {
            advance(&OFFSET, 2000);
            match case {
                "absent" => report(&board, clock, SonarVerdict::Absent),
                "leaving" => report(&board, clock, SonarVerdict::Leaving),
                "approaching" => report(&board, clock, SonarVerdict::Approaching),
                "unknown" => report(&board, clock, SonarVerdict::Unknown),
                // The helper stopped: the last `Present` ages past the stale bound.
                "stale" => advance(&OFFSET, 2000),
                // The owner's own first report ages out; only another UID says `Present`.
                "other_uid" => {
                    advance(&OFFSET, 2000);
                    board.record(UID + 1, SonarVerdict::Present, clock().unwrap());
                }
                // "none": nothing new for this owner after the first report goes stale.
                _ => advance(&OFFSET, 2000),
            }
            assert_eq!(fx.worker.tick().await, seen(), "{case}: the camera samples");
        }
        assert_never_unlocks(&fx, case);
    }
}

// ---------------------------------------------------------------------------------------
// SPI8 — the sonar never unlocks and never locks on its own
// ---------------------------------------------------------------------------------------

/// SPI8: an owner who left while the sonar keeps saying `Present` (a wrong or forged verdict)
/// is still locked out by the camera confirmation, and only after a camera miss.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi8_forged_present_cannot_prevent_the_lock() {
    test_clock!(OFFSET, clock);
    let board = SonarBoard::new();
    let mut fx = watcher(clock, Some(sonar_on()), &board).await;
    report(&board, clock, SonarVerdict::Present);
    assert_eq!(fx.worker.tick().await, seen());
    // The owner leaves; the sonar keeps saying `Present`.
    fx.parts.detector.set_detections(Vec::new());
    let mut locked = false;
    for _ in 0..20 {
        advance(&OFFSET, 2000);
        report(&board, clock, SonarVerdict::Present);
        let tick = fx.worker.tick().await;
        if let PresenceTick::Watched(AbsenceOutcome::Locked { cause, .. }) = tick {
            assert_eq!(cause, MissCause::Absent, "the lock follows a camera miss");
            locked = true;
            break;
        }
        assert!(
            tick == camera_off()
                || tick == PresenceTick::Watched(AbsenceOutcome::Missed(MissCause::Absent)),
            "{tick:?}"
        );
    }
    assert!(locked, "the camera confirmation locks the departed owner");
    assert_eq!(fx.logind.lock_calls(), 1);
    assert_never_unlocks(&fx, "forged present");
}

/// SPI8: the sonar only replaces the camera capture: with the lid closed and a steady
/// `Present`, every non-camera check still runs, so the watch is tick for tick the camera-only
/// watch (lid-closed misses, then the lock at the same tick, no camera wake).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi8_closed_lid_with_present_is_the_camera_only_watch() {
    test_clock!(OFFSET_ON, clock_on);
    test_clock!(OFFSET_OFF, clock_off);
    let board = SonarBoard::new();
    let mut on = watcher(clock_on, Some(sonar_on()), &board).await;
    let mut off = watcher(clock_off, None, &board).await;
    report(&board, clock_on, SonarVerdict::Present);
    assert_eq!(on.worker.tick().await, seen());
    assert_eq!(off.worker.tick().await, seen());
    let wakes = on.parts.camera.wakes();
    on.logind.set_lid(Ok(true));
    off.logind.set_lid(Ok(true));
    let mut locked = false;
    for _ in 0..8 {
        advance(&OFFSET_ON, 2000);
        advance(&OFFSET_OFF, 2000);
        report(&board, clock_on, SonarVerdict::Present);
        let a = on.worker.tick().await;
        let b = off.worker.tick().await;
        assert_eq!(a, b, "the sonar never delays the closed-lid lock");
        assert_ne!(a, camera_off(), "a closed lid is checked before the sonar");
        if a == PresenceTick::Watched(AbsenceOutcome::Locked {
            cause: MissCause::LidClosed,
            sessions: 1,
        }) {
            locked = true;
            break;
        }
        assert_eq!(
            a,
            PresenceTick::Watched(AbsenceOutcome::Missed(MissCause::LidClosed))
        );
    }
    assert!(locked, "the closed lid locks within the absence delay");
    assert_eq!(
        on.parts.camera.wakes(),
        wakes,
        "the lid closed: no camera wake"
    );
    assert_eq!(on.logind.lock_calls(), 1);
    assert_never_unlocks(&on, "lid closed with present");
}

/// SPI8: `Absent` and `Leaving` never lock by themselves: with the owner in front of the camera
/// the session is never locked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi8_absent_or_leaving_never_lock_without_the_camera() {
    for verdict in [SonarVerdict::Absent, SonarVerdict::Leaving] {
        test_clock!(OFFSET, clock);
        let board = SonarBoard::new();
        let mut fx = watcher(clock, Some(sonar_on()), &board).await;
        for _ in 0..8 {
            report(&board, clock, verdict);
            assert_eq!(fx.worker.tick().await, seen(), "{verdict:?}");
            advance(&OFFSET, 3000);
        }
        assert_eq!(
            fx.logind.lock_calls(),
            0,
            "{verdict:?}: the camera sees the owner"
        );
        assert_never_unlocks(&fx, "absent");
    }
}

/// SPI8: the presence unlock path of a locked session ignores the sonar: `Present` and
/// `Approaching` neither unlock nor skip the face consensus; only the camera match unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi8_locked_session_unlock_needs_the_face_consensus() {
    for verdict in [SonarVerdict::Present, SonarVerdict::Approaching] {
        test_clock!(OFFSET, clock);
        let board = SonarBoard::new();
        let mut fx = watcher(clock, Some(sonar_on()), &board).await;
        fx.logind
            .set_sessions(vec![common::locked_session("2", UID, "alice")]);
        // Nobody in front of the camera: the sonar verdict unlocks nothing.
        fx.parts.detector.set_detections(Vec::new());
        report(&board, clock, verdict);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::InGrace)
        );
        for _ in 0..3 {
            advance(&OFFSET, 4000);
            report(&board, clock, verdict);
            let tick = fx.worker.tick().await;
            assert!(
                !matches!(tick, PresenceTick::Scanned(ScanOutcome::Unlocked { .. })),
                "{verdict:?}: {tick:?}"
            );
            assert_ne!(tick, camera_off(), "the scan path never reads the sonar");
        }
        assert_eq!(fx.logind.unlock_calls(), 0, "{verdict:?}");
        assert!(fx.parts.camera.captures() > 0, "the scan used the camera");
    }
}
