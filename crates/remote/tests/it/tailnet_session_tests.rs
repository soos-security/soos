//! Contract tests of the web session required on the state-changing tailnet routes of
//! `soos-remote` (second half of remedy (a) of security review 2026-11-10 finding RIDN-01,
//! GitHub #601, tracked by GitHub #751; owner decisions of 2026-12-10, #601 Q1 a / Q2 a; ADR
//! "[2026-12-12] A Web Session Is Required on the State-Changing Tailnet Routes"; matrix
//! RTSR1-RTSR8).
//!
//! The self-origin refusal (GitHub #601) closes the local-account path; this is the defence in
//! depth should the address check ever be bypassed: with `rp_id` configured, `POST /api/lock`,
//! `/api/alerts/ack`, `/api/push/subscribe`, `/api/push/unsubscribe`, `/api/push/test`,
//! `/api/camera/stop`, `/api/ring/stop` and `/api/intruder-alarm/arm` need a valid web session
//! on the tailnet path too, the read routes stay open, and the passkey login ceremony is served
//! on the tailnet. Without `rp_id` no passkey and so no session can exist: those routes keep
//! their one-tap tailnet behaviour.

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

use std::sync::Arc;

use harness::*;
use passkey::Authenticator;
use soos_remote::assets::AssetId;
use soos_remote::routes::{requires_tailnet_session, Route};

/// Every state-changing tailnet route of the rule: path and `X-Soos-Action` value.
const GUARDED: [(&str, &str); 8] = [
    ("/api/lock", "lock"),
    ("/api/alerts/ack", "alerts-ack"),
    ("/api/push/subscribe", "push-subscribe"),
    ("/api/push/unsubscribe", "push-unsubscribe"),
    ("/api/push/test", "push-test"),
    ("/api/camera/stop", "camera-stop"),
    ("/api/ring/stop", "ring-stop"),
    ("/api/intruder-alarm/arm", "intruder-arm"),
];

/// The read routes that stay open on the tailnet without a session.
const READS: [&str; 8] = [
    "/api/status",
    "/api/auth/state",
    "/api/alerts",
    "/api/push",
    "/api/camera",
    "/api/battery",
    "/api/offline",
    "/api/passkeys",
];

fn lock_calls(h: &Harness) -> usize {
    h.source.0.lock_ids.lock().unwrap().len()
}

async fn post(h: &Harness, via: &Via, path: &str, action: &str) -> HttpResponse {
    h.send(via, "POST", path, &[("X-Soos-Action", action)], None)
        .await
}

/// RTSR1: the rule names exactly the eight state-changing routes of the decision, the two locate
/// routes (GitHub #679) and the one read that needs a session, the history (GitHub #921, ACT12).
#[test]
fn test_rtsr1_requires_tailnet_session_names_exactly_the_state_changing_routes() {
    let guarded = [
        Route::Lock,
        Route::AlertsAck,
        Route::PushSubscribe,
        Route::PushUnsubscribe,
        Route::PushTest,
        Route::CameraStop,
        Route::RingStop,
        Route::IntruderArm,
        Route::LocateOptions,
        Route::Locate,
        Route::Activity,
    ];
    for route in guarded {
        assert!(requires_tailnet_session(route), "{route:?} needs a session");
    }
    let open = [
        Route::Asset(AssetId::Index),
        Route::Status,
        Route::Events,
        Route::Unlock,
        Route::AuthState,
        Route::LoginOptions,
        Route::LoginVerify,
        Route::Logout,
        Route::UnlockOptions,
        Route::RegisterOptions,
        Route::RegisterVerify,
        Route::Alerts,
        Route::Push,
        Route::Camera,
        Route::CameraOptions,
        Route::CameraStart,
        Route::Ring,
        Route::RingOptions,
        Route::RingStart,
        Route::IntruderAlarm,
        Route::IntruderDisarmOptions,
        Route::IntruderDisarm,
        Route::LostModeOptions,
        Route::LostMode,
        Route::CameraStream,
        Route::Battery,
        Route::Offline,
        Route::Passkeys,
        Route::AssetLinks,
        Route::NotFound,
        Route::MethodNotAllowed,
    ];
    for route in open {
        assert!(
            !requires_tailnet_session(route),
            "{route:?} keeps its tailnet behaviour (reads, or a fresh passkey per action)"
        );
    }
}

/// RTSR2: with `rp_id` configured, every guarded route without a session is `403
/// login_required` on the tailnet, before any route work (no lock is attempted), and an
/// unknown cookie is no session.
#[tokio::test(start_paused = true)]
async fn test_rtsr2_guarded_routes_without_a_session_are_login_required() {
    let h = Harness::start_with(Options::passkeys()).await;
    let forged = Via::TailnetSession(
        "__Host-soos_session=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string(),
    );
    for via in [Via::Tailnet, forged] {
        for (path, action) in GUARDED {
            let r = post(&h, &via, path, action).await;
            assert_eq!(r.status, 403, "{path} via {via:?}: {}", r.result_or_body());
            assert_eq!(r.result(), "login_required", "{path} via {via:?}");
            assert!(r.header("set-cookie").is_none(), "{path}: no cookie set");
        }
    }
    assert_eq!(lock_calls(&h), 0, "no lock was attempted without a session");
}

