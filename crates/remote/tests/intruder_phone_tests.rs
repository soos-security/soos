//! Phone arm and disarm of the intruder alarm in `soos-remote::server::serve` (GitHub #743 part
//! 1c, architect spec `AI/architect_spec_intruder_alarm.md` §1c.2, §1c.4, §1c.5; test contract
//! §1c.8 tests 34, 35 and 37; matrix ITA21, ITA22).
//!
//! Owner decisions (D5): arming from the phone needs only a signed-in caller; disarming needs a
//! fresh user-verified passkey assertion of purpose `IntruderDisarm` (its own pools, the shared
//! lockout); stopping a ringing alarm goes through `/api/ring/stop` with no passkey.
//!
//! Timing rule as in 1b: paused tokio time and the scripted ring double ([`AlarmControl`]); the
//! only real-time waits are the blocking-pool `stop_and_wait` of the double (bounded by
//! `STOP_DEADLINE_MS`) and the helper thread of the race tests (R4b-1).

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
use passkey::*;
use ring::{
    assert_result, capture_logs, count_lines, json_keys, ring_body, ring_options, ring_start,
};
use soos_remote::http::{Method, RequestHead};
use soos_remote::routes::{
    accepts_body, allow_header, check_intruder_arm_csrf, is_funnel_public, route, CsrfError, Route,
    INTRUDER_ARM_PATH, INTRUDER_DISARM_OPTIONS_PATH, INTRUDER_DISARM_PATH,
};
use soos_remote::{
    ACTION_INTRUDER_ARM, ACTION_INTRUDER_DISARM, ACTION_INTRUDER_DISARM_OPTIONS,
    INTRUDER_ROUTE_LOCK_WAIT_MS,
};
use soos_ring::{EndReason, RingPhase};

const IP_A: &str = "203.0.113.10";

fn head(method: Method, path: &str, headers: &[(&str, &[u8])]) -> RequestHead {
    RequestHead {
        method,
        path: path.to_string(),
        headers: headers
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_vec()))
            .collect(),
    }
}

/// Fires the alarm (threshold `n` typos) on a ready, locked rig and waits for start `starts`.
async fn fire(rig: &IntruderRig, typos: usize, starts: usize) {
    rig.typos(typos).await;
    assert!(rig.wait_starts(starts).await, "the alarm starts");
}

/// The lines of `text` that contain `needle`.
fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|l| l.contains(needle)).collect()
}

/// True when the uid of this process is root (the read-only directory variant is skipped).
fn running_as_root() -> bool {
    own_uid() == 0
}

// ---------------------------------------------------------------------------------------
// Pure route table and CSRF (§1c.1, §1c.4)
// ---------------------------------------------------------------------------------------

/// ITA21/ITA22: the three paths, actions and the lock wait (§1c.1, R4b-2).
#[test]
fn test_ita21_phone_route_constants() {
    assert_eq!(INTRUDER_ARM_PATH, ARM_PATH);
    assert_eq!(INTRUDER_ARM_PATH, "/api/intruder-alarm/arm");
    assert_eq!(
        INTRUDER_DISARM_OPTIONS_PATH,
        "/api/auth/intruder-alarm/disarm/options"
    );
    assert_eq!(INTRUDER_DISARM_OPTIONS_PATH, DISARM_OPTIONS_PATH);
    assert_eq!(INTRUDER_DISARM_PATH, "/api/intruder-alarm/disarm");
    assert_eq!(INTRUDER_DISARM_PATH, DISARM_PATH);
    assert_eq!(ACTION_INTRUDER_ARM, "intruder-arm");
    assert_eq!(ACTION_INTRUDER_DISARM_OPTIONS, "intruder-disarm-options");
    assert_eq!(ACTION_INTRUDER_DISARM, "intruder-disarm");
    assert_eq!(INTRUDER_ROUTE_LOCK_WAIT_MS, 11_000);
}

