//! End-to-end contract of the intruder alarm engine in `soos-remote::server::serve` (GitHub
//! #743, architect spec `AI/architect_spec_intruder_alarm.md` §1b.6, §1b.8; test contract
//! §1b.11 tests 15 to 24, 26, 27, 29 and 30; matrix ITA6, ITA8, ITA9, ITA10, ITA11, ITA12,
//! ITA15, ITA20).
//!
//! Timing rule F14: a scripted ring double ([`AlarmControl`]) and paused tokio time
//! everywhere; the real `soos-ring` supervisor over the mock sink appears only in test 27.
//! The journal is the scripted follower with the owner host's three-line typo (spec fact F-c);
//! logind is the scripted `MockSource`.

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

use crate::common::harness;

use crate::common::push;

use crate::common::ring;

use crate::common::journal;

use crate::common::intruder;

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;

use harness::*;
use intruder::*;
use journal::*;
use push::*;
use ring::{
    assert_result, capture_logs, count_lines, original, ring_default, ring_stop, INTERNAL_NAME,
};
use soos_intruder::{ALARM_DURATION_S, ALARM_VOLUME_PERCENT};
use soos_remote::{
    ENGINE_PANIC_LIMIT, ENGINE_PANIC_WINDOW_MS, INTRUDER_ATTEMPT_CHANNEL,
    INTRUDER_ENGINE_RESTART_MS, INTRUDER_PATH, INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS,
    INTRUDER_TICK_MS, JOURNAL_IDLE_TICK_MS, PAIR_WINDOW_US, PUSH_ACTIVITY_TOPIC,
};
use soos_ring::{EndReason, Level, RingPhase};

/// ITA8: the constants of the engine (§1b.2).
#[test]
fn test_ita8_engine_constants() {
    assert_eq!(INTRUDER_TICK_MS, 1_000);
    assert_eq!(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS, 5_000);
    assert_eq!(INTRUDER_ATTEMPT_CHANNEL, 32);
    assert_eq!(INTRUDER_ENGINE_RESTART_MS, 1_000);
    assert_eq!(ENGINE_PANIC_LIMIT, 5);
    assert_eq!(ENGINE_PANIC_WINDOW_MS, 60_000);
    assert_eq!(INTRUDER_PATH, "/api/intruder-alarm");
}

/// Harness check (passes before the engine exists): the rig's typos reach the alerts book as
/// live lock-screen failures, so a missing ring below is the engine's doing, not the rig's.
#[tokio::test(start_paused = true)]
async fn test_ita6_harness_typos_reach_the_alerts_book() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(3).await;
    let r = rig.h.get("/api/alerts").await;
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v["state"], "active", "{v}");
    assert_eq!(v["lock_screen"], "monitored", "{v}");
    let lock_screen: u64 = v["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["source"] == "lock_screen" && r["kind"] == "wrong_password")
        .map(|r| r["count"].as_u64().unwrap())
        .sum();
    assert_eq!(lock_screen, 3, "three lock-screen typos recorded: {v}");
}

/// Asserts exactly `n` starts, each at 100 % for 30 s.
fn assert_alarm_starts(rig: &IntruderRig, n: usize) {
    let starts = rig.double().starts();
    assert_eq!(starts.len(), n, "alarm starts: {starts:?}");
    for request in starts {
        assert_eq!(request.volume_percent(), ALARM_VOLUME_PERCENT);
        assert_eq!(
            request.duration(),
            Duration::from_secs(u64::from(ALARM_DURATION_S))
        );
        assert_eq!(
            (request.volume_percent(), request.duration().as_secs()),
            (100, 30)
        );
    }
}

/// Fires the alarm on a ready, locked rig and waits for the start.
async fn trigger(rig: &IntruderRig) {
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the third typo starts the alarm");
}

// ---------------------------------------------------------------------------------------
// Test 15 — end to end (ITA6, ITA8)
// ---------------------------------------------------------------------------------------

