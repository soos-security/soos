//! The phone-set intruder alarm threshold routes of `soos-remote::server::serve` (GitHub #839,
//! architect spec `AI/architect_spec_intruder_threshold_phone.md` D-2, D-3, §4.1 to §4.4; test
//! contract §10 tests 23 to 33; matrix ITA67).
//!
//! The threshold route takes the disarm posture (D-3): a fresh user-verified passkey assertion
//! of its own purpose `IntruderThreshold` for every change, the shared unlock lockout, CSRF with
//! the Origin required, a bounded body, counted malformed bodies and rejected assertions. A
//! well-formed request with a threshold outside 1..=10 is `400 threshold_out_of_range` before
//! any assertion check: neither counted nor consuming.
//!
//! Timing rule as in 1b/1c: paused tokio time and the scripted ring double ([`AlarmControl`]);
//! no test plays sound or touches a file outside its temp directory.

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

use crate::common::passkey;

use crate::common::push;

use crate::common::ring;

use crate::common::intruder;

use std::os::unix::fs::MetadataExt;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use harness::*;
use intruder::*;
use passkey::*;
use push::*;
use ring::{assert_result, capture_logs, count_lines, json_keys, ring_options};
use soos_remote::http::Method;
use soos_remote::routes::{
    accepts_body, allow_header, is_funnel_public, requires_tailnet_session, route, Route,
    INTRUDER_THRESHOLD_OPTIONS_PATH, INTRUDER_THRESHOLD_PATH,
};
use soos_remote::{
    ACTION_INTRUDER_THRESHOLD, ACTION_INTRUDER_THRESHOLD_OPTIONS, INTRUDER_ROUTE_LOCK_WAIT_MS,
    PUSH_ACTIVITY_TOPIC,
};
use soos_ring::{EndReason, RingPhase};

const IP_A: &str = "203.0.113.10";

/// The lines of `text` that contain `needle`.
fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|l| l.contains(needle)).collect()
}

/// The 8 characters after `credential=` (an optional quote skipped).
fn credential_of(line: &str) -> String {
    let at = line.find("credential=").expect("credential field") + "credential=".len();
    line[at..].trim_start_matches('"').chars().take(8).collect()
}

/// The parsed threshold file (it must exist).
fn threshold_file_json(rig: &IntruderRig) -> Value {
    serde_json::from_slice(&std::fs::read(rig.threshold_path()).expect("threshold file")).unwrap()
}

// ---------------------------------------------------------------------------------------
// Test 23 — the route table (pure)
// ---------------------------------------------------------------------------------------

/// ITA67 (test 23): the two paths and actions; both route POST only (`405` with `Allow: POST`
/// otherwise); `accepts_body` is true only for the threshold route; neither is Funnel public
/// nor in `requires_tailnet_session` (a fresh passkey per action, like the disarm).
#[test]
fn test_ita67_threshold_routes_table() {
    assert_eq!(INTRUDER_THRESHOLD_OPTIONS_PATH, THRESHOLD_OPTIONS_PATH);
    assert_eq!(
        INTRUDER_THRESHOLD_OPTIONS_PATH,
        "/api/auth/intruder-alarm/threshold/options"
    );
    assert_eq!(INTRUDER_THRESHOLD_PATH, THRESHOLD_PATH);
    assert_eq!(INTRUDER_THRESHOLD_PATH, "/api/intruder-alarm/threshold");
    assert_eq!(
        ACTION_INTRUDER_THRESHOLD_OPTIONS,
        "intruder-threshold-options"
    );
    assert_eq!(ACTION_INTRUDER_THRESHOLD, "intruder-threshold");
    for (path, expected) in [
        (
            INTRUDER_THRESHOLD_OPTIONS_PATH,
            Route::IntruderThresholdOptions,
        ),
        (INTRUDER_THRESHOLD_PATH, Route::IntruderThreshold),
    ] {
        assert_eq!(route(Method::Post, path), expected, "{path}");
        for m in [Method::Get, Method::Head, Method::Other] {
            assert_eq!(route(m, path), Route::MethodNotAllowed, "{m:?} {path}");
        }
        assert_eq!(allow_header(path), "POST", "{path}");
        assert!(!is_funnel_public(expected), "{expected:?}");
        assert!(!requires_tailnet_session(expected), "{expected:?}");
    }
    for p in [
        "/api/intruder-alarm/threshold/",
        "/api/intruder-alarm/threshold/options",
        "/api/auth/intruder-alarm/threshold",
        "/API/intruder-alarm/threshold",
    ] {
        for m in [Method::Get, Method::Post] {
            assert_eq!(route(m, p), Route::NotFound, "{m:?} {p}");
        }
    }
    assert!(accepts_body(Method::Post, INTRUDER_THRESHOLD_PATH));
    assert!(accepts_body(
        Method::Post,
        &format!("{INTRUDER_THRESHOLD_PATH}?x=1")
    ));
    assert!(!accepts_body(Method::Get, INTRUDER_THRESHOLD_PATH));
    assert!(!accepts_body(Method::Post, INTRUDER_THRESHOLD_OPTIONS_PATH));
}

