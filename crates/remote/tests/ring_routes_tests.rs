//! Routes, CSRF, status document and strict body of the find-my-PC ring (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` sections 6.1 to 6.3, matrix RNG7, RNG12, RNG15; invariants
//! RNG-S9, RNG-F3, RNG-F4, RNG-F12). Same deterministic harness as the camera suites.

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

use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use harness::*;
use ring::*;
use soos_remote::http::{Method, RequestHead};
use soos_remote::routes::{
    accepts_body, allow_header, check_auth_csrf, check_read_fetch_metadata, check_ring_csrf,
    is_funnel_public, route, CsrfError, Route,
};
use soos_remote::{
    ACTION_CAMERA_STOP, ACTION_RING_OPTIONS, ACTION_RING_START, ACTION_RING_STOP,
    MAX_AUTH_BODY_BYTES, RING_RESTORE_DEADLINE_MS, RING_SESSION_CHECK_MS,
};
use soos_ring::mock::{Call, Op};
use soos_ring::{RingPhase, OUTPUT_PROBE_CACHE_MS, OUTPUT_PROBE_DEADLINE_MS};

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

// ---------------------------------------------------------------------------------------
// Pure route table and CSRF
// ---------------------------------------------------------------------------------------

#[test]
fn test_rng_route_table() {
    assert_eq!(soos_remote::routes::RING_PATH, "/api/ring");
    assert_eq!(
        soos_remote::routes::RING_OPTIONS_PATH,
        "/api/auth/ring/options"
    );
    assert_eq!(soos_remote::routes::RING_START_PATH, "/api/ring/start");
    assert_eq!(soos_remote::routes::RING_STOP_PATH, "/api/ring/stop");
    assert_eq!(ACTION_RING_OPTIONS, "ring-options");
    assert_eq!(ACTION_RING_START, "ring-start");
    assert_eq!(ACTION_RING_STOP, "ring-stop");

    assert_eq!(route(Method::Get, RING_PATH), Route::Ring);
    assert_eq!(route(Method::Head, RING_PATH), Route::Ring);
    assert_eq!(route(Method::Post, RING_PATH), Route::MethodNotAllowed);
    assert_eq!(route(Method::Other, RING_PATH), Route::MethodNotAllowed);
    assert_eq!(allow_header(RING_PATH), "GET, HEAD");
    for (path, expected) in [
        (RING_OPTIONS_PATH, Route::RingOptions),
        (RING_START_PATH, Route::RingStart),
        (RING_STOP_PATH, Route::RingStop),
    ] {
        assert_eq!(route(Method::Post, path), expected, "{path}");
        for m in [Method::Get, Method::Head, Method::Other] {
            assert_eq!(route(m, path), Route::MethodNotAllowed, "{path}");
        }
        assert_eq!(allow_header(path), "POST", "{path}");
    }
    for p in [
        "/api/ring/",
        "/api/rings",
        "/api/ring/start/",
        "/api/ring/stop/x",
        "/api/auth/ring",
        "/api/auth/ring/",
        "/API/ring",
        "/api/ring//start",
        "/api/ring/stream",
    ] {
        for m in [Method::Get, Method::Head, Method::Post] {
            assert_eq!(route(m, p), Route::NotFound, "{m:?} {p}");
        }
    }
    // Body: only POST /api/ring/start among the ring routes.
    assert!(accepts_body(Method::Post, RING_START_PATH));
    assert!(!accepts_body(Method::Get, RING_START_PATH));
    for p in [RING_PATH, RING_OPTIONS_PATH, RING_STOP_PATH] {
        assert!(!accepts_body(Method::Post, p), "{p}");
        assert!(!accepts_body(Method::Get, p), "{p}");
    }
    assert!(
        accepts_body(Method::Post, "/api/unlock"),
        "existing body routes unchanged"
    );
    // Nothing ring-related is public on the Funnel.
    for r in [
        Route::Ring,
        Route::RingOptions,
        Route::RingStart,
        Route::RingStop,
    ] {
        assert!(!is_funnel_public(r), "{r:?}");
    }
}

