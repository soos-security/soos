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

use crate::common::passkey;

use crate::common::harness;

use crate::common::ring;

use crate::common::intruder;

use crate::common::push;

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use harness::*;
use intruder::*;
use passkey::own_uid;
use push::*;
use ring::{assert_result, capture_logs, count_lines, ring_default, ring_stop};
use soos_intruder::alarm_signal::{AlarmSignal, ALARM_SIGNAL_FILE_NAME, ALARM_SIGNAL_TTL_MS};
use soos_remote::{
    ACTIVITY_PUSH_MIN_INTERVAL_MS, INTRUDER_TICK_MS, JOURNAL_IDLE_TICK_MS, PAIR_WINDOW_US,
    PUSH_ACTIVITY_TOPIC,
};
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

/// The fixed audit line of the end of a flash (spec §2b.4).
const FLASH_ENDED: &str = "intruder alarm flash ended";

/// The siren times out: 30 s pass and the double goes `Idle`; the engine sees the end.
async fn siren_times_out(rig: &IntruderRig) {
    rig.advance(30_000).await;
    if let Some(double) = rig.double.as_ref() {
        double.set_phase(RingPhase::Idle);
    }
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(2).await;
}

/// Exactly one show and no clear after it: the flash is on.
fn assert_flash_on(recorder: &LightRecorder, path: &str) {
    assert_eq!(
        recorder.shows(),
        1,
        "{path}: one show: {:?}",
        recorder.calls()
    );
    assert!(
        recorder.after_first_show().is_empty(),
        "{path}: no clear after the show: {:?}",
        recorder.calls()
    );
}

/// Subscribes one Web Push endpoint (to observe the alarm notices).
async fn subscribe(rig: &IntruderRig, ua: &UaFixture) {
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(1), ua)),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
}

/// The sum of a numeric `soos` field over the decrypted activity notices.
fn notice_sum(t: &FakeTransport, ua: &UaFixture, field: &str) -> u64 {
    t.calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, ua))
        .map(|v: serde_json::Value| v["soos"][field].as_u64().unwrap_or(0))
        .sum()
}

/// The silent ("could not ring") alarms announced so far.
fn silent_notices(t: &FakeTransport, ua: &UaFixture) -> u64 {
    notice_sum(t, ua, "intruder_alarms_silent")
}

/// The rung alarms announced so far.
fn alarm_notices(t: &FakeTransport, ua: &UaFixture) -> u64 {
    notice_sum(t, ua, "intruder_alarms")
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

/// ITA31 (Part 2b test 10; migrated from `test_ita27_timeout_clears_once`, §2b.9): the flash
/// outlives the siren: the ring times out (the double goes `Idle`) → **no** clear and status
/// `state: "flashing"`; an observed unlock → exactly one clear and one `flash ended` line.
#[tokio::test(start_paused = true)]
async fn test_ita31_timeout_keeps_the_flash_until_unlock() {
    let (logs, _guard) = capture_logs();
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    siren_times_out(&rig).await;
    assert_flash_on(&recorder, "after the siren timeout");
    let s = rig.status().await;
    assert_eq!(s["state"], "flashing", "{s}");
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(
        count_lines(&logs.text(), FLASH_ENDED),
        0,
        "the flash goes on"
    );

    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(1).await;
    assert_one_clear_after_the_show(&recorder, "unlock after the siren");
    let text = logs.text();
    assert_eq!(count_lines(&text, FLASH_ENDED), 1, "{text}");
    assert_eq!(rig.status().await["state"], "watching");
}

/// ITA31 (Part 2b test 11; migrated from `test_ita27_ring_stop_route_clears_once`, §2b.9):
/// `/api/ring/stop` ends the siren, not the flash; a GUI disarm through the state file then
/// clears it once.
#[tokio::test(start_paused = true)]
async fn test_ita31_ring_stop_keeps_the_flash_until_file_disarm() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let r = ring_stop(&rig.h, &Via::Tailnet).await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(2).await;
    assert_flash_on(&recorder, "after /api/ring/stop");
    assert_eq!(rig.status().await["state"], "flashing");

    rig.set_armed_file(false);
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(1).await;
    assert_one_clear_after_the_show(&recorder, "file disarm after /api/ring/stop");
    assert_eq!(rig.status().await["state"], "disarmed");
}