/// ITA6/ITA8 (test 15): three F-c typo triples while locked → exactly one start at 100 % for
/// 30 s, with no assertion; the audit line `intruder alarm triggered`.
#[tokio::test(start_paused = true)]
async fn test_ita6_three_typos_while_locked_start_one_alarm() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(2).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0, "two typos do not ring");
    rig.advance(1_000).await;
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the third typo rings");
    rig.ticks(2).await;
    rig.quiet().await;
    assert_alarm_starts(&rig, 1);
    let text = logs.text();
    assert_eq!(count_lines(&text, "intruder alarm triggered"), 1, "{text}");
    assert!(text.contains("intruder alarm ring started"), "{text}");
    for leak in [OWNER, "belzebuth", "volume", "100", "hyprlock"] {
        assert!(
            !text
                .lines()
                .filter(|l| l.contains("intruder alarm"))
                .any(|l| l.contains(leak)),
            "{leak} in an intruder audit line: {text}"
        );
    }
    let s = rig.status().await;
    assert_eq!(s["state"], "ringing");
    assert_eq!(s["armed"], true);
}

/// Test 15: threshold 1 rings on the first typo.
#[tokio::test(start_paused = true)]
async fn test_ita6_threshold_one_rings_on_first_typo() {
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await);
    assert_alarm_starts(&rig, 1);
}

/// Test 15: a disarmed alarm (state file absent or `armed: false`) never rings.
#[tokio::test(start_paused = true)]
async fn test_ita6_disarmed_alarm_never_rings() {
    for armed in [None, Some(false)] {
        let rig = start_intruder(IntruderSpec {
            armed,
            ..IntruderSpec::default()
        })
        .await;
        rig.ready_locked().await;
        rig.typos(4).await;
        rig.quiet().await;
        assert_eq!(rig.double().start_count(), 0, "{armed:?}");
        let s = rig.status().await;
        assert_eq!(s["armed"], false);
        assert_eq!(s["state"], "disarmed");
    }
}

/// Test 15: `intruder_alarm` off → no engine: typos never ring.
#[tokio::test(start_paused = true)]
async fn test_ita6_feature_off_never_rings() {
    let rig = start_intruder(IntruderSpec {
        enabled: false,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0);
}

// ---------------------------------------------------------------------------------------
// Test 16 — class filter (ITA6)
// ---------------------------------------------------------------------------------------

/// ITA6 (test 16): three `sudo`, `login` or `other` failures never ring; three lock-screen
/// typos afterwards ring once (the pipeline works).
#[tokio::test(start_paused = true)]
async fn test_ita6_only_lock_screen_class_counts() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    for i in 0..3_u64 {
        let t = rig.now_us() + i * 10;
        // sudo
        rig.journal
            .push(&pam_unix_line("sudo", OWNER_UID, Some(SUDO_EXE), OWNER, t));
        rig.journal.push(&chkpwd_line(0, OWNER, t + 300));
        // login (gdm worker)
        rig.journal.push(&pam_unix_line(
            "gdm-password",
            0,
            Some(GDM_WORKER_EXE),
            OWNER,
            t + 1_000,
        ));
        // other: a root-side check with no anchor
        rig.journal
            .push(&chkpwd_line(0, OWNER, t + 2_000).without("_COMM"));
        rig.advance(1_000).await;
    }
    rig.flush_attempts().await;
    rig.quiet().await;
    assert_eq!(
        rig.double().start_count(),
        0,
        "no lock-screen class, no ring"
    );
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await);
    assert_alarm_starts(&rig, 1);
}

/// ITA6 (test 16): a `pam_unix(hyprlock:auth)` line from an untrusted `_EXE` never counts.
#[tokio::test(start_paused = true)]
async fn test_ita6_untrusted_exe_never_counts() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    for _ in 0..3 {
        let t = rig.now_us();
        rig.journal.push(&pam_unix_line(
            "hyprlock",
            OWNER_UID,
            Some("/home/sooshost/.local/bin/fake-locker"),
            OWNER,
            t,
        ));
        rig.journal
            .push(&chkpwd_line(0, OWNER, t + 300).without("_COMM"));
        rig.journal.push(&chkpwd_line(OWNER_UID, OWNER, t + 600));
        rig.advance(1_000).await;
    }
    rig.flush_attempts().await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0);
}