#[test]
fn test_rng_ring_stop_csrf_rules() {
    let a = ACTION_RING_STOP.as_bytes();
    let check = |headers: &[(&str, &[u8])]| {
        check_ring_csrf(
            &head(Method::Post, RING_STOP_PATH, headers),
            HOST,
            ACTION_RING_STOP,
        )
    };
    assert_eq!(check(&[("x-soos-action", a)]), Ok(()));
    assert_eq!(check(&[]), Err(CsrfError::MissingActionHeader));
    for wrong in [
        &b""[..],
        b"lock",
        b"unlock",
        b"ring-start",
        b"ring-options",
        b"camera-stop",
        b"RING-STOP",
        b"ring-stop ",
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
    // Any other action argument is refused, even with the matching header.
    for action in [
        "",
        "lock",
        "unlock",
        ACTION_RING_START,
        ACTION_RING_OPTIONS,
        ACTION_CAMERA_STOP,
    ] {
        let h = head(
            Method::Post,
            RING_STOP_PATH,
            &[("x-soos-action", action.as_bytes())],
        );
        assert_eq!(
            check_ring_csrf(&h, HOST, action),
            Err(CsrfError::MissingActionHeader),
            "{action:?}"
        );
    }
    // Options and start: the auth CSRF rules, Origin required.
    for action in [ACTION_RING_OPTIONS, ACTION_RING_START] {
        let with = head(
            Method::Post,
            RING_START_PATH,
            &[
                ("x-soos-action", action.as_bytes()),
                ("origin", b"https://pc.tail1234.ts.net"),
            ],
        );
        assert_eq!(check_auth_csrf(&with, HOST, action), Ok(()));
        let without = head(
            Method::Post,
            RING_START_PATH,
            &[("x-soos-action", action.as_bytes())],
        );
        assert_eq!(
            check_auth_csrf(&without, HOST, action),
            Err(CsrfError::OriginMismatch)
        );
    }
}

/// T-12 (audit constraint 23): `GET /api/ring` is a read route like the camera and battery
/// ones: a cross-site fetch is refused (the tailnet identity header is an ambient credential).
#[test]
fn test_rng_get_ring_refuses_cross_site_fetch_metadata() {
    for route in [Route::Ring, Route::Camera] {
        let check = |headers: &[(&str, &[u8])]| {
            check_read_fetch_metadata(&head(Method::Get, RING_PATH, headers), route)
        };
        assert_eq!(check(&[]), Ok(()), "{route:?}");
        assert_eq!(
            check(&[("sec-fetch-site", b"same-origin")]),
            Ok(()),
            "{route:?}"
        );
        assert_eq!(check(&[("sec-fetch-site", b"none")]), Ok(()), "{route:?}");
        for site in [&b"cross-site"[..], b"same-site", b"", b"SAME-ORIGIN"] {
            assert_eq!(
                check(&[("sec-fetch-site", site)]),
                Err(CsrfError::CrossSite),
                "{route:?} {site:?}"
            );
        }
        assert_eq!(
            check(&[
                ("sec-fetch-site", b"same-origin"),
                ("sec-fetch-site", b"same-origin")
            ]),
            Err(CsrfError::CrossSite),
            "{route:?}: a repeated header is refused"
        );
    }
}

// ---------------------------------------------------------------------------------------
// GET /api/ring
// ---------------------------------------------------------------------------------------

/// The constants of the ring in `soos-remote` (moved from `ring_gate_tests.rs`, deleted with the
/// cooldown and the hourly cap by GitHub #739).
#[test]
fn test_rng_remote_constants() {
    assert_eq!(RING_SESSION_CHECK_MS, 1_000);
    assert_eq!(RING_RESTORE_DEADLINE_MS, 4_000);
    assert_eq!(
        soos_remote::ring::RingSettings::default().watch_interval,
        Duration::from_millis(RING_SESSION_CHECK_MS)
    );
}

/// The keys of the status document; `retry_after_s` left with the cooldown (GitHub #739).
const STATUS_KEYS: [&str; 11] = [
    "default_duration_s",
    "default_volume_percent",
    "enabled",
    "max_duration_s",
    "max_volume_percent",
    "min_duration_s",
    "min_volume_percent",
    "output",
    "reachable",
    "remaining_s",
    "state",
];

/// RNG-F4: the status document of an idle, enabled ring.
#[tokio::test(start_paused = true)]
async fn test_rng_get_status_shape_idle() {
    let rig = start_ring(Options::passkeys()).await;
    let v = ring_state(&rig.h, &Via::Tailnet).await;
    assert_eq!(json_keys(&v), STATUS_KEYS.to_vec(), "{v}");
    assert_eq!(v["enabled"], true);
    assert_eq!(v["reachable"], true);
    assert_eq!(v["state"], "idle");
    assert_eq!(v["remaining_s"], Value::Null);
    assert_eq!(v["min_volume_percent"], 1);
    assert_eq!(v["max_volume_percent"], 100);
    // GitHub #741: the default ring volume is 60 %.
    assert_eq!(v["default_volume_percent"], 60);
    assert_eq!(v["min_duration_s"], 5);
    assert_eq!(v["max_duration_s"], 120);
    assert_eq!(v["default_duration_s"], 30);
    assert!(v.get("retry_after_s").is_none(), "{v}");
    assert_eq!(
        v["output"], "default_output",
        "the internal card is the default"
    );
    let head = rig.h.request("HEAD", RING_PATH, &[]).await;
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
}

#[tokio::test(start_paused = true)]
async fn test_rng_get_output_enum_names_the_internal_speaker_for_a_bluetooth_default() {
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    let r = rig.h.get_via(&Via::Tailnet, RING_PATH).await;
    assert_eq!(r.json()["output"], "internal_speaker");
    let text = r.result_or_body();
    for leak in [INTERNAL_NAME, BLUETOOTH_NAME, "alsa", "bluez", "pci-"] {
        assert!(
            !String::from_utf8_lossy(&r.body).contains(leak),
            "a device name leaked: {text}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn test_rng_get_status_while_ringing_and_after_end() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &ring_start_with(
            &rig.h,
            &Via::Tailnet,
            &rig.h.owner.clone(),
            Some(80),
            Some(30),
        )
        .await,
        200,
        "ringing",
    );
    let v = ring_state(&rig.h, &Via::Tailnet).await;
    assert_eq!(v["state"], "ringing");
    let remaining = v["remaining_s"]
        .as_u64()
        .expect("remaining_s while ringing");
    assert!((1..=30).contains(&remaining), "{v}");
    assert_eq!(v["output"], "default_output");
    assert_eq!(json_keys(&v), STATUS_KEYS.to_vec());
    // Right after the end the ring is idle again: no cooldown, no `retry_after_s` (GitHub #739).
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
    rig.wait_idle().await;
    let v = ring_state(&rig.h, &Via::Tailnet).await;
    assert_eq!(v["state"], "idle", "{v}");
    assert_eq!(v["remaining_s"], Value::Null, "{v}");
    assert_eq!(json_keys(&v), STATUS_KEYS.to_vec(), "{v}");
    assert!(v.get("retry_after_s").is_none(), "{v}");
}

/// GitHub #739: after a ring ended by timeout, `GET /api/ring` carries no `retry_after_s` key,
/// at the end and a few seconds later.
#[tokio::test(start_paused = true)]
async fn test_rng_status_has_no_retry_after() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &ring_start_with(&rig.h, &Via::Tailnet, &rig.h.owner.clone(), None, Some(5)).await,
        200,
        "ringing",
    );
    rig.advance(5_000).await;
    rig.wait_idle().await;
    for wait in [0, 3_000] {
        rig.advance(wait).await;
        let v = ring_state(&rig.h, &Via::Tailnet).await;
        assert_eq!(v["state"], "idle", "{v}");
        assert!(
            v.get("retry_after_s").is_none(),
            "no retry_after_s after an end: {v}"
        );
        assert_eq!(json_keys(&v), STATUS_KEYS.to_vec(), "{v}");
    }
}

