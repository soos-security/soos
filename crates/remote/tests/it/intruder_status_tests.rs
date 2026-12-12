//! The status route `GET|HEAD /api/intruder-alarm` (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.5 F7, §1b.7; test contract §1b.11 tests 4, 24
//! and 25; matrix ITA13, ITA14).
//!
//! Reasons when `watching` is false while armed, first match wins: `engine_failed`,
//! `kill_switch`, `ring_unavailable`, `alerts_unavailable`, `alerts_starting`,
//! `lock_screen_not_monitored`, `lock_state_not_reported`. Same deterministic rig as
//! `intruder_engine_tests.rs`.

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

use crate::common::ring;

use crate::common::journal;

use crate::common::intruder;

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::{json, Value};

use harness::*;
use intruder::*;
use ring::{assert_result, capture_logs, count_lines};
use soos_remote::journal::JournalError;
use soos_remote::INTRUDER_PATH;
use soos_ring::RingPhase;

/// The armed, locked, monitored, active baseline: watching.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_watching_baseline() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let s = rig.status().await;
    assert_eq!(
        s,
        json!({
            "enabled": true, "armed": true, "watching": true, "reason": null,
            "state": "watching", "count": 0, "threshold": 3,
            "remaining_s": null, "state_file": "ok"
        })
    );
}

/// ITA14 (test 25): `intruder_alarm` off → the fixed disabled document with the threshold.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_feature_off_document() {
    let rig = start_intruder(IntruderSpec {
        enabled: false,
        threshold: 5,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_eq!(
        rig.status().await,
        json!({
            "enabled": false, "armed": false, "watching": false, "reason": null,
            "state": "disarmed", "count": 0, "threshold": 5,
            "remaining_s": null, "state_file": "ok"
        }),
        "the state file says armed, the feature is off"
    );
}

/// ITA14 (test 25): count and threshold follow the machine; `remaining_s` only while ringing,
/// rounded up.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_count_threshold_and_remaining() {
    let rig = start_intruder(IntruderSpec {
        threshold: 4,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.typos(2).await;
    let s = rig.status().await;
    assert_eq!(
        (s["count"].clone(), s["threshold"].clone()),
        (json!(2), json!(4))
    );
    assert_eq!(s["state"], "watching");
    assert_eq!(s["remaining_s"], Value::Null);
    rig.typos(2).await;
    assert!(rig.wait_starts(1).await);
    rig.double().set_phase(RingPhase::Ringing {
        remaining: Duration::from_millis(29_200),
    });
    rig.ticks(1).await;
    let s = rig.status().await;
    assert_eq!(s["state"], "ringing");
    assert_eq!(s["remaining_s"], 30, "29.2 s rounds up");
    assert_eq!(s["count"], 0);
}

/// ITA14 (test 25): `kill_switch` wins over `ring_unavailable`.
#[tokio::test(start_paused = true)]
async fn test_ita14_reason_kill_switch_before_ring_unavailable() {
    let rig = start_intruder(IntruderSpec {
        ring: RingMode::Absent,
        ..IntruderSpec::default()
    })
    .await;
    rig.engage_kill_switch();
    rig.ready_locked().await;
    let s = rig.status().await;
    assert_eq!(
        (s["watching"].clone(), s["reason"].clone()),
        (json!(false), json!("kill_switch"))
    );
    rig.release_kill_switch();
    rig.ticks(2).await;
    assert_eq!(rig.status().await["reason"], "ring_unavailable");
}

/// ITA14 (test 25): `ring_unavailable` wins over `alerts_unavailable`.
#[tokio::test(start_paused = true)]
async fn test_ita14_reason_ring_unavailable_before_alerts_unavailable() {
    let journal = journal::ScriptedJournal::new();
    journal.set_probe(Err(JournalError::NoAccess));
    let rig = start_intruder(IntruderSpec {
        ring: RingMode::Absent,
        journal,
        ..IntruderSpec::default()
    })
    .await;
    rig.advance(5_000).await;
    rig.h.source.set_locked();
    rig.ticks(2).await;
    assert_eq!(rig.status().await["reason"], "ring_unavailable");
}

/// ITA14 (test 25): `alerts_unavailable` wins over `lock_screen_not_monitored`.
#[tokio::test(start_paused = true)]
async fn test_ita14_reason_alerts_unavailable_before_not_monitored() {
    let journal = journal::ScriptedJournal::new();
    journal.set_probe(Err(JournalError::NoAccess));
    let rig = start_intruder(IntruderSpec {
        journal,
        programs: Some(vec!["/nonexistent/soos-locker".to_string()]),
        ..IntruderSpec::default()
    })
    .await;
    rig.advance(5_000).await;
    rig.h.source.set_locked();
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "alerts_unavailable");
}

/// ITA14 (test 25): `alerts_starting` before the first catch-up wins over
/// `lock_screen_not_monitored`, which follows once the alerts are active.
#[tokio::test(start_paused = true)]
async fn test_ita14_reason_alerts_starting_then_not_monitored() {
    let rig = start_intruder(IntruderSpec {
        programs: Some(vec!["/nonexistent/soos-locker".to_string()]),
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
    // One engine tick reads the state file; the first idle tick (2 s) has not come yet.
    rig.advance(1_100).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true);
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "alerts_starting");
    rig.ready().await;
    let s = rig.status().await;
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "lock_screen_not_monitored");
}