/// ITA6 (test 16, D2): two wrong passwords plus one `pam_faillock(hyprlock:auth)` lock-out
/// ring.
#[tokio::test(start_paused = true)]
async fn test_ita6_faillock_lockout_counts() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(2).await;
    let t = rig.now_us();
    rig.journal.push(&faillock_locked_line(
        "hyprlock",
        OWNER_UID,
        Some(&rig.locker),
        OWNER,
        t,
    ));
    rig.flush_attempts().await;
    assert!(
        rig.wait_starts(1).await,
        "the lock-out is the third failure"
    );
    assert_alarm_starts(&rig, 1);
}

/// ITA6 (D1): typos while the session is unlocked never ring (lock screen only while locked).
#[tokio::test(start_paused = true)]
async fn test_ita6_typos_while_unlocked_never_ring() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready().await;
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0);
}

// ---------------------------------------------------------------------------------------
// Test 17 — unlock stops the ring (ITA9)
// ---------------------------------------------------------------------------------------

/// ITA9 (test 17): an unlock during the ring → `stop(Unlocked)` within two ticks; the alarm
/// stays armed and the next lock and typos ring again (the owner was cleared).
#[tokio::test(start_paused = true)]
async fn test_ita9_unlock_stops_ring_within_two_ticks() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    let double = std::sync::Arc::clone(rig.double());
    assert!(
        rig.wait_real(move || !double.stops().is_empty()).await,
        "stopped within two ticks"
    );
    assert_eq!(rig.double().stops(), vec![EndReason::Unlocked]);
    let s = rig.status().await;
    assert_eq!(s["armed"], true);
    assert_eq!(s["state"], "watching");
    rig.h.source.set_locked();
    rig.ticks(1).await;
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await, "re-armed after the unlock stop");
}

// ---------------------------------------------------------------------------------------
// Test 18 — re-arm after the end (ITA10)
// ---------------------------------------------------------------------------------------

/// ITA10 (test 18): the double reports the end after 30 s; three more typos ring again;
/// two more do not.
#[tokio::test(start_paused = true)]
async fn test_ita10_rearm_after_ring_end() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    // Typos during the ring are ignored (D3).
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 1, "busy while ringing");
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    // Part 2b (§2b.9): the flash outlives the siren.
    assert_eq!(rig.status().await["state"], "flashing");
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await, "a second alarm after the end");
    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    rig.typos(2).await;
    rig.quiet().await;
    assert_eq!(
        rig.double().start_count(),
        2,
        "two typos are below the threshold"
    );
    assert!(
        rig.double().stops().is_empty(),
        "the ends were the ring's own"
    );
}

// ---------------------------------------------------------------------------------------
// Test 19 — kill switch (ITA12)
// ---------------------------------------------------------------------------------------

/// ITA12 (test 19): the kill switch present at failure time → no start.
#[tokio::test(start_paused = true)]
async fn test_ita12_kill_switch_present_blocks_start() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.engage_kill_switch();
    rig.ticks(1).await;
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0);
}

/// ITA12 (test 19): the kill switch appearing mid-ring → `stop(KillSwitch)` within a tick.
#[tokio::test(start_paused = true)]
async fn test_ita12_kill_switch_mid_ring_stops() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    rig.engage_kill_switch();
    rig.ticks(1).await;
    let double = std::sync::Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    assert_eq!(rig.double().stops(), vec![EndReason::KillSwitch]);
    assert_eq!(rig.status().await["armed"], true, "still armed");
}

