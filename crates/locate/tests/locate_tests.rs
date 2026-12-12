//! Contract tests of `soos-locate` (GitHub #679; matrix LOC1–LOC8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use soos_locate::geoclue::{
    fix_from_properties, GeoClueSource, DESKTOP_ID, MAX_POLLS, POLL_INTERVAL_MS,
};
use soos_locate::mock::{Script, ScriptedSource};
use soos_locate::{
    locate_within, Fix, GateRefusal, LocateError, LocateGate, LocateMode, LocateOutcome,
    PositionSource, LOCATE_DEADLINE_MS, LOCATE_MIN_INTERVAL_MS, SYSTEM_BUS_ADDRESS,
};
use tokio::time::Instant;
use zbus::{OwnedVariant, Variant};

const PARIS: (f64, f64) = (48.856_613, 2.352_222);

fn deadline() -> Duration {
    Duration::from_millis(LOCATE_DEADLINE_MS)
}

/// LOC1: `locate` is `off` by default; only the exact words `off` and `on_request` parse.
#[test]
fn test_loc1_mode_words() {
    assert_eq!(LocateMode::default(), LocateMode::Off);
    assert!(!LocateMode::Off.enabled());
    assert!(LocateMode::OnRequest.enabled());
    assert_eq!(LocateMode::parse("off"), Some(LocateMode::Off));
    assert_eq!(LocateMode::parse("on_request"), Some(LocateMode::OnRequest));
    for bad in [
        "",
        "on",
        "On_Request",
        "ON_REQUEST",
        "always",
        "true",
        "on-request",
        " off",
        "off ",
    ] {
        assert_eq!(LocateMode::parse(bad), None, "{bad:?}");
    }
}

/// LOC2: a fix is bounded; out-of-range, non-finite or too coarse values are `NoFix`; the body
/// has exactly the four fields of the issue plus the result word.
#[test]
fn test_loc2_fix_bounds_and_body() {
    let fix = Fix::new(PARIS.0, PARIS.1, 34.2, 1_765_500_000).unwrap();
    assert_eq!(
        String::from_utf8(fix.response_body()).unwrap(),
        "{\"result\":\"located\",\"latitude\":48.856613,\"longitude\":2.352222,\"accuracy_m\":35,\"fixed_at\":1765500000}"
    );
    let body: serde_json::Value = serde_json::from_slice(&fix.response_body()).unwrap();
    let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 5);
    for (lat, lon, acc) in [
        (90.0, 180.0, 0.0),
        (-90.0, -180.0, 1_000_000.0),
        (0.0, 0.0, 0.4),
    ] {
        assert!(Fix::new(lat, lon, acc, 0).is_ok(), "{lat} {lon} {acc}");
    }
    for (lat, lon, acc) in [
        (90.000_001, 0.0, 1.0),
        (-90.5, 0.0, 1.0),
        (0.0, 180.5, 1.0),
        (0.0, -181.0, 1.0),
        (f64::NAN, 0.0, 1.0),
        (0.0, f64::INFINITY, 1.0),
        (0.0, 0.0, f64::NAN),
        (0.0, 0.0, -1.0),
        (0.0, 0.0, 1_000_000.5),
    ] {
        assert_eq!(
            Fix::new(lat, lon, acc, 0).err(),
            Some(LocateError::NoFix),
            "{lat} {lon} {acc}"
        );
    }
    let zero = Fix::new(0.0, 0.0, 0.0, 0).unwrap();
    assert_eq!(
        String::from_utf8(zero.response_body()).unwrap(),
        "{\"result\":\"located\",\"latitude\":0.000000,\"longitude\":0.000000,\"accuracy_m\":0,\"fixed_at\":0}"
    );
}

