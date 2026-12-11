//! End-to-end contract of the intruder alarm light in `soos-remote::server::serve` (GitHub
//! #743, architect spec `AI/architect_spec_intruder_alarm.md` §2.3; test contract §2.6 tests 6
//! to 12, as revised by Revisions 5 to 7b; matrix ITA27, ITA28).
//!
//! - The light is a recording double wired with `ServerState::with_intruder_light_hook`
//!   (`Some(started_unix_ms)` = `show`, `None` = `clear`), or the production `FileLight` in a
//!   temp runtime directory (`ServerState::with_intruder_light_dir`, test 12).
//! - Timing rule F14: the scripted ring double ([`AlarmControl`]) and paused tokio time,
//!   except test 8(h'), which needs a real-time multi-thread runtime (Revision 7b).
//! - Tests 8(h'') and 8(h''') (the closed flag) are unit tests inside
//!   `crates/remote/src/intruder.rs`, because `sync_light` and `clear_light_final` are private
//!   to the crate; the 200-run race through `serve` here is a smoke test only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/passkey.rs"]
mod passkey;

#[path = "common/harness.rs"]
mod harness;

#[path = "common/push.rs"]
mod push;

#[path = "common/ring.rs"]
mod ring;

#[path = "common/journal.rs"]
mod journal;

#[path = "common/intruder.rs"]
mod intruder;

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use harness::*;
use intruder::*;
use passkey::own_uid;
use ring::{assert_result, capture_logs, count_lines, ring_default, ring_stop};
use soos_intruder::alarm_signal::{AlarmSignal, ALARM_SIGNAL_FILE_NAME, ALARM_SIGNAL_TTL_MS};
use soos_remote::{INTRUDER_TICK_MS, JOURNAL_IDLE_TICK_MS, PAIR_WINDOW_US};
use soos_ring::{RingError, RingPhase};

/// A rig with the recording light (and the given spec otherwise).
async fn light_rig(recorder: &Arc<LightRecorder>, spec: IntruderSpec<'_>) -> IntruderRig {
    start_intruder(IntruderSpec {
        light: LightMode::Recorder(Arc::clone(recorder)),
        ..spec
    })
    .await
}

/// Fires the alarm on a ready, locked rig (three typos) and waits for the start and the
/// `show`.
async fn trigger(rig: &IntruderRig, recorder: &Arc<LightRecorder>) {
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the third typo starts the alarm");
    wait_shows(rig, recorder, 1).await;
}

/// Waits (real time) until `n` shows are recorded.
async fn wait_shows(rig: &IntruderRig, recorder: &Arc<LightRecorder>, n: usize) {
    let watched = Arc::clone(recorder);
    assert!(
        rig.wait_real(move || watched.shows() >= n).await,
        "{n} show(s) recorded: {:?}",
        recorder.calls()
    );
}

/// Asserts that exactly one `clear` followed the one `show` (spec §2.6 test 8).
fn assert_one_clear_after_the_show(recorder: &LightRecorder, path: &str) {
    assert_eq!(
        recorder.shows(),
        1,
        "{path}: one show: {:?}",
        recorder.calls()
    );
    assert_eq!(
        recorder.after_first_show(),
        vec![LightCall::Clear],
        "{path}: exactly one clear after the show"
    );
}

// ---------------------------------------------------------------------------------------
// Test 6 — start-up clear (ITA27, V1)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 6): `IntruderRuntime::new` clears the light before the first engine tick (a
/// file left `ringing: true` by a killed run is overwritten at once).
#[tokio::test(start_paused = true)]
async fn test_ita27_startup_clears_before_the_first_tick() {
    let recorder = LightRecorder::new();
    let probe = EngineProbe::new();
    recorder.watch_probe(&probe);
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            probe: Some(probe.clone()),
            ..IntruderSpec::default()
        },
    )
    .await;
    let records = recorder.records();
    assert!(!records.is_empty(), "a clear at start-up");
    assert_eq!(records[0].call, LightCall::Clear, "{records:?}");
    assert_eq!(records[0].ticks, 0, "before the first tick: {records:?}");
    rig.ready().await;
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear],
        "nothing else while nothing rings"
    );
}

