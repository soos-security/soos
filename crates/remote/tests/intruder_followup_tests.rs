//! The follow-ups of the 1b candid review in the engine of `soos-remote` (GitHub #743 part 1c,
//! architect spec `AI/architect_spec_intruder_alarm.md` §1c.6 F-2, F-3, F-4 as revised by R4b-3;
//! test contract §1c.8 test 39; matrix ITA25, ITA14 addition).
//!
//! - F-2: a trigger while our own alarm ring is still stopping is never skipped and never a
//!   false "could not ring": the engine waits for the stop (`stop_and_wait` on the blocking
//!   pool, bounded by `STOP_DEADLINE_MS`), then starts. The double refuses a start while busy
//!   (`refuse_while_busy`) and keeps its phase on stop (`idle_on_stop = false`); a helper thread
//!   flips the phase in real time (paused tokio time does not move the blocking-pool wait).
//! - F-3: a disarm by deletion or corruption of the state file is audited
//!   `intruder alarm disarmed source=file`, once per transition.
//! - F-4: the status route refusals (regression tests: they hold by code already).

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

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use harness::*;
use intruder::*;
use push::*;
use ring::{assert_result, capture_logs, count_lines};
use soos_remote::{ACTIVITY_PUSH_MIN_INTERVAL_MS, INTRUDER_PATH, PUSH_ACTIVITY_TOPIC};
use soos_ring::{EndReason, RingControl, RingPhase, STOP_DEADLINE_MS};

// ---------------------------------------------------------------------------------------
// F-2 — our own stopping ring is waited for (ITA25)
// ---------------------------------------------------------------------------------------

/// A threshold-1 rig with push subscribed (to observe silent notices).
async fn f2_rig(t: &FakeTransport, ua: &UaFixture) -> IntruderRig {
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        push: Some(t),
        ..IntruderSpec::default()
    })
    .await;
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
    rig
}

/// The F-2 situation (R4b-3): armed, locked, threshold 1; our own alarm ring is still
/// `Stopping` with owner `Intruder` while the machine watches again (a GUI-style disarm and
/// re-arm through the state file); the double keeps its phase on stop (`idle_on_stop = false`)
/// and refuses a start while busy (`refuse_while_busy`).
async fn own_ring_stopping(rig: &IntruderRig) {
    rig.ready_locked().await;
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the first alarm rings");
    let double = Arc::clone(rig.double());
    double.idle_on_stop.store(false, Ordering::SeqCst);
    double.refuse_while_busy.store(true, Ordering::SeqCst);
    rig.set_armed_file(false);
    rig.ticks(1).await;
    let d = Arc::clone(&double);
    assert!(rig.wait_real(move || d.stops().len() == 1).await);
    double.set_phase(RingPhase::Stopping(EndReason::Stopped));
    rig.set_armed_file(true);
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["state"], "watching", "{s}");
}

/// The decrypted activity notices that carry a silent alarm count.
fn silent_notices(t: &FakeTransport, ua: &UaFixture) -> usize {
    t.calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, ua))
        .filter(|v: &Value| v["soos"]["intruder_alarms_silent"].as_u64().unwrap_or(0) > 0)
        .count()
}

/// ITA25 (F-2): a lock-screen failure while our own alarm ring is still stopping → the engine
/// waits for the stop, then starts a second alarm at 100 %: the machine reaches `Ringing`, no
/// `intruder alarm ring failed` line, no silent push.
#[tokio::test(start_paused = true)]
async fn test_ita25_trigger_waits_for_our_own_stopping_ring() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let ua = UaFixture::new(1);
    let rig = f2_rig(&t, &ua).await;
    own_ring_stopping(&rig).await;
    let double = Arc::clone(rig.double());
    // The trigger asks our own ring to stop (the double's second stop) and waits on the
    // blocking pool; only then does the helper thread end the ring, 50 ms later in real time.
    rig.push_typo();
    let mut waiting = false;
    for _ in 0..80 {
        rig.advance(100).await;
        if double.stops().len() >= 2 {
            waiting = true;
            break;
        }
    }
    assert!(
        waiting,
        "the trigger stops and waits for our own ring: {:?}",
        double.stops()
    );
    let helper = {
        let double = Arc::clone(&double);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            double.set_phase(RingPhase::Idle);
        })
    };
    let d = Arc::clone(&double);
    assert!(
        rig.wait_real(move || d.start_count() >= 2 && d.phase() != RingPhase::Idle)
            .await,
        "a second start: {:?}",
        double.starts()
    );
    helper.join().unwrap();
    rig.ticks(2).await;
    rig.quiet().await;
    let starts = double.starts();
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert_eq!(starts[1].volume_percent(), 100);
    assert_eq!(starts[1].duration(), Duration::from_secs(30));
    assert!(
        matches!(double.phase(), RingPhase::Ringing { .. }),
        "{:?}",
        double.phase()
    );
    let s = rig.status().await;
    assert_eq!(s["state"], "ringing", "the machine reached Ringing: {s}");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm ring failed"),
        0,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm ring started"),
        2,
        "{text}"
    );
    rig.advance(10_000).await;
    assert_eq!(silent_notices(&t, &ua), 0, "no silent push");
}