/// ITA31 (Part 2b test 11): the same flash after `/api/ring/stop`, ended by the phone disarm
/// (passkey): one clear, already recorded when the disarm answers; `stopped` is absent (no
/// siren played any more), and the PC stays locked.
#[tokio::test(start_paused = true)]
async fn test_ita31_ring_stop_keeps_the_flash_until_phone_disarm() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let r = ring_stop(&rig.h, &Via::Tailnet).await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ticks(2).await;
    rig.quiet().await;
    assert_flash_on(&recorder, "after /api/ring/stop");

    let r = rig.disarm_now(&Via::Tailnet).await;
    assert_result(&r, 200, "disarmed");
    assert_ne!(
        r.json()["stopped"],
        true,
        "no siren was stopped by the disarm"
    );
    assert_one_clear_after_the_show(&recorder, "phone disarm after /api/ring/stop");
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "phone disarm after /api/ring/stop");
    assert!(
        rig.h.source.unlock_ids().is_empty(),
        "disarming never unlocks the PC"
    );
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

/// ITA31 (Part 2b test 15b, QF1; migrated from `test_ita27_start_failure_never_shows`,
/// §2b.9): a ring start failure still flashes: exactly one show, the `ring failed` line and
/// the silent push unchanged, status `flashing`, heartbeats, and one clear at the disarm.
#[tokio::test(start_paused = true)]
async fn test_ita31_start_failure_still_flashes_until_disarm() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let ua = UaFixture::new(1);
    let recorder = LightRecorder::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            push: Some(&t),
            ..IntruderSpec::default()
        },
    )
    .await;
    subscribe(&rig, &ua).await;
    rig.ready_locked().await;
    *rig.double().start_error.lock().unwrap() = Some(RingError::AudioUnavailable);
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the start was tried");
    rig.ticks(3).await;
    rig.quiet().await;
    assert_flash_on(&recorder, "start failure");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm ring failed"),
        1,
        "{text}"
    );
    assert_eq!(rig.status().await["state"], "flashing");

    rig.advance(25_000).await;
    rig.quiet().await;
    assert!(
        recorder.refreshes().len() >= 2,
        "heartbeats while flashing without a siren: {:?}",
        recorder.refreshes()
    );
    assert_flash_on(&recorder, "25 s later");
    assert_eq!(silent_notices(&t, &ua), 1, "one silent push");
    assert_eq!(alarm_notices(&t, &ua), 0, "no rang notice");

    rig.set_armed_file(false);
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(1).await;
    assert_one_clear_after_the_show(&recorder, "disarm after a start failure");
    assert_eq!(rig.double().start_count(), 1);
}

/// ITA31 (Part 2b test 15b, QF1; migrated from `test_ita27_ring_unavailable_never_shows`,
/// §2b.9): `ring_unavailable` (no `RingRuntime`) still flashes: one show, the reason and the
/// `ring failed` line kept, status `flashing`; an observed unlock then clears once.
#[tokio::test(start_paused = true)]
async fn test_ita31_ring_unavailable_still_flashes_until_unlock() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let ua = UaFixture::new(1);
    let recorder = LightRecorder::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            ring: RingMode::Absent,
            push: Some(&t),
            ..IntruderSpec::default()
        },
    )
    .await;
    subscribe(&rig, &ua).await;
    rig.ready_locked().await;
    rig.typos(3).await;
    rig.ticks(3).await;
    rig.quiet().await;
    let s = rig.status().await;
    assert_eq!(s["reason"], "ring_unavailable", "{s}");
    assert_eq!(s["state"], "flashing", "{s}");
    assert_flash_on(&recorder, "ring unavailable");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm ring failed"),
        1,
        "{text}"
    );

    rig.advance(25_000).await;
    rig.quiet().await;
    assert!(
        recorder.refreshes().len() >= 2,
        "heartbeats while flashing without a ring runtime: {:?}",
        recorder.refreshes()
    );
    assert_eq!(silent_notices(&t, &ua), 1, "one silent push");

    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    rig.quiet().await;
    rig.ticks(1).await;
    assert_one_clear_after_the_show(&recorder, "unlock after ring_unavailable");
    assert_eq!(count_lines(&logs.text(), FLASH_ENDED), 1);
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