// ---------------------------------------------------------------------------------------
// Test 7 — one show at the trigger (ITA27)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 7): a trigger gives exactly one `show(started)` with `started` the server
/// clock in ms at that sync; later ticks while ringing record nothing.
#[tokio::test(start_paused = true)]
async fn test_ita27_trigger_shows_once_with_the_server_clock() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    let before_ms = rig.h.clock.now_ms();
    trigger(&rig, &recorder).await;
    let records = recorder.records();
    let show = records
        .iter()
        .find(|r| matches!(r.call, LightCall::Show(_)))
        .copied()
        .unwrap();
    let LightCall::Show(started) = show.call else {
        panic!("a show record");
    };
    assert!(
        before_ms <= started && started <= show.clock_ms,
        "started {started} is the server clock in ms (between {before_ms} and {})",
        show.clock_ms
    );
    rig.ticks(5).await;
    rig.quiet().await;
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear, LightCall::Show(started)],
        "later ticks while ringing record nothing"
    );
}

// ---------------------------------------------------------------------------------------
// Test 8 — every end path clears once (ITA27)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 8(a)): the ring times out (the double goes `Idle`) → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_timeout_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(2).await;
    assert_one_clear_after_the_show(&recorder, "timeout");
}

/// ITA27 (test 8(b)): `/api/ring/stop` → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_ring_stop_route_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let r = ring_stop(&rig.h, &Via::Tailnet).await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(2).await;
    assert_one_clear_after_the_show(&recorder, "/api/ring/stop");
}

/// ITA27 (test 8(c)): an unlock → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_unlock_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    let double = Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "unlock");
}

/// ITA27 (test 8(d)): a GUI disarm through the state file → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_file_disarm_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.set_armed_file(false);
    rig.ticks(1).await;
    let double = Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "file disarm");
}

/// ITA27 (test 8(e)): a phone disarm (`stop_and_wait_owned`) → one clear, already recorded
/// when the disarm answers.
#[tokio::test(start_paused = true)]
async fn test_ita27_phone_disarm_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    assert_result(&rig.disarm_now(&Via::Tailnet).await, 200, "disarmed");
    assert_eq!(
        recorder.after_first_show(),
        vec![LightCall::Clear],
        "cleared before the answer"
    );
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "phone disarm");
}

/// ITA27 (test 8(f)): the kill switch → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_kill_switch_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.engage_kill_switch();
    rig.ticks(1).await;
    let double = Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "kill switch");
}

/// ITA27 (test 8(g)): the session gone → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_session_gone_clears_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.h.source.set_no_session();
    rig.ticks(2).await;
    let double = Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "session gone");
}

/// ITA27 (test 8(h)): shutdown (`closing`) → the light is cleared when `serve` returns and
/// never shown again. The engine's own final sync and the unconditional, idempotent
/// `clear_light_final` may both clear, so one or two clears follow the show.
#[tokio::test(start_paused = true)]
async fn test_ita27_shutdown_clears() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let IntruderRig { h, .. } = rig;
    assert!(h.shutdown().await.is_ok(), "clean shutdown");
    let after = recorder.after_first_show();
    assert!(
        !after.is_empty() && after.len() <= 2 && after.iter().all(|c| *c == LightCall::Clear),
        "shutdown: one clear (or the engine's and the final idempotent one) after the show: {:?}",
        recorder.calls()
    );
    assert_eq!(recorder.shows(), 1);
}