/// LOC3: `Debug` of a fix and of a result holding one never shows a coordinate digit.
#[test]
fn test_loc3_debug_is_redacted() {
    let fix = Fix::new(PARIS.0, PARIS.1, 34.2, 1_765_500_000).unwrap();
    assert_eq!(format!("{fix:?}"), "Fix(<redacted>)");
    let result: Result<Fix, LocateError> = Ok(fix);
    let text = format!("{result:?} {result:#?}");
    for needle in ["48", "856", "2.35", "352", "34", "1765"] {
        assert!(!text.contains(needle), "{text}");
    }
}

/// LOC4: the deadline: a source that never answers is `Timeout` at the deadline, not before; a
/// source just under it answers.
#[tokio::test(start_paused = true)]
async fn test_loc4_deadline() {
    let source = ScriptedSource::new(Script::Hang);
    let started = Instant::now();
    assert_eq!(
        locate_within(&source, deadline()).await.err(),
        Some(LocateError::Timeout)
    );
    assert_eq!(started.elapsed(), deadline());

    let slow = ScriptedSource::new(Script::Fix(PARIS.0, PARIS.1, 20.0, 1));
    slow.set_delay(deadline() - Duration::from_millis(1));
    assert!(locate_within(&slow, deadline()).await.is_ok());
    slow.set_delay(deadline() + Duration::from_millis(1));
    assert_eq!(
        locate_within(&slow, deadline()).await.err(),
        Some(LocateError::Timeout)
    );
    assert_eq!(LOCATE_DEADLINE_MS, 15_000);
}

/// LOC5: every typed error passes through, with its status, word and audit outcome.
#[tokio::test(start_paused = true)]
async fn test_loc5_typed_errors() {
    let expected = [
        (
            LocateError::Unavailable,
            503,
            "locate_unavailable",
            LocateOutcome::Unavailable,
            "unavailable",
        ),
        (
            LocateError::Denied,
            503,
            "locate_denied",
            LocateOutcome::Denied,
            "denied",
        ),
        (
            LocateError::Timeout,
            504,
            "locate_timeout",
            LocateOutcome::Timeout,
            "timeout",
        ),
        (
            LocateError::NoFix,
            503,
            "locate_no_fix",
            LocateOutcome::NoFix,
            "no_fix",
        ),
    ];
    let source = ScriptedSource::new(Script::Hang);
    for (error, status, word, outcome, audit) in expected {
        source.set(Script::Fail(error));
        let result = locate_within(&source, deadline()).await;
        assert_eq!(result.as_ref().err(), Some(&error));
        assert_eq!((error.status(), error.word()), (status, word));
        assert_eq!(LocateOutcome::of(&result), outcome);
        assert_eq!(outcome.as_str(), audit);
    }
    source.set(Script::Fix(1.0, 2.0, 3.0, 4));
    let answered = locate_within(&source, deadline()).await;
    assert_eq!(LocateOutcome::of(&answered), LocateOutcome::Answered);
    assert_eq!(LocateOutcome::Answered.as_str(), "answered");
    assert_eq!(LocateOutcome::from(GateRefusal::Busy).as_str(), "busy");
    assert_eq!(
        LocateOutcome::from(GateRefusal::TooSoon).as_str(),
        "rate_limited"
    );
    assert_eq!(LocateOutcome::Refused.as_str(), "refused");
    assert_eq!(source.calls(), 5);
}