/// ITA21/ITA22 (test 34, F4): `post_route` knows the three paths (`405` with `Allow: POST` for
/// other methods); only the disarm route accepts a body (ten body routes); none is Funnel
/// public.
#[test]
fn test_ita21_phone_route_table_and_body_routes() {
    for (path, expected) in [
        (INTRUDER_ARM_PATH, Route::IntruderArm),
        (INTRUDER_DISARM_OPTIONS_PATH, Route::IntruderDisarmOptions),
        (INTRUDER_DISARM_PATH, Route::IntruderDisarm),
    ] {
        assert_eq!(route(Method::Post, path), expected, "{path}");
        for m in [Method::Get, Method::Head, Method::Other] {
            assert_eq!(route(m, path), Route::MethodNotAllowed, "{m:?} {path}");
        }
        assert_eq!(allow_header(path), "POST", "{path}");
        assert!(!is_funnel_public(expected), "{expected:?}");
    }
    for p in [
        "/api/intruder-alarm/",
        "/api/intruder-alarm/arm/",
        "/api/intruder-alarm/disarm/x",
        "/api/intruder-alarm/stop",
        "/api/auth/intruder-alarm/arm/options",
        "/API/intruder-alarm/arm",
    ] {
        for m in [Method::Get, Method::Post] {
            assert_eq!(route(m, p), Route::NotFound, "{m:?} {p}");
        }
    }
    assert!(accepts_body(Method::Post, INTRUDER_DISARM_PATH));
    assert!(accepts_body(
        Method::Post,
        &format!("{INTRUDER_DISARM_PATH}?x=1")
    ));
    assert!(!accepts_body(Method::Get, INTRUDER_DISARM_PATH));
    for p in [
        INTRUDER_ARM_PATH,
        INTRUDER_DISARM_OPTIONS_PATH,
        soos_remote::INTRUDER_PATH,
    ] {
        assert!(!accepts_body(Method::Post, p), "{p}");
    }
    // The nine body routes of 1b are unchanged (ten with the disarm route).
    for p in [
        "/api/unlock",
        "/api/auth/login/verify",
        "/api/auth/register/options",
        "/api/auth/register/verify",
        "/api/push/subscribe",
        "/api/push/unsubscribe",
        "/api/camera/start",
        "/api/ring/start",
        "/api/lost-mode",
    ] {
        assert!(accepts_body(Method::Post, p), "existing body route {p}");
    }
}

/// ITA21 (test 34): `check_intruder_arm_csrf` mirrors `check_ring_csrf`: the action header is
/// required, `Sec-Fetch-Site` only `same-origin`, `Origin` optional but same host when present;
/// any other action argument is refused.
#[test]
fn test_ita21_arm_csrf_rules() {
    let a = ACTION_INTRUDER_ARM.as_bytes();
    let check = |headers: &[(&str, &[u8])]| {
        check_intruder_arm_csrf(
            &head(Method::Post, INTRUDER_ARM_PATH, headers),
            HOST,
            ACTION_INTRUDER_ARM,
        )
    };
    assert_eq!(check(&[("x-soos-action", a)]), Ok(()));
    assert_eq!(check(&[]), Err(CsrfError::MissingActionHeader));
    for wrong in [
        &b""[..],
        b"intruder-disarm",
        b"intruder-disarm-options",
        b"ring-stop",
        b"lock",
        b"INTRUDER-ARM",
        b"intruder-arm ",
    ] {
        assert_eq!(
            check(&[("x-soos-action", wrong)]),
            Err(CsrfError::MissingActionHeader),
            "{wrong:?}"
        );
    }
    assert_eq!(
        check(&[("x-soos-action", a), ("x-soos-action", a)]),
        Err(CsrfError::MissingActionHeader)
    );
    assert_eq!(
        check(&[("x-soos-action", a), ("sec-fetch-site", b"same-origin")]),
        Ok(())
    );
    for site in [&b"cross-site"[..], b"same-site", b"none", b""] {
        assert_eq!(
            check(&[("x-soos-action", a), ("sec-fetch-site", site)]),
            Err(CsrfError::CrossSite),
            "{site:?}"
        );
    }
    assert_eq!(
        check(&[
            ("x-soos-action", a),
            ("origin", b"https://pc.tail1234.ts.net")
        ]),
        Ok(()),
        "Origin is optional but must match"
    );
    for origin in [
        &b"https://evil.ts.net"[..],
        b"http://pc.tail1234.ts.net",
        b"null",
        b"",
    ] {
        assert_eq!(
            check(&[("x-soos-action", a), ("origin", origin)]),
            Err(CsrfError::OriginMismatch),
            "{origin:?}"
        );
    }
    for action in ["", "intruder-disarm", "ring-stop", "lock"] {
        assert_eq!(
            check_intruder_arm_csrf(
                &head(
                    Method::Post,
                    INTRUDER_ARM_PATH,
                    &[("x-soos-action", action.as_bytes())]
                ),
                HOST,
                action,
            ),
            Err(CsrfError::MissingActionHeader),
            "{action:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Test 34 — arm (ITA21)
// ---------------------------------------------------------------------------------------

/// ITA21 (test 34): a signed-in tailnet caller arms with no passkey: `200 armed`, the status
/// is armed and watching, then `already_armed`; exactly one attributed `armed source=phone
/// path=tailnet` line and no field-less engine line after the next ticks.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_from_phone_needs_no_passkey() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], false);
    let r = rig.arm(&Via::Tailnet).await;
    assert_result(&r, 200, "armed");
    assert_eq!(json_keys(&r.json()), vec!["result"]);
    rig.ticks(3).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["watching"], true, "{s}");
    assert_eq!(s["state_file"], "ok", "{s}");
    assert_result(&rig.arm(&Via::Tailnet).await, 200, "already_armed");
    rig.ticks(2).await;
    let text = logs.text();
    let armed = lines_with(&text, "intruder alarm armed source=phone");
    assert_eq!(armed.len(), 1, "one line, no engine line: {text}");
    assert!(
        armed[0].contains("path=") && armed[0].contains("tailnet"),
        "the phone line names the path: {}",
        armed[0]
    );
    assert!(
        !armed[0].contains("credential="),
        "no passkey, no credential field: {}",
        armed[0]
    );
    assert_eq!(count_lines(&text, "intruder alarm armed source=pc"), 0);
    // The alarm armed from the phone rings like any other.
    fire(&rig, 3, 1).await;
}

/// ITA21 (test 34): the CSRF rules over the socket: a missing or foreign action, a cross-site
/// fetch and a foreign Origin are `403` and arm nothing; no Origin is accepted.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_csrf_over_the_socket() {
    let rig = start_intruder(IntruderSpec {
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let refusals: [&[(&str, &str)]; 5] = [
        &[],
        &[("X-Soos-Action", "intruder-disarm")],
        &[("X-Soos-Action", "ring-stop")],
        &[
            ("X-Soos-Action", "intruder-arm"),
            ("Sec-Fetch-Site", "cross-site"),
        ],
        &[
            ("X-Soos-Action", "intruder-arm"),
            ("Origin", "https://evil.example"),
        ],
    ];
    for extra in refusals {
        let r = rig
            .h
            .send(&Via::Tailnet, "POST", ARM_PATH, extra, None)
            .await;
        assert_result(&r, 403, "forbidden");
    }
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], false, "nothing armed");
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            ARM_PATH,
            &[("X-Soos-Action", "intruder-arm"), ("Origin", ORIGIN)],
            None,
        )
        .await;
    assert_result(&r, 200, "armed");
}