/// Real-time wait until `cond`, polling every 20 ms; `false` after `bound`.
async fn wait_until(bound: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let start = std::time::Instant::now();
    loop {
        if cond() {
            return true;
        }
        if start.elapsed() >= bound {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// ITA27 (test 8(h'), Revision 7b): the engine really aborted. Real time on a multi-thread
/// runtime: the alarm rings and is shown, then the engine probe sleeps 6 s (through
/// `block_in_place`) at the start of the next tick, past `serve`'s 4 s wait, so `serve`
/// aborts the engine. When `serve` returns, while the probe still sleeps, exactly one clear is
/// already recorded (only `clear_light_final` can have written it: the engine never reached
/// its own final sync); the probe ran once since it was armed; nothing more is recorded after
/// the probe's sleep ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_ita27_aborted_engine_still_clears_at_server_exit() {
    let recorder = LightRecorder::new();
    let probe = EngineProbe::new();
    let mut rig = light_rig(
        &recorder,
        IntruderSpec {
            threshold: 1,
            probe: Some(probe.clone()),
            ..IntruderSpec::default()
        },
    )
    .await;
    // Real-time `ready_locked`.
    assert!(
        wait_until(Duration::from_secs(10), || rig.journal.has_follower()).await,
        "the journal follower runs"
    );
    tokio::time::sleep(Duration::from_millis(
        JOURNAL_IDLE_TICK_MS + 2 * INTRUDER_TICK_MS,
    ))
    .await;
    rig.h.source.set_locked();
    tokio::time::sleep(Duration::from_millis(INTRUDER_TICK_MS + 200)).await;
    // One typo (threshold 1), then the pairing window and an idle tick.
    rig.push_typo();
    tokio::time::sleep(Duration::from_millis(
        PAIR_WINDOW_US / 1000 + JOURNAL_IDLE_TICK_MS + 500,
    ))
    .await;
    let double = Arc::clone(rig.double());
    assert!(
        wait_until(Duration::from_secs(5), || double.start_count() == 1).await,
        "the alarm rings"
    );
    let watched = Arc::clone(&recorder);
    assert!(
        wait_until(Duration::from_secs(5), || watched.shows() == 1).await,
        "the alarm is shown: {:?}",
        recorder.calls()
    );

    // Hold the engine inside its next tick for 6 s of real time.
    let calls_at_arm = probe.calls();
    probe.arm_sleep(6_000);
    let held = Arc::clone(&probe);
    assert!(
        wait_until(Duration::from_secs(3), || held.is_sleeping()).await,
        "the probe sleeps in the next tick"
    );
    let slept_at = std::time::Instant::now();

    let tx = rig.h.shutdown.take().unwrap();
    let server = rig.h.server.take().unwrap();
    let _ = tx.send(());
    let served = tokio::time::timeout(Duration::from_millis(5_500), server)
        .await
        .expect("serve returns after its 4 s wait, before the probe wakes")
        .expect("serve task not panicked");
    assert!(served.is_ok(), "clean shutdown: {served:?}");
    assert!(
        probe.is_sleeping() && slept_at.elapsed() < Duration::from_secs(6),
        "serve returned while the probe still sleeps"
    );
    assert_eq!(
        recorder.after_first_show(),
        vec![LightCall::Clear],
        "exactly one clear when serve returns (clear_light_final): {:?}",
        recorder.calls()
    );
    assert_eq!(probe.calls() - calls_at_arm, 1, "the probe ran once");
    assert_eq!(probe.sleeps(), 1);

    let snapshot = recorder.calls();
    assert!(
        wait_until(Duration::from_secs(4), || !held.is_sleeping()).await,
        "the probe's sleep ends"
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        recorder.calls(),
        snapshot,
        "nothing is recorded after the probe's sleep ends"
    );
    assert_eq!(probe.calls() - calls_at_arm, 1, "no tick after the abort");
}

/// ITA27 (test 8(h'''), smoke only; the proof is the barrier unit test in `intruder.rs`): a
/// phone arm request (`already_armed`, it ends with `sync_light`) races the shutdown, 200
/// times; the light always ends cleared and is shown once.
#[tokio::test(start_paused = true)]
async fn test_ita27_phone_request_racing_shutdown_smoke() {
    for round in 0..200 {
        let recorder = LightRecorder::new();
        let mut rig = light_rig(
            &recorder,
            IntruderSpec {
                threshold: 1,
                ..IntruderSpec::default()
            },
        )
        .await;
        rig.ready_locked().await;
        rig.typos(1).await;
        assert!(rig.wait_starts(1).await, "round {round}: the alarm rings");
        wait_shows(&rig, &recorder, 1).await;

        let bytes = request_bytes(
            &Via::Tailnet,
            "POST",
            ARM_PATH,
            &[("X-Soos-Action", ARM_ACTION)],
            None,
        );
        let path = rig.h.path.clone();
        let request = tokio::spawn(async move {
            if let Ok(mut stream) = tokio::net::UnixStream::connect(&path).await {
                let _ = stream.write_all(&bytes).await;
                let mut sink = Vec::new();
                let _ = stream.read_to_end(&mut sink).await;
            }
        });
        tokio::task::yield_now().await;
        let tx = rig.h.shutdown.take().unwrap();
        let server = rig.h.server.take().unwrap();
        let _ = tx.send(());
        let served = server.await.expect("serve task not panicked");
        assert!(served.is_ok(), "round {round}: {served:?}");
        let _ = request.await;
        let calls = recorder.calls();
        assert_eq!(
            calls.last(),
            Some(&LightCall::Clear),
            "round {round}: the light ends cleared: {calls:?}"
        );
        assert_eq!(recorder.shows(), 1, "round {round}: {calls:?}");
    }
}

/// ITA27 (test 8(i)): `engine_failed` (5 injected panics) → one clear.
#[tokio::test(start_paused = true)]
async fn test_ita27_engine_failed_clears_once() {
    let recorder = LightRecorder::new();
    let probe = EngineProbe::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            probe: Some(probe.clone()),
            ..IntruderSpec::default()
        },
    )
    .await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    probe.arm_panics(u32::MAX);
    rig.advance(20_000).await;
    rig.quiet().await;
    assert_eq!(probe.panics(), 5, "the engine was given up");
    assert_eq!(rig.status().await["reason"], "engine_failed");
    assert_one_clear_after_the_show(&recorder, "engine_failed");
}