/// ITA12 (test 19, Q7): arming through the state file under the kill switch → armed, not
/// watching, reason `kill_switch`; the release restores watching and typos ring.
#[tokio::test(start_paused = true)]
async fn test_ita12_arm_under_kill_switch_is_visible_and_inert() {
    let rig = start_intruder(IntruderSpec {
        armed: Some(false),
        ..IntruderSpec::default()
    })
    .await;
    rig.engage_kill_switch();
    rig.ready_locked().await;
    rig.set_armed_file(true);
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true);
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "kill_switch");
    rig.release_kill_switch();
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["watching"], true);
    assert_eq!(s["reason"], Value::Null);
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await);
}

// ---------------------------------------------------------------------------------------
// Test 20 — disarm from the state file (ITA9)
// ---------------------------------------------------------------------------------------

/// ITA9 (test 20): a GUI-style write of `armed: false` mid-ring → `stop(Stopped)` within one
/// tick; the status is disarmed; an audit line `intruder alarm disarmed source=pc`.
#[tokio::test(start_paused = true)]
async fn test_ita9_state_file_disarm_mid_ring_stops() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    rig.set_armed_file(false);
    rig.ticks(1).await;
    let double = std::sync::Arc::clone(rig.double());
    assert!(rig.wait_real(move || !double.stops().is_empty()).await);
    assert_eq!(rig.double().stops(), vec![EndReason::Stopped]);
    let s = rig.status().await;
    assert_eq!(s["armed"], false);
    assert_eq!(s["state"], "disarmed");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=pc"),
        1,
        "{text}"
    );
    assert!(text.contains("intruder alarm armed source=pc"), "{text}");
}

// ---------------------------------------------------------------------------------------
// Test 21 — preemption of a find ring (ITA11)
// ---------------------------------------------------------------------------------------

/// ITA11 (test 21, Q5): a find ring playing → the alarm stops it and waits, then starts at
/// 100 %; audit `intruder alarm preempted find ring`.
#[tokio::test(start_paused = true)]
async fn test_ita11_alarm_preempts_find_ring() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(rig.double().start_count(), 1, "the find ring");
    rig.typos(3).await;
    assert!(
        rig.wait_starts(2).await,
        "the alarm starts after the preemption"
    );
    let stops = rig.double().stops();
    assert_eq!(
        stops,
        vec![EndReason::Stopped],
        "the find ring was stopped first"
    );
    let second = rig.double().starts()[1];
    assert_eq!(second.volume_percent(), 100);
    assert_eq!(second.duration(), Duration::from_secs(30));
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm preempted find ring"),
        1
    );
    assert_eq!(rig.status().await["state"], "ringing");
}

/// ITA11 (test 21): a find start during the intruder ring → `409 already_ringing`.
#[tokio::test(start_paused = true)]
async fn test_ita11_find_start_refused_during_alarm() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    assert_result(&ring_default(&rig.h).await, 409, "already_ringing");
    assert_eq!(rig.double().start_count(), 1);
}

// ---------------------------------------------------------------------------------------
// Test 22 — /api/ring/stop during the alarm (ITA10)
// ---------------------------------------------------------------------------------------

/// ITA10 (test 22, D5): `/api/ring/stop` during the alarm ends it; the alarm stays armed and
/// three more typos ring again.
#[tokio::test(start_paused = true)]
async fn test_ita10_ring_stop_route_keeps_alarm_armed() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    let r = ring_stop(&rig.h, &Via::Tailnet).await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true);
    // Part 2b (§2b.9): the flash outlives the siren.
    assert_eq!(s["state"], "flashing");
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await);
}

// ---------------------------------------------------------------------------------------
// Test 23 — ring-end race (ITA11, F10, R5)
// ---------------------------------------------------------------------------------------

/// ITA11 (test 23): between two ticks the alarm ring ends and a find ring starts → the
/// machine sees the end (the owner changed) and never stops the find ring.
#[tokio::test(start_paused = true)]
async fn test_ita11_owner_change_ends_alarm_without_stopping_find() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    trigger(&rig).await;
    rig.double().set_phase(RingPhase::Idle);
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(rig.double().start_count(), 2, "the find ring started");
    rig.ticks(3).await;
    rig.quiet().await;
    assert!(
        rig.double().stops().is_empty(),
        "the find ring is never stopped"
    );
    let s = rig.status().await;
    // Part 2b (§2b.9): the alarm saw its end; the flash outlives the siren.
    assert_eq!(s["state"], "flashing", "the alarm saw its end");
    assert_eq!(s["armed"], true);
}