/// ITA21 (test 34): `intruder_alarm` off → `403 intruder_alarm_disabled`; enabled without a
/// runtime (no alerts runtime) → `503 unavailable`.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_disabled_and_unavailable() {
    let rig = start_intruder(IntruderSpec {
        enabled: false,
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(
        &rig.arm(&Via::Tailnet).await,
        403,
        "intruder_alarm_disabled",
    );

    let rig = start_intruder(IntruderSpec {
        password_alerts: false,
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(&rig.arm(&Via::Tailnet).await, 503, "unavailable");
    assert!(!rig.state_path.exists(), "nothing written");
}

/// ITA21 (test 34, F4): the arm route takes no body: `413` with a `Content-Length` body and
/// `400` with `Transfer-Encoding`, from the HTTP layer before routing; `GET` is `405` with
/// `Allow: POST`. (The body refusals hold through the HTTP layer already: regression.)
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_body_and_method_refusals() {
    let rig = start_intruder(IntruderSpec {
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            ARM_PATH,
            &[("X-Soos-Action", "intruder-arm")],
            Some("{}"),
        )
        .await;
    assert_eq!(r.status, 413, "{}", r.result_or_body());
    let mut bytes = request_bytes(
        &Via::Tailnet,
        "POST",
        ARM_PATH,
        &[
            ("X-Soos-Action", "intruder-arm"),
            ("Transfer-Encoding", "chunked"),
        ],
        None,
    );
    bytes.extend_from_slice(b"0\r\n\r\n");
    let r = rig.h.raw(&bytes).await;
    assert_eq!(r.status, 400, "{}", r.result_or_body());
    let r = rig.h.get_via(&Via::Tailnet, ARM_PATH).await;
    assert_eq!(r.status, 405);
    assert_eq!(r.header("allow"), Some("POST"));
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], false, "nothing armed");
}

/// ITA21 (test 34, Q7): under the kill switch the arm is accepted (`200 armed`) and the status
/// says why it stays silent (`kill_switch`).
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_under_kill_switch() {
    let rig = start_intruder(IntruderSpec {
        armed: None,
        ..IntruderSpec::default()
    })
    .await;
    rig.engage_kill_switch();
    rig.ready_locked().await;
    assert_result(&rig.arm(&Via::Tailnet).await, 200, "armed");
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["watching"], false, "{s}");
    assert_eq!(s["reason"], "kill_switch", "{s}");
}

/// ITA21 (test 34, F10): a state directory the write refuses (group-writable: `UnsafeDir`,
/// works as root) → `503 state_not_saved` and still disarmed.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_write_failure_unsafe_dir() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        armed: None,
        state_dir: Some("alarm"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.chmod_state_dir(0o770);
    assert_result(&rig.arm(&Via::Tailnet).await, 503, "state_not_saved");
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
    assert!(!rig.state_path.exists(), "nothing written");
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm armed"),
        0,
        "no armed line"
    );
    rig.chmod_state_dir(0o700);
}