/// RTSR3: the read routes stay open on the tailnet without a session.
#[tokio::test(start_paused = true)]
async fn test_rtsr3_read_routes_stay_open_without_a_session() {
    let h = Harness::start_with(Options::passkeys()).await;
    for path in READS {
        let r = h.get_via(&Via::Tailnet, path).await;
        assert_eq!(r.status, 200, "{path}: {}", r.result_or_body());
    }
}

/// RTSR4: the passkey login ceremony is served on the tailnet; its cookie opens the guarded
/// routes (the lock is served and reaches logind).
#[tokio::test(start_paused = true)]
async fn test_rtsr4_tailnet_login_opens_the_guarded_routes() {
    let h = Harness::start_with(Options::passkeys()).await;
    let via = h.tailnet_session().await;
    let r = h
        .send(
            &via,
            "POST",
            "/api/lock",
            &[("X-Soos-Action", "lock")],
            None,
        )
        .await;
    assert_eq!(r.status, 202, "{}", r.result_or_body());
    assert_eq!(r.result(), "lock_requested");
    assert_eq!(lock_calls(&h), 1, "the signed-in lock reached logind");
    for (path, action) in GUARDED {
        let r = post(&h, &via, path, action).await;
        assert_ne!(
            r.result(),
            "login_required",
            "{path}: a valid session passes the gate"
        );
    }
}

/// RTSR5: a rejected tailnet login assertion is `403 passkey_rejected` and issues no cookie.
#[tokio::test(start_paused = true)]
async fn test_rtsr5_rejected_tailnet_login_issues_no_session() {
    let h = Harness::start_with(Options::passkeys()).await;
    let options = h.login_options(&Via::Tailnet).await;
    let challenge = h.challenge_of(&options);
    let stranger = Authenticator::device(0x70, b"never-registered");
    let body = h.valid_assertion(&stranger, &challenge);
    let r = h.post_login(&Via::Tailnet, &body).await;
    assert_eq!(r.status, 403, "{}", r.result_or_body());
    assert_eq!(r.result(), "passkey_rejected");
    assert!(r.header("set-cookie").is_none());
}

/// RTSR6: `GET /api/auth/state` on the tailnet names the rule and the session; a tailnet
/// logout ends the session and the guarded routes are refused again.
#[tokio::test(start_paused = true)]
async fn test_rtsr6_auth_state_and_tailnet_logout() {
    let h = Harness::start_with(Options::passkeys()).await;
    let before = h.auth_state(&Via::Tailnet).await.json();
    assert_eq!(before["mode"], "tailnet");
    assert_eq!(before["authenticated"], true, "reads stay open");
    assert_eq!(before["session_required"], true);
    assert_eq!(before["session"], false);

    let via = h.tailnet_session().await;
    let during = h.auth_state(&via).await.json();
    assert_eq!(during["session_required"], true);
    assert_eq!(during["session"], true);

    let out = h.logout(&via).await;
    assert_eq!(out.status, 200, "{}", out.result_or_body());
    assert_eq!(out.result(), "logged_out");
    let cleared = out.header("set-cookie").expect("the cookie is cleared");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    let r = post(&h, &via, "/api/lock", "lock").await;
    assert_eq!(r.status, 403);
    assert_eq!(
        r.result(),
        "login_required",
        "the old cookie no longer opens"
    );
    assert_eq!(lock_calls(&h), 0);
}

/// RTSR7: without `rp_id` no passkey and no session can exist: the guarded routes keep their
/// one-tap tailnet behaviour (owner decision taken for #751 Q2), and auth state says so.
#[tokio::test(start_paused = true)]
async fn test_rtsr7_without_rp_id_the_tailnet_stays_one_tap() {
    let h = Harness::start().await;
    let r = h.lock(&[]).await;
    assert_eq!(r.status, 202, "{}", r.result_or_body());
    assert_eq!(r.result(), "lock_requested");
    assert_eq!(lock_calls(&h), 1);
    let state = h.auth_state(&Via::Tailnet).await.json();
    assert_eq!(state["session_required"], false);
    assert_eq!(state["session"], false);
}

/// RTSR8: the self-origin refusal (GitHub #601) still runs first: a valid session cookie never
/// lets a request forwarded from the host itself through.
#[tokio::test(start_paused = true)]
async fn test_rtsr8_self_origin_refusal_runs_before_the_session() {
    let own: soos_remote::self_origin::SelfAddressSource =
        Arc::new(|| Ok(vec!["100.101.102.103".parse().unwrap()]));
    let h = Harness::start_with(Options {
        self_addresses: Some(own),
        ..Options::passkeys()
    })
    .await;
    let via = h.tailnet_session().await;
    let r = h
        .send(
            &via,
            "POST",
            "/api/lock",
            &[
                ("X-Soos-Action", "lock"),
                ("X-Forwarded-For", "100.101.102.103"),
            ],
            None,
        )
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.result(), "forbidden");
    assert_eq!(lock_calls(&h), 0);
}