#[tokio::test(start_paused = true)]
async fn test_rng_get_status_when_disabled_and_on_funnel() {
    // The ring is off: the document says so and every ring route refuses.
    let off = start_ring_with(
        Options::passkeys(),
        RingSpec {
            ring: false,
            ..RingSpec::default()
        },
    )
    .await;
    let v = ring_state(&off.h, &Via::Tailnet).await;
    assert_eq!(v["enabled"], false, "{v}");
    assert_eq!(v["reachable"], false, "{v}");
    assert_result(
        &ring_options(&off.h, &Via::Tailnet).await,
        403,
        "ring_disabled",
    );
    assert_result(
        &held_ring_start(&off.h, &Via::Tailnet, 300).await,
        403,
        "ring_disabled",
    );
    assert_result(
        &ring_stop(&off.h, &Via::Tailnet).await,
        403,
        "ring_disabled",
    );

    // Funnel: reachable follows allow_funnel (owner decision 2); anonymous callers log in first.
    let on = start_ring(Options::funnel()).await;
    let s = on.h.session(IP_A).await;
    let v = ring_state(&on.h, &s).await;
    assert_eq!(v["enabled"], true);
    assert_eq!(v["reachable"], true, "{v}");
    let anon = Via::funnel("203.0.113.99");
    assert_result(&on.h.get_via(&anon, RING_PATH).await, 403, "login_required");
    assert_result(&ring_options(&on.h, &anon).await, 403, "login_required");
    assert_result(&ring_stop(&on.h, &anon).await, 403, "login_required");
}