/// ITA21 (test 34, F10): a read-only state directory → `503 state_not_saved` and still
/// disarmed (skipped as root, who writes anyway).
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_write_failure_read_only_dir() {
    if running_as_root() {
        return;
    }
    let rig = start_intruder(IntruderSpec {
        armed: None,
        state_dir: Some("alarm"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.chmod_state_dir(0o500);
    assert_result(&rig.arm(&Via::Tailnet).await, 503, "state_not_saved");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], false);
    rig.chmod_state_dir(0o700);
    assert!(!rig.state_path.exists(), "nothing written");
}

/// ITA21 (test 34): a Funnel caller with a web session arms (`path=funnel`); without a session
/// it is refused before routing.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_over_funnel_session() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        armed: None,
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_result(&rig.arm(&Via::funnel(IP_A)).await, 403, "login_required");
    let s = rig.h.session(IP_A).await;
    assert_result(&rig.arm(&s).await, 200, "armed");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true);
    let text = logs.text();
    let armed = lines_with(&text, "intruder alarm armed source=phone");
    assert_eq!(armed.len(), 1, "{text}");
    assert!(armed[0].contains("funnel"), "{}", armed[0]);
}

// ---------------------------------------------------------------------------------------
// Test 35 — disarm (ITA22)
// ---------------------------------------------------------------------------------------