// ---------------------------------------------------------------------------------------
// Test 24 — no RingRuntime (ITA14, F9)
// ---------------------------------------------------------------------------------------

/// ITA14 (test 24): `ring = true` without a `RingRuntime` → reason `ring_unavailable`; a
/// trigger never panics, pushes `silent: 1` and re-arms.
#[tokio::test(start_paused = true)]
async fn test_ita14_no_ring_runtime_is_visible_and_pushes_silent() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let rig = start_intruder(IntruderSpec {
        ring: RingMode::Absent,
        push: Some(&t),
        ..IntruderSpec::default()
    })
    .await;
    let ua = UaFixture::new(1);
    let view = rig.h.get("/api/push").await;
    assert_eq!(view.json()["state"], "active", "push active");
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(1), &ua)),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ready_locked().await;
    let s = rig.status().await;
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "ring_unavailable");
    rig.typos(3).await;
    rig.advance(10_000).await;
    assert!(rig.serving(), "no panic, serve keeps running");
    let text = logs.text();
    assert_eq!(count_lines(&text, "intruder alarm triggered"), 1, "{text}");
    let notices: Vec<Value> = t
        .calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, &ua))
        .collect();
    assert_eq!(notices.len(), 1, "one activity notice");
    assert_eq!(notices[0]["soos"]["intruder_alarms_silent"], 1);
    assert_eq!(notices[0]["soos"]["intruder_alarms"], 0);
    assert_eq!(
        notices[0]["notification"]["body"],
        "Intruder alarm triggered, but the PC could not ring"
    );
    let s = rig.status().await;
    // Part 2b (§2b.9, QF1): re-armed, and the fire without a siren flashes.
    assert_eq!(s["state"], "flashing", "re-armed");
    assert_eq!(s["count"], 0);
}

/// ITA16 (D6): a ringing alarm pushes `alarms: 1` with the detailed sentence.
#[tokio::test(start_paused = true)]
async fn test_ita16_alarm_pushes_activity_notice() {
    let t = FakeTransport::new();
    let rig = start_intruder(IntruderSpec {
        push: Some(&t),
        ..IntruderSpec::default()
    })
    .await;
    let ua = UaFixture::new(2);
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(2), &ua)),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ready_locked().await;
    trigger(&rig).await;
    rig.advance(10_000).await;
    let notices: Vec<Value> = t
        .calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, &ua))
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["soos"]["intruder_alarms"], 1);
    assert_eq!(
        notices[0]["notification"]["body"],
        "Intruder alarm: the PC rang after wrong passwords on its lock screen"
    );
}

// ---------------------------------------------------------------------------------------
// Test 26 — live sink (ITA15)
// ---------------------------------------------------------------------------------------

/// ITA15 (test 26): with push off, the intruder sink still receives live lock-screen
/// attempts (the alarm rings without push).
#[tokio::test(start_paused = true)]
async fn test_ita15_live_sink_works_without_push() {
    let rig = start_intruder(IntruderSpec::default()).await;
    let view = rig.h.get("/api/push").await;
    assert_ne!(view.json()["state"], "active", "push is off");
    rig.ready_locked().await;
    trigger(&rig).await;
    assert_alarm_starts(&rig, 1);
}