/// ITA32 (Part 2b test 13; migrated from `test_ita27_rearm_shows_and_clears_each_time`,
/// §2b.9): alarm, siren end, three failures, a second siren, its end → exactly one show in
/// total and no clear in between (the flash is continuous), and one push notice per siren.
#[tokio::test(start_paused = true)]
async fn test_ita32_rearm_while_flashing_keeps_one_continuous_flash() {
    let t = FakeTransport::new();
    let ua = UaFixture::new(1);
    let recorder = LightRecorder::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            push: Some(&t),
            ..IntruderSpec::default()
        },
    )
    .await;
    subscribe(&rig, &ua).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let LightCall::Show(first) = recorder.calls()[1] else {
        panic!("clear, show: {:?}", recorder.calls());
    };
    siren_times_out(&rig).await;
    assert_flash_on(&recorder, "between the sirens");
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await, "a second alarm while flashing");
    rig.ticks(2).await;
    rig.quiet().await;
    assert_eq!(rig.status().await["state"], "ringing");
    siren_times_out(&rig).await;
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear, LightCall::Show(first)],
        "one show in total, no clear in between"
    );
    assert_eq!(rig.status().await["state"], "flashing");
    rig.advance(ACTIVITY_PUSH_MIN_INTERVAL_MS + 10_000).await;
    rig.quiet().await;
    assert_eq!(alarm_notices(&t, &ua), 2, "one alarm notice per siren");
    assert_eq!(silent_notices(&t, &ua), 0);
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

/// ITA33 (Part 2b test 16; migrated from `test_ita27_file_light_writes_the_signal`, §2b.9):
/// `FileLight` in a temp runtime directory writes the v2 content: idle after the start-up
/// clear; `flashing(since, since)` at the show; after a heartbeat the file read back has
/// `refreshed_unix_ms` the refresh time, `since` unchanged and `until = refreshed + 35000`;
/// the siren end leaves it flashing; the disarm writes the idle form; mode 0600.
#[tokio::test(start_paused = true)]
async fn test_ita33_file_light_writes_the_v2_signal() {
    let rig = start_intruder(IntruderSpec {
        light: LightMode::Dir("run"),
        ..IntruderSpec::default()
    })
    .await;
    let idle = serde_json::to_string(&AlarmSignal::idle()).unwrap();
    assert_eq!(
        idle,
        r#"{"v":2,"flash":false,"since_unix_ms":0,"refreshed_unix_ms":0,"until_unix_ms":0}"#
    );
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
    let since = value["since_unix_ms"].as_u64().unwrap();
    assert!(
        before_ms <= since && since <= rig.h.clock.now_ms(),
        "since {since} is the server clock"
    );
    assert_eq!(value["v"], 2, "{text}");
    assert_eq!(value["flash"], true, "{text}");
    assert_eq!(value["refreshed_unix_ms"].as_u64(), Some(since), "{text}");
    assert_eq!(
        text,
        serde_json::to_string(&AlarmSignal::flashing(since, since)).unwrap()
    );
    assert_eq!(
        value["until_unix_ms"].as_u64().unwrap(),
        since + ALARM_SIGNAL_TTL_MS
    );
    let meta = std::fs::symlink_metadata(signal_path(&rig)).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), own_uid());

    // The siren ends; the flash and its heartbeats go on.
    siren_times_out(&rig).await;
    rig.advance(12_000).await;
    rig.quiet().await;
    let now_ms = rig.h.clock.now_ms();
    let text = read_signal(&rig).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["v"], 2, "still flashing after the siren: {text}");
    assert_eq!(
        value["flash"], true,
        "still flashing after the siren: {text}"
    );
    assert_eq!(
        value["since_unix_ms"].as_u64(),
        Some(since),
        "since unchanged"
    );
    let refreshed = value["refreshed_unix_ms"].as_u64().unwrap();
    assert!(
        refreshed >= since + 10_000 && refreshed + 11_000 >= now_ms && refreshed <= now_ms,
        "refreshed {refreshed} is the last heartbeat (since {since}, now {now_ms})"
    );
    assert_eq!(
        value["until_unix_ms"].as_u64(),
        Some(refreshed + 35_000),
        "until = refreshed + 35000"
    );
    assert_eq!(
        text,
        serde_json::to_string(&AlarmSignal::flashing(since, refreshed)).unwrap()
    );
    let meta = std::fs::symlink_metadata(signal_path(&rig)).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);

    rig.set_armed_file(false);
    rig.ticks(2).await;
    rig.quiet().await;
    assert_eq!(
        read_signal(&rig).as_deref(),
        Some(idle.as_str()),
        "cleared by the disarm"
    );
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