/// ITA22 (test 35): a fresh UV assertion of purpose `IntruderDisarm` disarms: `200 disarmed`
/// (no other key), exactly one attributed `disarmed source=phone path=… credential=…` line and
/// no engine line after the next ticks; then `already_disarmed` (the assertion is consumed: a
/// replay is rejected).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_with_passkey() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], true);
    let r = rig.disarm_now(&Via::Tailnet).await;
    assert_result(&r, 200, "disarmed");
    assert_eq!(
        json_keys(&r.json()),
        vec!["result"],
        "{}",
        r.result_or_body()
    );
    rig.ticks(3).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
    assert_eq!(s["state"], "disarmed", "{s}");
    let text = logs.text();
    let lines = lines_with(&text, "intruder alarm disarmed source=phone");
    assert_eq!(
        lines.len(),
        1,
        "one attributed line, no engine line: {text}"
    );
    assert!(lines[0].contains("path="), "{}", lines[0]);
    assert!(lines[0].contains("tailnet"), "{}", lines[0]);
    assert!(lines[0].contains("credential="), "{}", lines[0]);
    assert!(!lines[0].contains(LOGIN), "no account: {}", lines[0]);
    assert_eq!(count_lines(&text, "intruder alarm disarmed source=pc"), 0);

    let body = rig.disarm_body_now(&Via::Tailnet).await;
    assert_result(
        &rig.disarm(&Via::Tailnet, Some(&body)).await,
        200,
        "already_disarmed",
    );
    assert_result(
        &rig.disarm(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    for secret in rig.h.secrets.lock().unwrap().iter() {
        assert!(!logs.text().contains(secret.as_str()), "a secret leaked");
    }
}

/// ITA22 (test 35): the gates that consume and count nothing: Origin required, no body →
/// `passkey_required`, `intruder_alarm` off → `403 intruder_alarm_disabled` (options too).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_gates_before_the_assertion() {
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    // Origin required on both routes.
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            DISARM_OPTIONS_PATH,
            &[("X-Soos-Action", "intruder-disarm-options")],
            None,
        )
        .await;
    assert_result(&r, 403, "forbidden");
    for _ in 0..6 {
        let r = rig
            .held_disarm(&Via::Tailnet, &[("X-Soos-Action", "intruder-disarm")])
            .await;
        assert_result(&r, 403, "forbidden");
    }
    assert_result(
        &rig.disarm(&Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    // Nothing was counted: unlock options still answer.
    assert_eq!(rig.h.unlock_options(&Via::Tailnet).await.status, 200);
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true, "still armed");

    let off = start_intruder(IntruderSpec {
        enabled: false,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(
        &off.disarm_options(&Via::Tailnet).await,
        403,
        "intruder_alarm_disabled",
    );
    assert_result(
        &off.held_disarm(
            &Via::Tailnet,
            &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
        )
        .await,
        403,
        "intruder_alarm_disabled",
    );
}

/// ITA22 (test 35, F7): no runtime → `503 unavailable` on the options and the disarm, with
/// nothing consumed or counted (six refusals, then unlock options still answer).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_without_runtime_is_unavailable_and_uncounted() {
    let rig = start_intruder(IntruderSpec {
        password_alerts: false,
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    assert_result(&rig.disarm_options(&Via::Tailnet).await, 503, "unavailable");
    for _ in 0..6 {
        assert_result(
            &rig.held_disarm(
                &Via::Tailnet,
                &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
            )
            .await,
            503,
            "unavailable",
        );
    }
    assert_eq!(
        rig.h.unlock_options(&Via::Tailnet).await.status,
        200,
        "nothing counted toward the shared lockout"
    );
}

/// ITA22 (test 35, F7): malformed JSON, an unknown field and an undecodable assertion are
/// `400 bad_request` and **counted**: the sixth attempt is `429 rate_limited`, shared with
/// unlock, and the refusals give one rate-gated `intruder alarm disarm refused` line.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_malformed_bodies_are_counted() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let options = rig.disarm_options(&Via::Tailnet).await;
    let challenge = rig.h.challenge_of(&options);
    let assertion = rig.h.valid_assertion(&rig.h.owner.clone(), &challenge);
    let unknown_field = {
        let mut v: Value = serde_json::from_str(&disarm_body(&assertion)).unwrap();
        v["extra"] = Value::from(1);
        v.to_string()
    };
    for body in [
        "not json".to_string(),
        unknown_field,
        "{}".to_string(),
        r#"{"assertion":1}"#.to_string(),
        "[]".to_string(),
    ] {
        assert_result(
            &rig.disarm(&Via::Tailnet, Some(&body)).await,
            400,
            "bad_request",
        );
    }
    assert_result(
        &rig.held_disarm(
            &Via::Tailnet,
            &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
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
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true, "still armed");
    let text = logs.text();
    let refused = lines_with(&text, "intruder alarm disarm refused");
    assert_eq!(refused.len(), 1, "rate gated: {text}");
    assert!(refused[0].contains("WARN"), "{}", refused[0]);
    assert!(refused[0].contains("path="), "{}", refused[0]);
    assert!(!refused[0].contains("credential="), "{}", refused[0]);
}

/// ITA22 (test 35): a `Login`, `Unlock`, `Ring` or `LostMode` challenge, an assertion without
/// user verification and a challenge never issued are `403 passkey_rejected` and counted (the
/// sixth tailnet attempt is `429`); the alarm stays armed. (`CameraView` is covered at the store level in
/// `intruder_challenge_tests.rs`: the camera needs its own wiring.)
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_rejects_other_purposes_and_missing_uv() {
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let owner = rig.h.owner.clone();
    let s = rig.h.session(IP_A).await;

    // Login (Funnel), then Unlock, Ring and LostMode (tailnet).
    let login = rig.h.challenge_of(&rig.h.login_options(&s).await);
    let body = disarm_body(&rig.h.valid_assertion(&owner, &login));
    assert_result(&rig.disarm(&s, Some(&body)).await, 403, "passkey_rejected");
    for options in [
        rig.h.unlock_options(&Via::Tailnet).await,
        ring_options(&rig.h, &Via::Tailnet).await,
        rig.h.lost_mode_options(&Via::Tailnet).await,
    ] {
        let c = rig.h.challenge_of(&options);
        let body = disarm_body(&rig.h.valid_assertion(&owner, &c));
        assert_result(
            &rig.disarm(&Via::Tailnet, Some(&body)).await,
            403,
            "passkey_rejected",
        );
    }
    // User verification missing.
    let c = rig.h.challenge_of(&rig.disarm_options(&Via::Tailnet).await);
    let up_only = (owner.flags() & !UV) | UP;
    let body = disarm_body(&rig.h.assertion(&owner, &c, up_only, 0, Some(&OWNER_HANDLE)));
    assert_result(
        &rig.disarm(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    // A challenge that was never issued.
    let body = disarm_body(&rig.h.valid_assertion(&owner, &b64url(&[9u8; 32])));
    assert_result(
        &rig.disarm(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    // Five counted tailnet failures (the Funnel session has its own key): locked out.
    assert_result(
        &rig.held_disarm(
            &Via::Tailnet,
            &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
        )
        .await,
        429,
        "rate_limited",
    );
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true, "still armed");
}

/// A valid owner assertion over a fresh `IntruderDisarm` challenge (tailnet).
async fn fresh_disarm_assertion(rig: &IntruderRig) -> String {
    let options = rig.disarm_options(&Via::Tailnet).await;
    let c = rig.h.challenge_of(&options);
    rig.h.valid_assertion(&rig.h.owner.clone(), &c)
}

/// ITA22 (test 35): an `IntruderDisarm` challenge cannot unlock, ring or arm lost mode.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_challenge_is_no_other_purpose() {
    let rig = start_intruder(IntruderSpec {
        allow_unlock: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let a = fresh_disarm_assertion(&rig).await;
    assert_result(
        &rig.h.post_unlock(&Via::Tailnet, Some(&a)).await,
        403,
        "passkey_rejected",
    );
    let a = fresh_disarm_assertion(&rig).await;
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, Some(&ring_body(&a, None, None))).await,
        403,
        "passkey_rejected",
    );
    let a = fresh_disarm_assertion(&rig).await;
    assert_result(
        &rig.h.post_lost_mode(&Via::Tailnet, Some(&a)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(rig.double().start_count(), 0, "nothing rang");
}

/// ITA22 (test 35, D5, F7): a disarm while the alarm rings stops it and waits for the stop:
/// `{"result":"disarmed","stopped":true}`, the double's stop is recorded before the answer,
/// and the machine is disarmed (watching phase, no remaining time).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_while_ringing_stops_and_waits() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    fire(&rig, 3, 1).await;
    let body = rig.disarm_body_now(&Via::Tailnet).await;
    let r = rig.disarm(&Via::Tailnet, Some(&body)).await;
    assert_eq!(
        rig.double().stops(),
        vec![EndReason::Stopped],
        "stopped before the answer"
    );
    assert_result(&r, 200, "disarmed");
    let v = r.json();
    assert_eq!(v["stopped"], true, "{v}");
    assert_eq!(json_keys(&v), vec!["result", "stopped"], "{v}");
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
    assert_eq!(s["state"], "disarmed", "{s}");
    assert_eq!(s["remaining_s"], Value::Null, "{s}");
    rig.ticks(2).await;
    assert_eq!(rig.double().stops().len(), 1, "one stop only");
}

/// ITA22 (test 35, F7): a ring that never goes `Idle` within `STOP_DEADLINE_MS` →
/// `"restored": false` (bounded real-time wait on the blocking pool).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_reports_restored_false() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    fire(&rig, 3, 1).await;
    rig.double().idle_on_stop.store(false, Ordering::SeqCst);
    let body = rig.disarm_body_now(&Via::Tailnet).await;
    let r = rig.disarm(&Via::Tailnet, Some(&body)).await;
    assert_result(&r, 200, "disarmed");
    let v = r.json();
    assert_eq!(v["stopped"], true, "{v}");
    assert_eq!(v["restored"], false, "{v}");
    assert_eq!(rig.double().stops(), vec![EndReason::Stopped]);
    assert_eq!(rig.status().await["armed"], false);
}

/// ITA22 (test 35, Q7): the kill switch never refuses a disarm.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_under_kill_switch() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.engage_kill_switch();
    rig.ready_locked().await;
    assert_eq!(rig.status().await["reason"], "kill_switch");
    assert_result(&rig.disarm_now(&Via::Tailnet).await, 200, "disarmed");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], false);
}

/// ITA22 (test 35, F10): a state directory the write refuses (group-writable) →
/// `503 state_not_saved` after the assertion; still armed, and the file still says armed.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_write_failure_unsafe_dir() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        state_dir: Some("alarm"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["armed"], true);
    rig.chmod_state_dir(0o770);
    assert_result(&rig.disarm_now(&Via::Tailnet).await, 503, "state_not_saved");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true, "still armed");
    let file = std::fs::read_to_string(&rig.state_path).unwrap();
    assert!(file.contains("\"armed\":true"), "{file}");
    assert_eq!(
        count_lines(&logs.text(), "intruder alarm disarmed"),
        0,
        "{}",
        logs.text()
    );
    rig.chmod_state_dir(0o700);
}