/// ITA15 (test 26): replayed attempts (journal times before the service start) never reach
/// the intruder sink.
#[tokio::test(start_paused = true)]
async fn test_ita15_replayed_attempts_never_reach_the_alarm() {
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        ..IntruderSpec::default()
    })
    .await;
    rig.h.source.set_locked();
    let mut waited = 0;
    while !rig.journal.has_follower() {
        assert!(waited < 10_000);
        rig.advance(50).await;
        waited += 50;
    }
    // The replay: three typos stamped one minute before the start.
    let base = rig.now_us() - 60 * 1_000_000;
    for i in 0..3_u64 {
        let t = base + i * 1_000_000;
        rig.journal.push(&pam_unix_line(
            "hyprlock",
            OWNER_UID,
            Some(&rig.locker),
            OWNER,
            t,
        ));
        rig.journal
            .push(&chkpwd_line(0, OWNER, t + 300).without("_COMM"));
        rig.journal.push(&chkpwd_line(OWNER_UID, OWNER, t + 600));
    }
    rig.flush_attempts().await;
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0, "the replay never rings");
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "a live typo does");
}

// ---------------------------------------------------------------------------------------
// Test 27 — the real supervisor restores the volume (ITA9)
// ---------------------------------------------------------------------------------------

/// ITA9 (test 27): through the real `soos-ring` supervisor (mock audio, manual clock), an
/// intruder start plays at 100 % and an unlock stop restores the previous level and mute.
#[tokio::test(start_paused = true)]
async fn test_ita9_real_supervisor_unlock_restores_volume() {
    let rig = start_intruder(IntruderSpec {
        ring: RingMode::Real,
        ..IntruderSpec::default()
    })
    .await;
    let real = rig.real.as_ref().unwrap();
    assert_eq!(real.mock.level_of(INTERNAL_NAME).unwrap(), original());
    rig.ready_locked().await;
    // Three typos one second apart (the ring is idle, so the manual clock may move).
    for i in 0..3 {
        if i > 0 {
            rig.advance(1_000).await;
        }
        rig.push_typo();
        pump().await;
    }
    // Flush the correlator in small steps. The real supervisor takes real time per start
    // (it fsyncs its restore record) and measures its start deadline on the manual clock,
    // so no clock moves once a start is in flight: wait in real time until it rings.
    let control = std::sync::Arc::clone(rig.control.as_ref().unwrap());
    let flush_ms = PAIR_WINDOW_US / 1_000 + JOURNAL_IDLE_TICK_MS + 500;
    let mut flushed = 0;
    while flushed < flush_ms && control.phase() == RingPhase::Idle {
        rig.advance(250).await;
        flushed += 250;
        // A bounded real-time look for a start in flight (the start runs on a blocking
        // thread) before the clocks move again.
        let looked = std::time::Instant::now();
        while control.phase() == RingPhase::Idle && looked.elapsed() < Duration::from_millis(50) {
            std::thread::sleep(Duration::from_millis(5));
            pump().await;
        }
    }
    let probe = std::sync::Arc::clone(&control);
    assert!(
        rig.wait_real(move || matches!(probe.phase(), RingPhase::Ringing { .. }))
            .await,
        "the real supervisor rings"
    );
    let (level, muted) = real.mock.level_of(INTERNAL_NAME).unwrap();
    assert_eq!(level, Level::Uniform { milli: 1_000 }, "100 %");
    assert!(!muted);
    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    let control = std::sync::Arc::clone(rig.control.as_ref().unwrap());
    assert!(
        rig.wait_real(move || control.phase() == RingPhase::Idle)
            .await,
        "the unlock ends the ring"
    );
    assert_eq!(
        real.mock.level_of(INTERNAL_NAME).unwrap(),
        original(),
        "level and mute restored"
    );
    assert!(real
        .phases
        .0
        .lock()
        .unwrap()
        .contains(&RingPhase::Stopping(EndReason::Unlocked)));
}

// ---------------------------------------------------------------------------------------
// Test 29 — channel overflow (ITA20)
// ---------------------------------------------------------------------------------------

