//! Contract tests of what `soos-remote` tells the phone page for its new interface (GitHub #921,
//! ADR "[2026-12-25] New Interface of the Phone Page"; matrix PHI1-PHI3): a caller with a web
//! session learns which actions are open to it, so that a function that is off keeps its place and
//! says so. Everybody else gets exactly the answer of before.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::harness;
use crate::common::locate::ScriptedLocator;
use crate::common::ring::json_keys;

use harness::*;
use serde_json::Value;
use soos_locate::LocateMode;
use soos_remote::config::RemoteGates;

const IP_A: &str = "203.0.113.10";
/// The answers that only a signed-in caller gets.
const NEW_KEYS: [&str; 3] = ["camera_while_unlocked", "locate", "lock"];

fn gates(allow_lock: bool, allow_lock_funnel: bool, camera_view_unlocked: bool) -> RemoteGates {
    RemoteGates {
        allow_lock,
        allow_lock_funnel,
        camera_view_unlocked,
    }
}

fn answers(state: &Value) -> (&str, &str, bool) {
    (
        state["lock"].as_str().expect("lock is a word"),
        state["locate"].as_str().expect("locate is a word"),
        state["camera_while_unlocked"].as_bool().expect("yes or no"),
    )
}

/// PHI1: each answer is the one of the gate that the action itself meets, for the network the
/// request comes from: `off` before `tailnet_only`, and `tailnet_only` over the Internet only.
#[tokio::test(start_paused = true)]
async fn test_phi1_a_signed_in_caller_learns_which_actions_are_open() {
    // (gates, locate mode, locate over the Internet) -> (on the own network, over the Internet)
    let cases = [
        (
            gates(true, true, false),
            Some(LocateMode::OnRequest),
            true,
            ("allowed", "allowed", false),
            ("allowed", "allowed", false),
        ),
        (
            gates(true, false, true),
            Some(LocateMode::OnRequest),
            false,
            ("allowed", "allowed", true),
            ("tailnet_only", "tailnet_only", true),
        ),
        (
            gates(false, false, false),
            Some(LocateMode::Off),
            true,
            ("off", "off", false),
            ("off", "off", false),
        ),
        (
            gates(false, true, false),
            None,
            true,
            ("off", "off", false),
            ("off", "off", false),
        ),
    ];
    for (gates, mode, locate_funnel, near, far) in cases {
        let locator = ScriptedLocator::new();
        let h = Harness::start_with(Options {
            gates: Some(gates),
            locate: mode.and_then(|mode| locator.wired(mode)),
            locate_funnel,
            ..Options::funnel()
        })
        .await;
        let tailnet = h.tailnet_session().await;
        let internet = h.session(IP_A).await;
        for (via, expected) in [(tailnet, near), (internet, far)] {
            let state = h.auth_state(&via).await;
            assert_eq!(state.status, 200);
            state.assert_mandatory_headers();
            assert_eq!(answers(&state.json()), expected, "{gates:?} {mode:?}");
        }
        assert_eq!(locator.calls(), 0, "nothing is located to answer");
    }
}

/// PHI2: without a web session the answer is exactly the one of before, on the own network too: a
/// visitor learns nothing new.
#[tokio::test(start_paused = true)]
async fn test_phi2_without_a_session_nothing_new_is_said() {
    let locator = ScriptedLocator::new();
    let h = Harness::start_with(Options {
        gates: Some(gates(false, false, true)),
        locate: locator.wired(LocateMode::OnRequest),
        ..Options::funnel()
    })
    .await;
    let near = h.auth_state(&Via::Tailnet).await;
    assert_eq!(
        json_keys(&near.json()),
        vec![
            "authenticated",
            "enrollment",
            "mode",
            "passkeys",
            "session",
            "session_required",
            "unlock_enabled"
        ]
    );
    let far = h.auth_state(&Via::funnel(IP_A)).await;
    assert_eq!(json_keys(&far.json()), vec!["authenticated", "mode"]);

    // A cookie that opens nothing changes nothing.
    let session = h.tailnet_session().await;
    assert_eq!(h.logout(&session).await.status, 200);
    for via in [
        session,
        Via::funnel(IP_A).with_cookie("__Host-soos_session=nope"),
    ] {
        let state = h.auth_state(&via).await.json();
        for key in NEW_KEYS {
            assert!(state.get(key).is_none(), "{key} without a session");
        }
    }
}

/// PHI3: the answer follows the refusal of the action itself.
#[tokio::test(start_paused = true)]
async fn test_phi3_the_answer_is_what_the_action_does() {
    for (allowed, funnel) in [(true, true), (true, false), (false, true)] {
        let h = Harness::start_with(Options {
            gates: Some(gates(allowed, funnel, false)),
            ..Options::funnel()
        })
        .await;
        let internet = h.session(IP_A).await;
        let said = h.auth_state(&internet).await.json()["lock"].clone();
        let lock = h
            .send(
                &internet,
                "POST",
                "/api/lock",
                &[("X-Soos-Action", "lock")],
                None,
            )
            .await;
        let done = match lock.result().as_str() {
            "lock_requested" => "allowed",
            "lock_disabled" => "off",
            "lock_tailnet_only" => "tailnet_only",
            other => panic!("unexpected {other}"),
        };
        assert_eq!(said, done);
    }
}