/// LOC6: the gate: one fix in flight, one start per interval, a dropped guard frees it.
#[tokio::test(start_paused = true)]
async fn test_loc6_gate() {
    let gate = Arc::new(LocateGate::new());
    let t0 = Instant::now();
    assert_eq!(gate.check(t0), Ok(()));
    let in_flight = gate.begin(t0).unwrap();
    assert_eq!(gate.check(t0), Err(GateRefusal::Busy));
    assert_eq!(
        gate.begin(t0 + Duration::from_secs(60)).err(),
        Some(GateRefusal::Busy)
    );
    drop(in_flight);
    let interval = Duration::from_millis(LOCATE_MIN_INTERVAL_MS);
    assert_eq!(
        gate.check(t0 + interval - Duration::from_millis(1)),
        Err(GateRefusal::TooSoon)
    );
    assert_eq!(gate.check(t0 + interval), Ok(()));
    let second = gate.begin(t0 + interval).unwrap();
    drop(second);
    assert_eq!(
        (GateRefusal::Busy.status(), GateRefusal::Busy.word()),
        (409, "locate_busy")
    );
    assert_eq!(
        (GateRefusal::TooSoon.status(), GateRefusal::TooSoon.word()),
        (429, "rate_limited")
    );
    // A guard dropped by a cancelled task frees the gate too.
    let gate2 = Arc::clone(&gate);
    let later = t0 + interval * 3;
    let task = tokio::spawn(async move {
        let _guard = gate2.begin(later).unwrap();
        std::future::pending::<()>().await;
    });
    tokio::task::yield_now().await;
    assert_eq!(gate.check(later + interval * 2), Err(GateRefusal::Busy));
    task.abort();
    let _ = task.await;
    assert_eq!(gate.check(later + interval * 2), Ok(()));
}

fn variant(value: Variant<'_>) -> OwnedVariant {
    OwnedVariant::try_from(value).unwrap()
}

fn location(lat: f64, lon: f64, acc: f64) -> HashMap<String, OwnedVariant> {
    HashMap::from([
        ("Latitude".to_string(), variant(Variant::from(lat))),
        ("Longitude".to_string(), variant(Variant::from(lon))),
        ("Accuracy".to_string(), variant(Variant::from(acc))),
        (
            "Timestamp".to_string(),
            variant(Variant::from((1_765_500_000_u64, 12_u64))),
        ),
        ("Altitude".to_string(), variant(Variant::from(-f64::MAX))),
        ("Description".to_string(), variant(Variant::from("WiFi"))),
    ])
}

/// LOC7: the GeoClue reply decoder: a complete location object is a fix; a missing or mistyped
/// property, or a value out of range, is `NoFix`.
#[test]
fn test_loc7_geoclue_location_decoder() {
    let fix = fix_from_properties(location(PARIS.0, PARIS.1, 34.2)).unwrap();
    assert!(String::from_utf8(fix.response_body())
        .unwrap()
        .contains("\"fixed_at\":1765500000"));
    for missing in ["Latitude", "Longitude", "Accuracy", "Timestamp"] {
        let mut properties = location(PARIS.0, PARIS.1, 34.2);
        properties.remove(missing);
        assert_eq!(
            fix_from_properties(properties).err(),
            Some(LocateError::NoFix),
            "{missing}"
        );
        let mut properties = location(PARIS.0, PARIS.1, 34.2);
        properties.insert(missing.to_string(), variant(Variant::from("x")));
        assert_eq!(
            fix_from_properties(properties).err(),
            Some(LocateError::NoFix),
            "{missing} mistyped"
        );
    }
    assert_eq!(
        fix_from_properties(location(91.0, 0.0, 1.0)).err(),
        Some(LocateError::NoFix)
    );
    assert_eq!(
        fix_from_properties(location(0.0, 0.0, f64::INFINITY)).err(),
        Some(LocateError::NoFix)
    );
}

/// LOC8: the production source does no I/O when built, connects only to the pinned system bus
/// and is bounded on its own (`MAX_POLLS` × `POLL_INTERVAL_MS` equals the deadline).
#[test]
fn test_loc8_geoclue_source_is_lazy_and_pinned() {
    let source = GeoClueSource::new();
    assert_eq!(source.address(), SYSTEM_BUS_ADDRESS);
    assert_eq!(SYSTEM_BUS_ADDRESS, "unix:path=/run/dbus/system_bus_socket");
    assert_eq!(DESKTOP_ID, "soos-remote");
    assert_eq!(
        u64::from(MAX_POLLS) * POLL_INTERVAL_MS,
        LOCATE_DEADLINE_MS,
        "the adapter's own bound matches the deadline"
    );
    // Building the future does not run it: no connection until it is awaited.
    let future = source.fix();
    drop(future);
    let _: &dyn PositionSource = &source;
}