// ---------------------------------------------------------------------------------------
// Part 2b — heartbeat, find ring, engine_failed (spec §2b.4, §2b.7 tests 12, 14, 16b)
// ---------------------------------------------------------------------------------------

/// The `since` of the one recorded show.
fn shown_since(recorder: &LightRecorder) -> u64 {
    recorder
        .calls()
        .into_iter()
        .find_map(|c| match c {
            LightCall::Show(since) => Some(since),
            LightCall::Clear => None,
        })
        .expect("a show")
}

/// ITA33 (Part 2b test 12): while flashing, a heartbeat every 10 to 11 s over 60 s of paused
/// time (5 or 6 refreshes, across the siren end), each with the `since` of the show; the
/// refreshes never appear in `calls()`, `shows()` or `clears()`.
#[tokio::test(start_paused = true)]
async fn test_ita33_heartbeat_every_ten_seconds_while_flashing() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    let since = shown_since(&recorder);
    let show_at = recorder
        .records()
        .iter()
        .find(|r| matches!(r.call, LightCall::Show(_)))
        .unwrap()
        .clock_ms;
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.advance(30_000).await;
    rig.quiet().await;

    let refreshes = recorder.refreshes();
    assert!(
        (5..=6).contains(&refreshes.len()),
        "5 or 6 refreshes over 60 s: {refreshes:?}"
    );
    let mut previous = show_at;
    for (s, now) in &refreshes {
        assert_eq!(
            *s, since,
            "every refresh carries the show's since: {refreshes:?}"
        );
        let gap = now - previous;
        assert!(
            (10_000..=11_000).contains(&gap),
            "a refresh 10 to 11 s after the previous one ({gap} ms): {refreshes:?}"
        );
        previous = *now;
    }
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear, LightCall::Show(since)],
        "refreshes are not shows or clears"
    );
    assert_eq!((recorder.shows(), recorder.clears()), (1, 1));
}

/// ITA33 (Part 2b test 12): a backward wall clock step while flashing triggers an immediate
/// refresh (at the next sync), and only one.
#[tokio::test(start_paused = true)]
async fn test_ita33_backward_clock_step_refreshes_at_once() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    siren_times_out(&rig).await;
    rig.advance(15_000).await;
    rig.quiet().await;
    let before = recorder.refreshes();
    let last = before.last().copied().expect("heartbeats while flashing").1;
    rig.h.clock.shift_ms(-30_000);
    rig.ticks(1).await;
    rig.quiet().await;
    let after = recorder.refreshes();
    assert_eq!(
        after.len(),
        before.len() + 1,
        "one immediate refresh after the backward step: {after:?}"
    );
    let (_, stepped) = *after.last().unwrap();
    assert!(
        stepped < last,
        "the refresh carries the stepped-back clock: {after:?}"
    );
    rig.ticks(1).await;
    rig.quiet().await;
    assert_eq!(
        recorder.refreshes().len(),
        after.len(),
        "no second refresh on the next tick"
    );
    assert_flash_on(&recorder, "backward clock step");
}