/// Parks the supervisor thread inside `op` until the returned sender fires.
fn park(rig: &RingRig, op: Op) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (in_tx, in_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    rig.mock.set_hook(op, move || {
        let _ = in_tx.send(());
        let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(20));
    });
    (in_rx, go_tx)
}

/// RNG-F12: while a start is in flight the probe answers at once with a null output.
#[tokio::test(start_paused = true)]
async fn test_rng_get_returns_null_output_while_starting() {
    let rig = start_ring(Options::passkeys()).await;
    let (in_hook, release) = park(&rig, Op::ForceLevel);
    let start = ring_default(&rig.h);
    let probe = async {
        rig.wait_for("the supervisor entered force_level", || {
            in_hook.try_recv().is_ok()
        })
        .await;
        let v = ring_state(&rig.h, &Via::Tailnet).await;
        release.send(()).unwrap();
        v
    };
    let (started, v) = tokio::join!(start, probe);
    assert_eq!(v["state"], "starting", "{v}");
    assert_eq!(v["output"], Value::Null, "{v}");
    assert_eq!(v["remaining_s"], Value::Null);
    assert_result(&started, 200, "ringing");
}

/// RNG-F12: a probe stuck in the audio server is bounded by `OUTPUT_PROBE_DEADLINE_MS`.
#[tokio::test(start_paused = true)]
async fn test_rng_get_probe_bounded_by_deadline() {
    let rig = start_ring(Options::passkeys()).await;
    let (in_hook, release) = park(&rig, Op::ListSinks);
    let get = rig.h.get_via(&Via::Tailnet, RING_PATH);
    let driver = async {
        rig.wait_for("the probe entered list_sinks", || {
            in_hook.try_recv().is_ok()
        })
        .await;
        rig.h.advance_ms(OUTPUT_PROBE_DEADLINE_MS + 100).await;
    };
    let (r, ()) = tokio::join!(get, driver);
    release.send(()).unwrap();
    assert_eq!(
        r.status, 200,
        "the status never hangs on a stuck audio server"
    );
    assert_eq!(r.json()["output"], Value::Null);
    assert_eq!(r.json()["state"], "idle");
}