// ---------------------------------------------------------------------------------------
// Test 24 — CSRF (consumes and counts nothing)
// ---------------------------------------------------------------------------------------

/// ITA67 (test 24): the options and the set route without the action header, with another
/// action, without Origin and with a foreign Origin are `403 forbidden`; nothing is consumed
/// or counted (more refusals than the lockout allows, then the same assertion sets the
/// threshold and unlock options still answer).
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_csrf_refusals() {
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let bad_options: [&[(&str, &str)]; 4] = [
        &[("Origin", ORIGIN)],
        &[
            ("X-Soos-Action", "intruder-disarm-options"),
            ("Origin", ORIGIN),
        ],
        &[("X-Soos-Action", "intruder-threshold-options")],
        &[
            ("X-Soos-Action", "intruder-threshold-options"),
            ("Origin", "https://evil.example"),
        ],
    ];
    for extra in bad_options {
        let r = rig
            .h
            .send(&Via::Tailnet, "POST", THRESHOLD_OPTIONS_PATH, extra, None)
            .await;
        assert_result(&r, 403, "forbidden");
    }
    let assertion = rig.threshold_assertion(&Via::Tailnet).await;
    let body = threshold_body(Value::from(4), &assertion);
    let bad_set: [&[(&str, &str)]; 5] = [
        &[("Origin", ORIGIN)],
        &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
        &[
            ("X-Soos-Action", "intruder-threshold-options"),
            ("Origin", ORIGIN),
        ],
        &[("X-Soos-Action", "intruder-threshold")],
        &[
            ("X-Soos-Action", "intruder-threshold"),
            ("Origin", "https://evil.example"),
        ],
    ];
    for extra in bad_set {
        let r = rig
            .h
            .send(&Via::Tailnet, "POST", THRESHOLD_PATH, extra, Some(&body))
            .await;
        assert_result(&r, 403, "forbidden");
    }
    assert_eq!(
        rig.h.unlock_options(&Via::Tailnet).await.status,
        200,
        "nothing counted toward the shared lockout"
    );
    let r = rig.post_threshold(&Via::Tailnet, Some(&body)).await;
    assert_result(&r, 200, "threshold_set");
    assert_eq!(rig.status().await["threshold"], 4);
}

// ---------------------------------------------------------------------------------------
// Test 25 — the gates before the assertion
// ---------------------------------------------------------------------------------------