/// ITA22 (test 35, F10): a read-only state directory → `503 state_not_saved`, still armed
/// (skipped as root).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_write_failure_read_only_dir() {
    if running_as_root() {
        return;
    }
    let rig = start_intruder(IntruderSpec {
        state_dir: Some("alarm"),
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.chmod_state_dir(0o500);
    assert_result(&rig.disarm_now(&Via::Tailnet).await, 503, "state_not_saved");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], true, "still armed");
    rig.chmod_state_dir(0o700);
}

/// ITA22 (test 35): a Funnel session disarms with a challenge bound to it (`path=funnel`).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_over_funnel_session() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        allow_funnel: true,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    let s = rig.h.session(IP_A).await;
    assert_result(&rig.disarm_now(&s).await, 200, "disarmed");
    let text = logs.text();
    let lines = lines_with(&text, "intruder alarm disarmed source=phone");
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].contains("funnel"), "{}", lines[0]);
}

/// ITA23 (D5): stopping a ringing alarm needs no passkey: `/api/ring/stop` ends it and the
/// alarm stays armed (the card's stop button).
#[tokio::test(start_paused = true)]
async fn test_ita22_stop_through_ring_stop_keeps_armed() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    fire(&rig, 3, 1).await;
    let r = ring::ring_stop(&rig.h, &Via::Tailnet).await;
    assert_result(&r, 200, "stopped");
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["state"], "watching", "{s}");
}