/// ITA25 (F-2 variant, the one bounded real-time test): our own ring never goes `Idle` → after
/// `STOP_DEADLINE_MS` the start fails truthfully: one `ring failed` line, one silent push, and
/// the machine back to `Watching` (never stuck `Triggered`). The engine asked the ring to stop
/// first (a second stop of the double).
#[tokio::test(start_paused = true)]
async fn test_ita25_trigger_reports_failure_when_our_ring_never_stops() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let ua = UaFixture::new(1);
    let rig = f2_rig(&t, &ua).await;
    own_ring_stopping(&rig).await;
    let started = std::time::Instant::now();
    rig.typos(1).await;
    let capture = logs.clone();
    assert!(
        rig.wait_real(move || count_lines(&capture.text(), "intruder alarm ring failed") >= 1)
            .await,
        "the start fails after the bounded wait"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(STOP_DEADLINE_MS),
        "the engine waited for the stop: {:?}",
        started.elapsed()
    );
    assert_eq!(
        rig.double().stops().len(),
        2,
        "the engine asked our own ring to stop: {:?}",
        rig.double().stops()
    );
    rig.ticks(2).await;
    rig.advance(10_000).await;
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm ring failed"),
        1,
        "{text}"
    );
    let s = rig.status().await;
    assert_eq!(s["state"], "watching", "never stuck Triggered: {s}");
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["count"], 0, "{s}");
    // Activity pushes keep ACTIVITY_PUSH_MIN_INTERVAL_MS between them: the silent notice
    // queued after the first alarm's push leaves only once that interval has passed.
    rig.advance(ACTIVITY_PUSH_MIN_INTERVAL_MS + 10_000).await;
    assert_eq!(silent_notices(&t, &ua), 1, "one silent push");
}

// ---------------------------------------------------------------------------------------
// F-3 — disarm by deletion or corruption is audited (ITA25)
// ---------------------------------------------------------------------------------------

/// ITA25 (F-3): deleting the state file while armed disarms with exactly one
/// `intruder alarm disarmed source=file` line over five ticks; re-creating it `armed: true`
/// gives one more `armed source=pc` line.
#[tokio::test(start_paused = true)]
async fn test_ita25_state_file_deletion_is_audited_once() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], true);
    let armed_before = count_lines(&logs.text(), "intruder alarm armed source=pc");
    std::fs::remove_file(&rig.state_path).unwrap();
    rig.ticks(5).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=file"),
        1,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm state unreadable"),
        0,
        "a missing file is not unreadable: {text}"
    );
    for line in text
        .lines()
        .filter(|l| l.contains("intruder alarm disarmed source=file"))
    {
        assert!(line.contains("INFO"), "{line}");
        assert!(
            line.trim_end()
                .ends_with("intruder alarm disarmed source=file"),
            "no field: {line}"
        );
    }
    rig.set_armed_file(true);
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true);
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm armed source=pc"),
        armed_before + 1,
        "{}",
        logs.text()
    );
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm disarmed source=file"),
        1
    );
}

/// ITA25 (F-3): corrupting the state file while armed disarms with one `state unreadable` line
/// and one `disarmed source=file` line.
#[tokio::test(start_paused = true)]
async fn test_ita25_state_file_corruption_is_audited_once() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], true);
    // Same owner and mode 0600 (`fs::write` keeps the mode): only the content is bad.
    std::fs::write(&rig.state_path, b"{not json").unwrap();
    rig.ticks(5).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
    assert_eq!(s["state_file"], "unreadable", "{s}");
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm state unreadable"),
        1,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=file"),
        1,
        "{text}"
    );
}

/// ITA25 (F-3): a readable `armed: false` keeps its `source=pc` line, never `source=file`.
#[tokio::test(start_paused = true)]
async fn test_ita25_readable_disarm_keeps_its_source() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.set_armed_file(false);
    rig.ticks(3).await;
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=pc"),
        1,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=file"),
        0,
        "{text}"
    );
}

// ---------------------------------------------------------------------------------------
// F-4 — status refusals (ITA14 addition; regression tests)
// ---------------------------------------------------------------------------------------

/// ITA14 (F-4, regression): a Funnel caller without a web session gets `403 login_required`
/// on the status route.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_over_funnel_needs_a_session() {
    let rig = start_intruder(IntruderSpec {
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let r = rig
        .h
        .get_via(&Via::funnel("203.0.113.10"), INTRUDER_PATH)
        .await;
    assert_result(&r, 403, "login_required");
}

/// ITA14 (F-4, regression): `POST` on the status route is `405` with `Allow: GET, HEAD`.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_post_is_405() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let r = rig
        .h
        .send(&Via::Tailnet, "POST", INTRUDER_PATH, &[], None)
        .await;
    assert_eq!(r.status, 405, "{}", r.result_or_body());
    assert_eq!(r.header("allow"), Some("GET, HEAD"));
}