/// RNG-F12: GET polling cannot spawn tools faster than `OUTPUT_PROBE_CACHE_MS`.
#[tokio::test(start_paused = true)]
async fn test_rng_get_probe_cached() {
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    let lists = |rig: &RingRig| {
        rig.mock
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::ListSinks))
            .count()
    };
    for _ in 0..5 {
        assert_eq!(
            ring_state(&rig.h, &Via::Tailnet).await["output"],
            "internal_speaker"
        );
    }
    assert_eq!(lists(&rig), 1, "five polls, one probe");
    rig.advance(OUTPUT_PROBE_CACHE_MS).await;
    assert_eq!(
        ring_state(&rig.h, &Via::Tailnet).await["output"],
        "internal_speaker"
    );
    assert_eq!(lists(&rig), 2, "the cache expired");
}

// ---------------------------------------------------------------------------------------
// Strict body (RNG-S9)
// ---------------------------------------------------------------------------------------

fn dummy_assertion() -> Value {
    json!({"id": "AAAA", "client_data_json": "AAAA", "authenticator_data": "AAAA", "signature": "AAAA"})
}

/// RNG-S9: unknown fields, negative, fractional, string, null, boolean, array and over-`u64`
/// numbers never reach `RingRequest::new`: `400 bad_request`, nothing started, nothing clamped.
#[tokio::test(start_paused = true)]
async fn test_rng_body_rejects_unknown_fields_negative_float_string_null() {
    let a = dummy_assertion().to_string();
    let bodies: Vec<(String, String)> = vec![
        ("unknown field".into(), format!("{{\"assertion\":{a},\"extra\":1}}")),
        ("negative volume".into(), format!("{{\"volume_percent\":-1,\"assertion\":{a}}}")),
        ("fractional volume".into(), format!("{{\"volume_percent\":50.5,\"assertion\":{a}}}")),
        ("float-looking volume".into(), format!("{{\"volume_percent\":1e2,\"assertion\":{a}}}")),
        ("string volume".into(), format!("{{\"volume_percent\":\"50\",\"assertion\":{a}}}")),
        ("null volume".into(), format!("{{\"volume_percent\":null,\"assertion\":{a}}}")),
        ("bool volume".into(), format!("{{\"volume_percent\":true,\"assertion\":{a}}}")),
        ("array volume".into(), format!("{{\"volume_percent\":[50],\"assertion\":{a}}}")),
        ("over u64 volume".into(), format!("{{\"volume_percent\":18446744073709551616,\"assertion\":{a}}}")),
        ("negative duration".into(), format!("{{\"duration_s\":-5,\"assertion\":{a}}}")),
        ("fractional duration".into(), format!("{{\"duration_s\":30.5,\"assertion\":{a}}}")),
        ("string duration".into(), format!("{{\"duration_s\":\"30\",\"assertion\":{a}}}")),
        ("null duration".into(), format!("{{\"duration_s\":null,\"assertion\":{a}}}")),
        ("assertion missing".into(), "{\"volume_percent\":50}".into()),
        ("assertion not an object".into(), "{\"assertion\":\"x\"}".into()),
        ("assertion unknown field".into(), "{\"assertion\":{\"id\":\"AAAA\",\"client_data_json\":\"AAAA\",\"authenticator_data\":\"AAAA\",\"signature\":\"AAAA\",\"x\":1}}".to_string()),
        ("assertion missing signature".into(), "{\"assertion\":{\"id\":\"AAAA\",\"client_data_json\":\"AAAA\",\"authenticator_data\":\"AAAA\"}}".into()),
        ("array body".into(), "[]".into()),
        ("null body".into(), "null".into()),
        ("not json".into(), "volume=50".into()),
    ];
    for (label, body) in bodies {
        let control = ScriptedControl::ok();
        let rig = start_ring_with(
            Options::passkeys(),
            RingSpec {
                control: Some(control.clone()),
                ..RingSpec::default()
            },
        )
        .await;
        let options = ring_options(&rig.h, &Via::Tailnet).await;
        assert_eq!(options.status, 200, "{label}");
        let r = ring_start(&rig.h, &Via::Tailnet, Some(&body)).await;
        assert_result(&r, 400, "bad_request");
        assert_eq!(control.start_count(), 0, "{label}: nothing started");
    }
}