/// ITA33 (Part 2b test 12): no refresh while not flashing: disarmed; armed and idle; after a
/// clear.
#[tokio::test(start_paused = true)]
async fn test_ita33_no_heartbeat_while_not_flashing() {
    // Disarmed.
    let recorder = LightRecorder::new();
    let rig = light_rig(
        &recorder,
        IntruderSpec {
            armed: Some(false),
            ..IntruderSpec::default()
        },
    )
    .await;
    rig.ready_locked().await;
    rig.advance(30_000).await;
    rig.quiet().await;
    assert!(
        recorder.refreshes().is_empty(),
        "disarmed: {:?}",
        recorder.refreshes()
    );

    // Armed and idle.
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(2).await;
    rig.advance(30_000).await;
    rig.quiet().await;
    assert!(
        recorder.refreshes().is_empty(),
        "armed, idle: {:?}",
        recorder.refreshes()
    );
    assert_eq!(recorder.calls(), vec![LightCall::Clear]);

    // After a clear.
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    siren_times_out(&rig).await;
    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    rig.quiet().await;
    assert_one_clear_after_the_show(&recorder, "unlock");
    let at_clear = recorder.refreshes().len();
    rig.advance(30_000).await;
    rig.quiet().await;
    assert_eq!(
        recorder.refreshes().len(),
        at_clear,
        "no refresh after the clear: {:?}",
        recorder.refreshes()
    );
}

/// ITA33/ITA35 (Part 2b tests 12 and 14): a find ring alone (owner `Find`, no fire) over
/// 30 s never shows and never refreshes.
#[tokio::test(start_paused = true)]
async fn test_ita35_find_ring_alone_never_shows_or_refreshes() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(rig.double().start_count(), 1, "the find ring");
    rig.advance(30_000).await;
    rig.quiet().await;
    assert_eq!(
        recorder.calls(),
        vec![LightCall::Clear],
        "a find ring never starts the flash"
    );
    assert!(
        recorder.refreshes().is_empty(),
        "no heartbeat during a find ring alone: {:?}",
        recorder.refreshes()
    );
    assert_eq!(rig.status().await["state"], "watching");
}

/// ITA35 (Part 2b test 14): a find ring started while an earlier alarm still flashes leaves
/// the flash on (no clear), during the find ring and after it ends; heartbeats go on.
#[tokio::test(start_paused = true)]
async fn test_ita35_find_ring_while_flashing_keeps_the_flash() {
    let recorder = LightRecorder::new();
    let rig = light_rig(&recorder, IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig, &recorder).await;
    siren_times_out(&rig).await;
    assert_flash_on(&recorder, "before the find ring");
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(rig.double().start_count(), 2, "the find ring started");
    let at_find = recorder.refreshes().len();
    rig.ticks(3).await;
    rig.quiet().await;
    assert_flash_on(&recorder, "during the find ring");
    rig.advance(15_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(3).await;
    rig.quiet().await;
    assert_flash_on(&recorder, "after the find ring");
    assert!(
        recorder.refreshes().len() > at_find,
        "heartbeats go on during the find ring: {:?}",
        recorder.refreshes()
    );
    assert!(
        rig.double().stops().is_empty(),
        "the find ring is never stopped"
    );
}

/// ITA34 (Part 2b test 16b, Revision 8): `engine_failed` while flashing (5 injected panics
/// after the siren ended): status `state` is `"watching"` with reason `engine_failed`, never
/// `"flashing"`; the light records exactly one clear after the show. The phone card renders
/// the `engine_failed` reason text from that document (§1c.7 mapping).
#[tokio::test(start_paused = true)]
async fn test_ita34_engine_failed_while_flashing_is_never_flashing() {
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
    siren_times_out(&rig).await;
    assert_flash_on(&recorder, "flashing before the failure");
    assert_eq!(rig.status().await["state"], "flashing");
    probe.arm_panics(u32::MAX);
    rig.advance(20_000).await;
    rig.quiet().await;
    assert_eq!(probe.panics(), 5, "the engine was given up");
    let s = rig.status().await;
    assert_eq!(s["reason"], "engine_failed", "{s}");
    assert_eq!(
        s["state"], "watching",
        "engine_failed is never flashing: {s}"
    );
    assert_eq!(s["watching"], false, "{s}");
    assert_one_clear_after_the_show(&recorder, "engine_failed while flashing");
}