// ---------------------------------------------------------------------------------------
// Test 37 — route/engine race (ITA21, ITA22; §1c.2, R4b-1, R4b-4)
// ---------------------------------------------------------------------------------------

/// Brings the rig (threshold 1, armed, locked) to "our own alarm ring still playing while the
/// machine watches again": one typo rings, then a GUI-style disarm and re-arm through the state
/// file with `idle_on_stop = false`, so the double keeps the intruder ring `Stopping` and
/// `refuse_while_busy` refuses any start while it does.
async fn own_ring_still_stopping(rig: &IntruderRig) {
    rig.ready_locked().await;
    fire(rig, 1, 1).await;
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
}

/// Waits (real time, bounded) until the trigger sits in its blocking-pool `stop_and_wait`:
/// the double recorded the trigger's stop, the second one.
async fn wait_trigger_in_stop_and_wait(rig: &IntruderRig) {
    rig.push_typo();
    let double = Arc::clone(rig.double());
    let mut seen = false;
    for _ in 0..80 {
        rig.advance(100).await;
        if double.stops().len() >= 2 {
            seen = true;
            break;
        }
    }
    assert!(
        seen,
        "the trigger waits for our own stopping ring (stop_and_wait): {:?}",
        double.stops()
    );
}

/// Releases the double after `ms` real milliseconds from a helper thread: later stops end at
/// once, and the current phase becomes `Idle`.
fn release_after(double: &Arc<AlarmControl>, ms: u64) -> std::thread::JoinHandle<()> {
    let double = Arc::clone(double);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        double.idle_on_stop.store(true, Ordering::SeqCst);
        double.set_phase(RingPhase::Idle);
    })
}

/// Pumps the scheduler in real time (never moving the clock) until `task` finishes; `false`
/// after [`REAL_WAIT`].
async fn finished_real<T>(task: &tokio::task::JoinHandle<T>) -> bool {
    let start = std::time::Instant::now();
    while !task.is_finished() {
        if start.elapsed() >= REAL_WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
        intruder::pump().await;
    }
    true
}

/// ITA22 (test 37, R4b-1): a disarm route started while the engine's trigger holds the
/// transition lock inside a blocking-pool `stop_and_wait` waits for it; it completes after the
/// trigger (the second start happened first), answers from the state it found under the lock
/// (`stopped: true`, the new ring), with exactly one transition per actor: one second start and
/// no `ring failed` line from the engine, one attributed phone line and no engine disarm line.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_waits_for_the_transition_lock() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        ..IntruderSpec::default()
    })
    .await;
    own_ring_still_stopping(&rig).await;
    let body = rig.disarm_body_now(&Via::Tailnet).await;
    wait_trigger_in_stop_and_wait(&rig).await;
    let route_task = spawn_exchange(
        &rig.h.path,
        request_bytes(
            &Via::Tailnet,
            "POST",
            DISARM_PATH,
            &[("X-Soos-Action", "intruder-disarm"), ("Origin", ORIGIN)],
            Some(&body),
        ),
    );
    let helper = release_after(rig.double(), 100);
    // Before the release the route cannot finish: the trigger holds the lock.
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(40) {
        std::thread::sleep(Duration::from_millis(2));
        intruder::pump().await;
    }
    assert!(!route_task.is_finished(), "the route waits for the lock");
    assert!(finished_real(&route_task).await, "the route completes");
    helper.join().unwrap();
    let Outcome::Response(r) = route_task.await.unwrap() else {
        panic!("no response");
    };
    assert_eq!(
        rig.double().start_count(),
        2,
        "the trigger's start came before the route's answer"
    );
    assert_eq!(rig.double().starts()[1].volume_percent(), 100);
    assert_result(&r, 200, "disarmed");
    assert_eq!(r.json()["stopped"], true, "{}", r.result_or_body());
    rig.ticks(2).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], false, "{s}");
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
    let phone = lines_with(&text, "intruder alarm disarmed source=phone");
    assert_eq!(phone.len(), 1, "{text}");
    assert!(phone[0].contains("credential="), "{}", phone[0]);
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=pc"),
        1,
        "only the earlier GUI-style disarm: {text}"
    );
}