// ---------------------------------------------------------------------------------------
// Test 9 — no show without a ring (ITA27)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 9): a ring start failure never shows (only the start-up clear).
#[tokio::test(start_paused = true)]
async fn test_ita27_start_failure_never_shows() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    *rig.double().start_error.lock().unwrap() = Some(RingError::AudioUnavailable);
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the start was tried");
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(recorder.calls(), vec![LightCall::Clear], "no show");
}

/// ITA27 (test 9): `ring_unavailable` (no `RingRuntime`) never shows.
#[tokio::test(start_paused = true)]
async fn test_ita27_ring_unavailable_never_shows() {
    let recorder = LightRecorder::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            ring: RingMode::Absent,
            ..IntruderSpec::default()
        },
    )
    .await;
    rig.ready_locked().await;
    rig.typos(3).await;
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(rig.status().await["reason"], "ring_unavailable");
    assert_eq!(recorder.calls(), vec![LightCall::Clear], "no show");
}

// ---------------------------------------------------------------------------------------
// Test 10 — a find ring never shows (ITA27, V5)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 10, V5): a find-my ring (owner `Find`) through ticks and attempts never
/// shows; the pre-emption from find to the intruder alarm shows exactly once.
#[tokio::test(start_paused = true)]
async fn test_ita27_find_ring_never_shows_and_preemption_shows_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(rig.double().start_count(), 1, "the find ring");
    rig.ticks(3).await;
    rig.typos(2).await;
    rig.ticks(2).await;
    rig.quiet().await;
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear],
        "a find ring never shows"
    );
    rig.typos(1).await;
    assert!(
        rig.wait_starts(2).await,
        "the alarm pre-empts the find ring"
    );
    wait_shows(&rig, &recorder, 1).await;
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(recorder.shows(), 1, "{:?}", recorder.calls());
    assert!(recorder.after_first_show().is_empty(), "still shown");
}

// ---------------------------------------------------------------------------------------
// Test 11 — re-arm (ITA27)
// ---------------------------------------------------------------------------------------