/// ITA67 (test 25): `intruder_alarm` off → `403 intruder_alarm_disabled`; no runtime →
/// `503 unavailable`; no `rp_id` → `403 passkeys_not_configured`; no body →
/// `403 passkey_required`; a Funnel caller without a session → `403 login_required`.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_gates() {
    let with_action = [("X-Soos-Action", "intruder-threshold"), ("Origin", ORIGIN)];

    let off = start_intruder(IntruderSpec {
        enabled: false,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(
        &off.threshold_options(&Via::Tailnet).await,
        403,
        "intruder_alarm_disabled",
    );
    assert_result(
        &off.held_threshold(&Via::Tailnet, &with_action).await,
        403,
        "intruder_alarm_disabled",
    );

    let no_runtime = start_intruder(IntruderSpec {
        password_alerts: false,
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(
        &no_runtime.threshold_options(&Via::Tailnet).await,
        503,
        "unavailable",
    );
    for _ in 0..6 {
        assert_result(
            &no_runtime.held_threshold(&Via::Tailnet, &with_action).await,
            503,
            "unavailable",
        );
    }
    assert_eq!(
        no_runtime.h.unlock_options(&Via::Tailnet).await.status,
        200,
        "nothing counted"
    );

    let no_rp = start_intruder(IntruderSpec {
        no_rp_id: true,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(
        &no_rp.held_threshold(&Via::Tailnet, &with_action).await,
        403,
        "passkeys_not_configured",
    );

    let rig = start_intruder(IntruderSpec {
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_result(
        &rig.post_threshold(&Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    assert_result(
        &rig.threshold_options(&Via::funnel(IP_A)).await,
        403,
        "login_required",
    );
    assert_result(
        &rig.held_threshold(&Via::funnel(IP_A), &with_action).await,
        403,
        "login_required",
    );
    assert_eq!(rig.status().await["threshold"], 3, "nothing changed");
    assert!(!rig.threshold_path().exists(), "nothing written");
}

// ---------------------------------------------------------------------------------------
// Test 26 — counted malformed bodies and the shared lockout
// ---------------------------------------------------------------------------------------

/// ITA67 (test 26): malformed JSON, an unknown field, a missing `threshold`, a string, a
/// negative and a fractional threshold, a missing assertion are `400 bad_request` and
/// **counted**: after five, the tailnet key is `429 rate_limited` (shared with unlock); a
/// Funnel session counts on its own key. The refusals give one rate-gated `intruder alarm
/// threshold refused` WARN line (not the disarm line); nothing is written.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_lockout_and_counted_refusals() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let assertion = rig.threshold_assertion(&Via::Tailnet).await;
    let a: Value = serde_json::from_str(&assertion).unwrap();
    let tailnet_bodies = [
        "not json".to_string(),
        serde_json::json!({"threshold": 4, "assertion": a, "extra": 1}).to_string(),
        serde_json::json!({"assertion": a}).to_string(),
        serde_json::json!({"threshold": "4", "assertion": a}).to_string(),
        serde_json::json!({"threshold": -1, "assertion": a}).to_string(),
    ];
    for body in &tailnet_bodies {
        assert_result(
            &rig.post_threshold(&Via::Tailnet, Some(body)).await,
            400,
            "bad_request",
        );
    }
    assert_result(
        &rig.held_threshold(
            &Via::Tailnet,
            &[("X-Soos-Action", "intruder-threshold"), ("Origin", ORIGIN)],
        )
        .await,
        429,
        "rate_limited",
    );
    assert_result(
        &rig.h.unlock_options(&Via::Tailnet).await,
        429,
        "rate_limited",
    );

    let s = rig.h.session(IP_A).await;
    let funnel_assertion = rig.threshold_assertion(&s).await;
    let fa: Value = serde_json::from_str(&funnel_assertion).unwrap();
    for body in [
        serde_json::json!({"threshold": 3.5, "assertion": fa}).to_string(),
        serde_json::json!({"threshold": Value::Null, "assertion": fa}).to_string(),
        serde_json::json!({"threshold": 4}).to_string(),
        "[]".to_string(),
    ] {
        assert_result(
            &rig.post_threshold(&s, Some(&body)).await,
            400,
            "bad_request",
        );
    }

    rig.ticks(2).await;
    assert_eq!(rig.status().await["threshold"], 3, "nothing changed");
    assert!(!rig.threshold_path().exists(), "nothing written");
    let text = logs.text();
    let refused = lines_with(&text, "intruder alarm threshold refused");
    assert_eq!(refused.len(), 1, "rate gated: {text}");
    assert!(refused[0].contains("WARN"), "{}", refused[0]);
    assert!(refused[0].contains("path="), "{}", refused[0]);
    assert!(!refused[0].contains("credential="), "{}", refused[0]);
    assert_eq!(
        count_lines(&text, "intruder alarm disarm refused"),
        0,
        "the journal says which action was refused: {text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm threshold set"),
        0,
        "{text}"
    );
}

// ---------------------------------------------------------------------------------------
// Test 27 — out of range: neither counted nor consuming
// ---------------------------------------------------------------------------------------

/// ITA67 (test 27, D-2): 0, 11, 255 and 2^40 are `400 threshold_out_of_range`, more times than
/// the lockout allows; nothing is counted, the challenge is not consumed and no line is
/// written: the same assertion then sets 4 (`200 threshold_set`).
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_out_of_range_not_counted_not_consumed() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let assertion = rig.threshold_assertion(&Via::Tailnet).await;
    for n in [0_u64, 11, 255, 1 << 40, 0, 11, 12] {
        let body = threshold_body(Value::from(n), &assertion);
        let r = rig.post_threshold(&Via::Tailnet, Some(&body)).await;
        assert_result(&r, 400, "threshold_out_of_range");
        assert_eq!(
            json_keys(&r.json()),
            vec!["result"],
            "{}",
            r.result_or_body()
        );
    }
    assert_eq!(
        rig.h.unlock_options(&Via::Tailnet).await.status,
        200,
        "nothing counted"
    );
    assert!(!rig.threshold_path().exists(), "nothing written");
    let body = threshold_body(Value::from(4), &assertion);
    assert_result(
        &rig.post_threshold(&Via::Tailnet, Some(&body)).await,
        200,
        "threshold_set",
    );
    assert_eq!(rig.status().await["threshold"], 4);
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm threshold refused"),
        0,
        "{text}"
    );
}

// ---------------------------------------------------------------------------------------
// Test 28 — purpose separation
// ---------------------------------------------------------------------------------------

/// ITA67 (test 28, D-3): an `IntruderDisarm` or `Unlock` (or `Ring`) assertion is
/// `403 passkey_rejected` on the threshold route; an `IntruderThreshold` assertion is rejected
/// on the disarm route. Nothing changes: still armed, threshold 3.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_purpose_separation() {
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let owner = rig.h.owner.clone();
    for options in [
        rig.disarm_options(&Via::Tailnet).await,
        rig.h.unlock_options(&Via::Tailnet).await,
        ring_options(&rig.h, &Via::Tailnet).await,
    ] {
        let c = rig.h.challenge_of(&options);
        let body = threshold_body(Value::from(4), &rig.h.valid_assertion(&owner, &c));
        assert_result(
            &rig.post_threshold(&Via::Tailnet, Some(&body)).await,
            403,
            "passkey_rejected",
        );
    }
    let a = rig.threshold_assertion(&Via::Tailnet).await;
    assert_result(
        &rig.disarm(&Via::Tailnet, Some(&disarm_body(&a))).await,
        403,
        "passkey_rejected",
    );
    // A threshold assertion cannot unlock either.
    let a = rig.threshold_assertion(&Via::Tailnet).await;
    assert_result(
        &rig.h.post_unlock(&Via::Tailnet, Some(&a)).await,
        403,
        "passkey_rejected",
    );
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["threshold"], 3, "{s}");
    assert!(!rig.threshold_path().exists(), "nothing written");
}

// ---------------------------------------------------------------------------------------
// Test 29 — set, persist, audit
// ---------------------------------------------------------------------------------------

/// ITA67 (test 29): config 3, set 4 → exactly `{"result":"threshold_set","threshold":4}`; the
/// file is 0600 with `v: 1`, `threshold: 4`, `by: phone`; the status says 4 with its nine keys;
/// one `intruder alarm threshold set source=phone` line with `path`, an 8-hex `credential` and
/// `threshold=4`; no push; no engine `threshold changed` line over five ticks; no secret in the
/// journal.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_set_applies_persists_and_audits() {
    let (logs, _guard) = capture_logs();
    let t = FakeTransport::new();
    let rig = start_intruder(IntruderSpec {
        push: Some(&t),
        ..IntruderSpec::default()
    })
    .await;
    let ua = UaFixture::new(3);
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(3), &ua)),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    rig.ready_locked().await;
    assert_eq!(rig.status().await["threshold"], 3);

    let r = rig.set_threshold_now(&Via::Tailnet, 4).await;
    assert_result(&r, 200, "threshold_set");
    assert_eq!(
        r.json(),
        serde_json::json!({"result": "threshold_set", "threshold": 4})
    );
    let meta = std::fs::symlink_metadata(rig.threshold_path()).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    let file = threshold_file_json(&rig);
    assert_eq!(file["v"], 1, "{file}");
    assert_eq!(file["threshold"], 4, "{file}");
    assert_eq!(file["by"], "phone", "{file}");
    assert!(file["changed_unix_ms"].as_u64().is_some(), "{file}");

    let s = rig.status().await;
    assert_eq!(s["threshold"], 4, "{s}");
    assert_eq!(s["armed"], true, "{s}");
    rig.ticks(5).await;
    assert_eq!(rig.status().await["threshold"], 4);

    let text = logs.text();
    let set = lines_with(&text, "intruder alarm threshold set source=phone");
    assert_eq!(set.len(), 1, "{text}");
    assert!(set[0].contains("INFO"), "{}", set[0]);
    assert!(set[0].contains("path="), "{}", set[0]);
    assert!(set[0].contains("tailnet"), "{}", set[0]);
    assert!(set[0].contains("threshold=4"), "{}", set[0]);
    let credential = credential_of(set[0]);
    assert_eq!(credential.len(), 8, "{}", set[0]);
    assert!(
        credential.chars().all(|c| c.is_ascii_hexdigit()),
        "{}",
        set[0]
    );
    assert!(!set[0].contains(LOGIN), "no account: {}", set[0]);
    assert_eq!(
        count_lines(&text, "intruder alarm threshold changed"),
        0,
        "the engine never audits a route's change: {text}"
    );
    rig.advance(10_000).await;
    assert_eq!(
        t.calls_with_topic(PUSH_ACTIVITY_TOPIC).len(),
        0,
        "no push for a threshold change"
    );
    for secret in rig.h.secrets.lock().unwrap().iter() {
        assert!(!logs.text().contains(secret.as_str()), "a secret leaked");
    }
}