/// ITA14 (tests 4 and 25, F7): a lock-screen typo while logind says unlocked →
/// `lock_state_not_reported` and one audit line; the next observed lock clears it.
#[tokio::test(start_paused = true)]
async fn test_ita14_reason_lock_state_not_reported() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready().await;
    assert_eq!(
        rig.status().await["watching"],
        true,
        "unlocked but nothing seen yet"
    );
    rig.typos(1).await;
    let s = rig.status().await;
    assert_eq!(s["watching"], false);
    assert_eq!(s["reason"], "lock_state_not_reported");
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm lock state not reported"),
        1
    );
    rig.h.source.set_locked();
    rig.ticks(2).await;
    // The next failure triggers the fresh logind read that observes the lock.
    rig.typos(1).await;
    let s = rig.status().await;
    assert_eq!(s["watching"], true);
    assert_eq!(s["reason"], Value::Null);
    assert_eq!(s["count"], 1);
}

/// ITA13 (test 25): an unreadable state file (mode 0644) → `state_file: "unreadable"`,
/// disarmed, one audit line per transition.
#[tokio::test(start_paused = true)]
async fn test_ita13_unreadable_state_file_is_disarmed_and_visible() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], true);
    std::fs::set_permissions(&rig.state_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    // A content change moves the stamp so the engine re-reads.
    let body = std::fs::read_to_string(&rig.state_path)
        .unwrap()
        .replace("1700000000000", "1700000000001");
    std::fs::write(&rig.state_path, body).unwrap();
    rig.ticks(3).await;
    let s = rig.status().await;
    assert_eq!(s["state_file"], "unreadable");
    assert_eq!(s["armed"], false);
    assert_eq!(s["state"], "disarmed");
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm state unreadable"),
        1,
        "once per transition"
    );
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0, "unreadable means disarmed");
    rig.set_armed_file(true);
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["state_file"], "ok");
    assert_eq!(s["armed"], true);
}

/// ITA13: a symbolic link as state file is unreadable, never followed.
#[tokio::test(start_paused = true)]
async fn test_ita13_symlinked_state_file_is_unreadable() {
    let rig = start_intruder(IntruderSpec {
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    let target = rig.h.dir.join("elsewhere.json");
    write_state_file(&target, true, "pc");
    std::os::unix::fs::symlink(&target, &rig.state_path).unwrap();
    rig.ready_locked().await;
    let s = rig.status().await;
    assert_eq!(s["state_file"], "unreadable");
    assert_eq!(s["armed"], false);
}

/// ITA14 (test 25, F13): `Sec-Fetch-Site: none` and `same-origin` are accepted,
/// `cross-site` is refused; HEAD answers without a body.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_fetch_metadata_and_head() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    for site in ["none", "same-origin"] {
        let r = rig
            .h
            .send(
                &Via::Tailnet,
                "GET",
                INTRUDER_PATH,
                &[("Sec-Fetch-Site", site)],
                None,
            )
            .await;
        assert_eq!(r.status, 200, "{site}: {}", r.result_or_body());
    }
    for site in ["cross-site", "same-site"] {
        let r = rig
            .h
            .send(
                &Via::Tailnet,
                "GET",
                INTRUDER_PATH,
                &[("Sec-Fetch-Site", site)],
                None,
            )
            .await;
        assert_result(&r, 403, "forbidden");
    }
    let r = rig
        .h
        .send(&Via::Tailnet, "HEAD", INTRUDER_PATH, &[], None)
        .await;
    assert_eq!(r.status, 200);
    assert!(r.body.is_empty(), "HEAD has no body");
}

/// ITA14 (test 25): the document carries no account, no time and no source.
#[tokio::test(start_paused = true)]
async fn test_ita14_status_names_no_account_time_or_source() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(1).await;
    let text = rig.status().await.to_string();
    for leak in [LOGIN, journal::OWNER, "\"pc\"", "phone", "1700000000", "by"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}

/// ITA34 (Part 2b test 17; spec §2b.4 and the Revision 8 precedence: `engine_failed` ->
/// `triggered`/`ringing` -> `flashing` -> `watching`/`disarmed`): `state: "flashing"` after a
/// siren timeout while armed and locked, with `remaining_s` null and the key set unchanged;
/// `ringing` takes precedence during a new alarm; an observed unlock gives `watching`.
#[tokio::test(start_paused = true)]
async fn test_ita34_status_flashing_after_siren_and_precedence() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(3).await;
    assert!(rig.wait_starts(1).await);
    rig.double().set_phase(RingPhase::Ringing {
        remaining: Duration::from_millis(29_200),
    });
    rig.ticks(1).await;
    assert_eq!(rig.status().await["state"], "ringing");

    rig.advance(30_000).await;
    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(
        s,
        json!({
            "enabled": true, "armed": true, "watching": true, "reason": null,
            "state": "flashing", "count": 0, "threshold": 3,
            "remaining_s": null, "state_file": "ok"
        }),
        "flashing after the siren timeout"
    );
    rig.ticks(5).await;
    assert_eq!(rig.status().await["state"], "flashing", "it lasts");

    // A new alarm while flashing: `ringing` wins, with its remaining seconds.
    rig.typos(3).await;
    assert!(rig.wait_starts(2).await, "a second alarm");
    rig.double().set_phase(RingPhase::Ringing {
        remaining: Duration::from_millis(14_500),
    });
    rig.ticks(1).await;
    let s = rig.status().await;
    assert_eq!(s["state"], "ringing", "ringing takes precedence: {s}");
    assert_eq!(s["remaining_s"], 15, "{s}");

    rig.double().set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["state"], "flashing", "{s}");
    assert_eq!(s["remaining_s"], Value::Null, "{s}");

    rig.h.source.set_unlocked();
    rig.ticks(2).await;
    assert_eq!(
        rig.status().await["state"],
        "watching",
        "the unlock ends it"
    );
}