/// ITA20 (test 29): 40 typos in one burst → no panic, exactly one ring, at most one
/// `attempt dropped` line per audit gate.
#[tokio::test(start_paused = true)]
async fn test_ita20_attempt_burst_is_bounded() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let t0 = rig.now_us();
    for i in 0..40_u64 {
        let t = t0 + i * 1_000;
        rig.journal.push(&pam_unix_line(
            "hyprlock",
            OWNER_UID,
            Some(&rig.locker),
            OWNER,
            t,
        ));
        rig.journal
            .push(&chkpwd_line(0, OWNER, t + 300).without("_COMM"));
        rig.journal.push(&chkpwd_line(OWNER_UID, OWNER, t + 600));
    }
    rig.flush_attempts().await;
    assert!(rig.wait_starts(1).await);
    rig.ticks(2).await;
    rig.quiet().await;
    assert!(rig.serving());
    assert_alarm_starts(&rig, 1);
    let dropped = count_lines(&logs.text(), "intruder alarm attempt dropped");
    assert!(dropped <= 1, "{dropped} dropped lines in one gate window");
}

// ---------------------------------------------------------------------------------------
// Test 30 — engine panics (ITA20, F16, R7)
// ---------------------------------------------------------------------------------------

/// ITA20 (test 30): one injected panic → one audit line, a restart after 1 s, the armed
/// state kept, `serve` running; the alarm still rings afterwards.
#[tokio::test(start_paused = true)]
async fn test_ita20_engine_panic_restarts_and_keeps_state() {
    let (logs, _guard) = capture_logs();
    let probe = EngineProbe::new();
    let rig = start_intruder(IntruderSpec {
        probe: Some(probe.clone()),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let before = probe.calls();
    assert!(before > 0, "the probe runs at every engine tick");
    probe.arm_panics(1);
    rig.ticks(1).await;
    assert_eq!(probe.panics(), 1);
    let calls_after_panic = probe.calls();
    rig.advance(INTRUDER_ENGINE_RESTART_MS + INTRUDER_TICK_MS)
        .await;
    assert!(probe.calls() > calls_after_panic, "restarted after 1 s");
    assert!(rig.serving());
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm engine restarted"),
        1
    );
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "the machine state survives");
    assert_ne!(s["reason"], "engine_failed");
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await, "the restarted engine rings");
}

/// ITA20 (test 30, R7): five panics within 60 s → no sixth restart, reason
/// `engine_failed`, one `engine failed` line, `serve` still running.
#[tokio::test(start_paused = true)]
async fn test_ita20_five_panics_in_a_minute_fail_the_engine() {
    let (logs, _guard) = capture_logs();
    let probe = EngineProbe::new();
    let rig = start_intruder(IntruderSpec {
        probe: Some(probe.clone()),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    probe.arm_panics(u32::MAX);
    rig.advance(20_000).await;
    assert_eq!(
        probe.panics(),
        5,
        "exactly five runs before the engine is given up"
    );
    let calls = probe.calls();
    rig.advance(120_000).await;
    assert_eq!(probe.calls(), calls, "no sixth restart");
    assert!(rig.serving(), "serve keeps running (R7)");
    let s = rig.status().await;
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "engine_failed");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm engine failed"),
        1,
        "{text}"
    );
    // The rest of the companion still answers.
    assert_eq!(rig.h.get("/api/status").await.status, 200);
}

/// ITA20 (test 30, R7): four panics within 60 s, then a fifth 61 s after the first → still
/// restarting.
#[tokio::test(start_paused = true)]
async fn test_ita20_panics_outside_the_window_keep_restarting() {
    let probe = EngineProbe::new();
    let rig = start_intruder(IntruderSpec {
        probe: Some(probe.clone()),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    probe.arm_panics(4);
    rig.advance(10_000).await;
    assert_eq!(probe.panics(), 4);
    // The fifth panic comes more than 60 s after the first four.
    rig.advance(ENGINE_PANIC_WINDOW_MS).await;
    probe.arm_panics(1);
    rig.advance(3_000).await;
    assert_eq!(probe.panics(), 5);
    let calls = probe.calls();
    rig.advance(INTRUDER_ENGINE_RESTART_MS + 2 * INTRUDER_TICK_MS)
        .await;
    assert!(probe.calls() > calls, "still restarting");
    let s = rig.status().await;
    assert_ne!(s["reason"], "engine_failed");
    assert!(rig.serving());
    assert_eq!(probe.panics_left.load(Ordering::SeqCst), 0);
}