// ---------------------------------------------------------------------------------------
// Test 30 — threshold_unchanged only for a readable phone file
// ---------------------------------------------------------------------------------------

/// ITA67 (test 30, §4.2): a valid phone file 4, set 4 → `threshold_unchanged` (file bytes
/// unchanged, no line); no file and config 3, set 3 → `threshold_set` and the file is created
/// with 3; a corrupt file and config 3, set 3 → `threshold_set` and the file is repaired.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_unchanged_only_for_a_phone_file() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        threshold_file: Some(threshold_document(4)),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["threshold"], 4);
    let before = std::fs::read(rig.threshold_path()).unwrap();
    let r = rig.set_threshold_now(&Via::Tailnet, 4).await;
    assert_result(&r, 200, "threshold_unchanged");
    assert_eq!(
        r.json(),
        serde_json::json!({"result": "threshold_unchanged", "threshold": 4})
    );
    assert_eq!(std::fs::read(rig.threshold_path()).unwrap(), before);
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm threshold set"),
        0,
        "{}",
        logs.text()
    );

    let fresh = start_intruder(IntruderSpec::default()).await;
    fresh.ready_locked().await;
    assert!(!fresh.threshold_path().exists());
    let r = fresh.set_threshold_now(&Via::Tailnet, 3).await;
    assert_result(&r, 200, "threshold_set");
    assert_eq!(r.json()["threshold"], 3);
    assert_eq!(threshold_file_json(&fresh)["threshold"], 3);
    assert_eq!(threshold_file_json(&fresh)["by"], "phone");

    let corrupt = start_intruder(IntruderSpec {
        threshold_file: Some("{not json".to_string()),
        ..IntruderSpec::default()
    })
    .await;
    corrupt.ready_locked().await;
    assert_eq!(corrupt.status().await["threshold"], 3);
    let r = corrupt.set_threshold_now(&Via::Tailnet, 3).await;
    assert_result(&r, 200, "threshold_set");
    let file = threshold_file_json(&corrupt);
    assert_eq!(file["threshold"], 3, "repaired: {file}");
    assert_eq!(file["v"], 1, "{file}");
}