/// ITA21 (test 37): an arm route during a trigger waits for the transition lock and answers
/// `already_armed`.
#[tokio::test(start_paused = true)]
async fn test_ita21_arm_waits_for_the_transition_lock() {
    let rig = start_intruder(IntruderSpec {
        threshold: 1,
        ..IntruderSpec::default()
    })
    .await;
    own_ring_still_stopping(&rig).await;
    wait_trigger_in_stop_and_wait(&rig).await;
    let route_task = spawn_exchange(
        &rig.h.path,
        request_bytes(
            &rig.h.signed_in(&Via::Tailnet),
            "POST",
            ARM_PATH,
            &[("X-Soos-Action", "intruder-arm")],
            None,
        ),
    );
    let helper = release_after(rig.double(), 100);
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(40) {
        std::thread::sleep(Duration::from_millis(2));
        intruder::pump().await;
    }
    assert!(!route_task.is_finished(), "the route waits for the lock");
    assert!(finished_real(&route_task).await, "the route completes");
    helper.join().unwrap();
    let Outcome::Response(r) = route_task.await.unwrap() else {
        panic!("no response");
    };
    assert_result(&r, 200, "already_armed");
    assert_eq!(rig.double().start_count(), 2);
}

/// ITA22 (test 37, R4b-4): a GUI-style write of `armed: false` placed before the route's lock
/// is re-read under the lock: the route steps `Disarm` with the engine line `source=pc`, then
/// answers `already_disarmed` (no phone line).
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_rereads_the_state_file_under_the_lock() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let body = rig.disarm_body_now(&Via::Tailnet).await;
    rig.set_armed_file(false);
    let r = rig.disarm(&Via::Tailnet, Some(&body)).await;
    assert_result(&r, 200, "already_disarmed");
    rig.ticks(2).await;
    assert_eq!(rig.status().await["armed"], false);
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=pc"),
        1,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm disarmed source=phone"),
        0,
        "{text}"
    );
}

/// ITA22 (auditor constraint C26 of part 1c): a phone disarm while a **find** ring plays (the
/// alarm armed and watching) answers `200 disarmed` with no `stopped` key; the find ring is
/// never stopped by a disarm and keeps playing.
#[tokio::test(start_paused = true)]
async fn test_ita22_disarm_leaves_a_find_ring_alone() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let options = ring_options(&rig.h, &Via::Tailnet).await;
    let challenge = rig.h.challenge_of(&options);
    let assertion = rig.h.valid_assertion(&rig.h.owner.clone(), &challenge);
    let r = ring_start(
        &rig.h,
        &Via::Tailnet,
        Some(&ring_body(&assertion, None, None)),
    )
    .await;
    assert_result(&r, 200, "ringing");
    assert_eq!(rig.double().start_count(), 1, "the find ring plays");
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["state"], "watching", "{s}");

    let r = rig.disarm_now(&Via::Tailnet).await;
    assert_result(&r, 200, "disarmed");
    assert_eq!(
        json_keys(&r.json()),
        vec!["result"],
        "no stopped key: {}",
        r.result_or_body()
    );
    assert!(
        rig.double().stops().is_empty(),
        "{:?}",
        rig.double().stops()
    );
    let phase = soos_ring::RingControl::phase(rig.double().as_ref());
    assert!(matches!(phase, RingPhase::Ringing { .. }), "{phase:?}");
    rig.ticks(2).await;
    assert!(
        rig.double().stops().is_empty(),
        "the engine leaves the find ring alone too: {:?}",
        rig.double().stops()
    );
    assert_eq!(rig.status().await["armed"], false);
    let ring = rig.h.get("/api/ring").await;
    assert_eq!(ring.json()["state"], "ringing", "{}", ring.result_or_body());
}