/// RNG-S9 / section 6.1 step 10: out-of-range values are `400 invalid_volume` or
/// `400 invalid_duration`, never clamped, count no failure and leave the challenge unconsumed.
#[tokio::test(start_paused = true)]
async fn test_rng_out_of_range_values_are_refused_without_a_failure() {
    let control = ScriptedControl::ok();
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    let owner = rig.h.owner.clone();
    let options = ring_options(&rig.h, &Via::Tailnet).await;
    let challenge = rig.h.challenge_of(&options);
    let assertion = rig.h.valid_assertion(&owner, &challenge);
    let body = |v: Option<u64>, d: Option<u64>| {
        ring_body(&assertion, v.map(Value::from), d.map(Value::from))
    };
    // More refusals than the lockout allows failures: none of them counts.
    for v in [0_u64, 101, 200, 65_536, u64::MAX] {
        assert_result(
            &ring_start(&rig.h, &Via::Tailnet, Some(&body(Some(v), None))).await,
            400,
            "invalid_volume",
        );
    }
    for d in [0_u64, 4, 121, 65_536, u64::MAX] {
        assert_result(
            &ring_start(&rig.h, &Via::Tailnet, Some(&body(None, Some(d)))).await,
            400,
            "invalid_duration",
        );
    }
    assert_eq!(
        control.start_count(),
        0,
        "nothing reached the supervisor, nothing was clamped"
    );
    // The same, still unconsumed, challenge starts the ring with valid values.
    let r = ring_start(&rig.h, &Via::Tailnet, Some(&body(Some(1), Some(5)))).await;
    assert_result(&r, 200, "ringing");
    let starts = control.starts.lock().unwrap().clone();
    assert_eq!(starts.len(), 1);
    assert_eq!(
        (starts[0].volume_percent(), starts[0].duration()),
        (1, Duration::from_secs(5))
    );
}

/// Absent fields mean the defaults (60 % since GitHub #741, 30 s); the bounds are accepted exactly.
#[tokio::test(start_paused = true)]
async fn test_rng_absent_fields_use_the_defaults_and_bounds_are_inclusive() {
    for (volume, duration, expected) in [
        (None, None, (60, 30)),
        (Some(1), Some(5), (1, 5)),
        (Some(100), Some(120), (100, 120)),
        (Some(37), None, (37, 30)),
        (None, Some(61), (60, 61)),
    ] {
        let control = ScriptedControl::ok();
        let rig = start_ring_with(
            Options::passkeys(),
            RingSpec {
                control: Some(control.clone()),
                ..RingSpec::default()
            },
        )
        .await;
        let owner = rig.h.owner.clone();
        assert_eq!(
            ring_start_with(&rig.h, &Via::Tailnet, &owner, volume, duration)
                .await
                .status,
            200
        );
        let got = control.starts.lock().unwrap()[0];
        assert_eq!((got.volume_percent(), got.duration().as_secs()), expected);
    }
}

#[tokio::test(start_paused = true)]
async fn test_rng_start_body_too_large_is_413() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, MAX_AUTH_BODY_BYTES + 1).await,
        413,
        "body_too_large",
    );
    // The stop route takes no body.
    let r = rig
        .h
        .send(
            &Via::Tailnet,
            "POST",
            RING_STOP_PATH,
            &[("X-Soos-Action", "ring-stop")],
            Some("{}"),
        )
        .await;
    assert_eq!(r.status, 413, "{}", r.result_or_body());
    assert_eq!(rig.control.phase(), RingPhase::Idle);
}