// ---------------------------------------------------------------------------------------
// Tests 31 to 33 — not saved, lock wait, kill switch
// ---------------------------------------------------------------------------------------

/// ITA67 (test 31): a state directory the write refuses (group-writable) →
/// `503 state_not_saved` after the assertion; the status threshold is unchanged and no file
/// exists.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_not_saved() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        state_dir: Some("alarm"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.chmod_state_dir(0o770);
    assert_result(
        &rig.set_threshold_now(&Via::Tailnet, 4).await,
        503,
        "state_not_saved",
    );
    rig.ticks(2).await;
    assert_eq!(rig.status().await["threshold"], 3, "unchanged");
    assert!(!rig.threshold_path().exists(), "no file");
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm threshold set"),
        0,
        "{}",
        logs.text()
    );
    rig.chmod_state_dir(0o700);
}

/// Brings the rig (threshold 1, armed, locked) to "our own alarm ring still stopping while the
/// machine watches again" (as `intruder_phone_tests`), so the next typo's trigger holds the
/// transition lock inside its blocking-pool stop-and-wait.
async fn own_ring_still_stopping(rig: &IntruderRig) {
    rig.ready_locked().await;
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the alarm starts");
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
    assert_eq!(rig.status().await["armed"], true);
}

/// ITA67 (test 32): while the engine holds the transition lock past
/// `INTRUDER_ROUTE_LOCK_WAIT_MS` (the trigger waits for our own stopping ring on the blocking
/// pool, in real time), the threshold route answers `503 unavailable` once the virtual wait has
/// passed; nothing changed (threshold 1, no file).
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_lock_wait_unavailable() {
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        ..IntruderSpec::default()
    })
    .await;
    own_ring_still_stopping(&rig).await;
    let assertion = rig.threshold_assertion(&Via::Tailnet).await;
    let body = threshold_body(Value::from(4), &assertion);
    rig.push_typo();
    let double = Arc::clone(rig.double());
    let mut held = false;
    for _ in 0..80 {
        rig.advance(100).await;
        if double.stops().len() >= 2 {
            held = true;
            break;
        }
    }
    assert!(
        held,
        "the trigger waits in stop_and_wait: {:?}",
        double.stops()
    );
    let route_task = spawn_exchange(
        &rig.h.path,
        request_bytes(
            &rig.h.signed_in(&Via::Tailnet),
            "POST",
            THRESHOLD_PATH,
            &[("X-Soos-Action", "intruder-threshold"), ("Origin", ORIGIN)],
            Some(&body),
        ),
    );
    intruder::pump().await;
    rig.h.advance_ms(INTRUDER_ROUTE_LOCK_WAIT_MS + 500).await;
    let start = std::time::Instant::now();
    while !route_task.is_finished() && start.elapsed() < REAL_WAIT {
        std::thread::sleep(Duration::from_millis(2));
        intruder::pump().await;
    }
    assert!(
        route_task.is_finished(),
        "the route gives up after its wait"
    );
    let Outcome::Response(r) = route_task.await.unwrap() else {
        panic!("no response");
    };
    assert_result(&r, 503, "unavailable");
    double.idle_on_stop.store(true, Ordering::SeqCst);
    double.set_phase(RingPhase::Idle);
    rig.ticks(2).await;
    assert_eq!(rig.status().await["threshold"], 1, "unchanged");
    assert!(!rig.threshold_path().exists(), "no file");
}

/// ITA67 (test 33, D-3): the kill switch never refuses a change.
#[tokio::test(start_paused = true)]
async fn test_ita67_threshold_kill_switch_never_refuses() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.engage_kill_switch();
    rig.ready_locked().await;
    assert_eq!(rig.status().await["reason"], "kill_switch");
    assert_result(
        &rig.set_threshold_now(&Via::Tailnet, 5).await,
        200,
        "threshold_set",
    );
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["threshold"], 5, "{s}");
    assert_eq!(threshold_file_json(&rig)["threshold"], 5);
    // Disarmed is fine too: the alarm need not be armed.
    let disarmed = start_intruder(IntruderSpec {
        armed: Some(false),
        ..IntruderSpec::default()
    })
    .await;
    disarmed.ready().await;
    assert_result(
        &disarmed.set_threshold_now(&Via::Tailnet, 6).await,
        200,
        "threshold_set",
    );
    let s = disarmed.status().await;
    assert_eq!(s["threshold"], 6, "{s}");
    assert_eq!(s["armed"], false, "{s}");
}