/// ITA27 (test 11): alarm, end, alarm again → show, clear, show, clear (after the start-up
/// clear).
#[tokio::test(start_paused = true)]
async fn test_ita27_rearm_shows_and_clears_each_time() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await, "a second alarm");
    wait_shows(&rig, &recorder, 2).await;
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    rig.quiet().await;
    let calls = recorder.calls();
    assert_eq!(calls.len(), 5, "{calls:?}");
    let (LightCall::Show(first), LightCall::Show(second)) = (calls[1], calls[3]) else {
        panic!("show, clear, show, clear: {calls:?}");
    };
    assert_eq!(
        calls,
        vec![
            LightCall::Clear,
            LightCall::Show(first),
            LightCall::Clear,
            LightCall::Show(second),
            LightCall::Clear,
        ]
    );
    assert!(second > first, "a fresh start: {calls:?}");
}

// ---------------------------------------------------------------------------------------
// Test 12 — FileLight (ITA27, ITA28)
// ---------------------------------------------------------------------------------------

/// The signal file of a `LightMode::Dir` rig.
fn signal_path(rig: &IntruderRig) -> std::path::PathBuf {
    rig.light_dir.as_ref().unwrap().join(ALARM_SIGNAL_FILE_NAME)
}

fn read_signal(rig: &IntruderRig) -> Option<String> {
    std::fs::read_to_string(signal_path(rig)).ok()
}

/// ITA27 (test 12): `FileLight` in a temp runtime directory: the file content after the
/// start-up clear, the `show` and the final `clear` equals the serialized signals; mode 0600.
#[tokio::test(start_paused = true)]
async fn test_ita27_file_light_writes_the_signal() {
    let rig = start_intruder(IntruderSpec {
        light: LightMode::Dir("run"),
        ..IntruderSpec::default()
    })
    .await;
    let idle = serde_json::to_string(&AlarmSignal::idle()).unwrap();
    assert_eq!(
        read_signal(&rig).as_deref(),
        Some(idle.as_str()),
        "start-up clear"
    );
    rig.ready_locked().await;
    let before_ms = rig.h.clock.now_ms();
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await);
    let path = signal_path(&rig);
    let idle_text = idle.clone();
    assert!(
        rig.wait_real(move || std::fs::read_to_string(&path).is_ok_and(|t| t != idle_text))
            .await,
        "the signal is written"
    );
    let text = read_signal(&rig).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let started = value["started_unix_ms"].as_u64().unwrap();
    assert!(
        before_ms <= started && started <= rig.h.clock.now_ms(),
        "started {started} is the server clock"
    );
    assert_eq!(
        text,
        serde_json::to_string(&AlarmSignal::ringing(started)).unwrap()
    );
    assert_eq!(
        value["until_unix_ms"].as_u64().unwrap(),
        started + ALARM_SIGNAL_TTL_MS
    );
    let meta = std::fs::symlink_metadata(signal_path(&rig)).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), own_uid());

    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_eq!(read_signal(&rig).as_deref(), Some(idle.as_str()), "cleared");
}

/// ITA28 (test 12): a write error (a group-writable runtime directory) gives one rate-gated
/// `intruder alarm light failed` line, and the alarm still rings.
#[tokio::test(start_paused = true)]
async fn test_ita28_light_failure_never_changes_the_alarm() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        light: LightMode::Dir("run"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let idle = serde_json::to_string(&AlarmSignal::idle()).unwrap();
    assert_eq!(
        read_signal(&rig).as_deref(),
        Some(idle.as_str()),
        "the start-up clear succeeded"
    );
    let dir = rig.light_dir.clone().unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o770)).unwrap();
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the alarm still rings");
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 1);
    assert_eq!(rig.status().await["state"], "ringing");
    assert_eq!(
        read_signal(&rig).as_deref(),
        Some(idle.as_str()),
        "nothing written into the group-writable directory"
    );
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm light failed"),
        1,
        "one rate-gated line: {text}"
    );
    for line in text
        .lines()
        .filter(|l| l.contains("intruder alarm light failed"))
    {
        assert!(
            !line.contains(dir.to_string_lossy().as_ref()),
            "no path in the line: {line}"
        );
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
}
