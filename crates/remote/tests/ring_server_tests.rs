//! End-to-end contract tests of the find-my-PC ring of `soos-remote` (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` sections 6 to 8, matrix RNG7 to RNG9, RNG12 to RNG15).
//!
//! Same deterministic harness as the camera suites (frozen paused tokio clock, scripted
//! logind, raw HTTP/1.1 over the Unix socket in a temp dir, WebAuthn ceremonies); the ring is
//! driven by a REAL `RingSupervisor` over the scripted mock sink and a `ManualClock`, and tests
//! advance both clocks together. No audio server, no real waiting beyond the polling of a
//! supervisor thread.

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

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncWriteExt;

use harness::*;
use passkey::*;
use push::*;
use ring::*;
use soos_remote::server::ServeError;
use soos_remote::{
    ACTIVITY_PUSH_MIN_INTERVAL_MS, MAX_OPTIONS_PER_WINDOW, MAX_RINGS_PER_HOUR, OPTIONS_WINDOW_MS,
    PUSH_ACTIVITY_TOPIC, RING_COOLDOWN_MS, RING_SESSION_CHECK_MS,
};
use soos_ring::mock::{Call, Op};
use soos_ring::{AudioError, EndReason, RingControl, RingError, RingPhase};

const IP_A: &str = "203.0.113.10";

fn touch(path: &Path) {
    std::fs::write(path, b"").unwrap();
}

/// A 5 s ring through the tailnet, then 5 s of virtual time: it ends by timeout.
async fn ring_and_time_out(rig: &RingRig) {
    assert_result(
        &ring_start_with(
            &rig.h,
            &Via::Tailnet,
            &rig.h.owner.clone(),
            Some(100),
            Some(5),
        )
        .await,
        200,
        "ringing",
    );
    rig.advance(5_000).await;
    rig.wait_idle().await;
}

/// One accepted start, its timeout and the cooldown, spaced so the options limiter never bites.
async fn full_cycle(rig: &RingRig) {
    ring_and_time_out(rig).await;
    rig.advance(RING_COOLDOWN_MS + OPTIONS_WINDOW_MS / u64::from(MAX_OPTIONS_PER_WINDOW))
        .await;
}

async fn subscribe_one(h: &Harness, ua: &UaFixture) {
    let view = h.get("/api/push").await;
    assert_eq!(view.json()["state"], "active", "push active");
    let r = h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(1), ua)),
        )
        .await;
    assert_result(&r, 200, "subscribed");
}

fn activity_payloads(t: &FakeTransport, ua: &UaFixture) -> Vec<Value> {
    t.calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, ua))
        .collect()
}

// ---------------------------------------------------------------------------------------
// RNG-S8: a fresh UV assertion of purpose Ring starts; nothing else does; stop needs none
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_start_without_assertion_refused() {
    let control = ScriptedControl::ok();
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    assert_eq!(
        control.start_count(),
        0,
        "a refusal never reaches the supervisor"
    );
    assert_eq!(rig.control.phase(), RingPhase::Idle);
}

#[tokio::test(start_paused = true)]
async fn test_rng_start_with_unlock_challenge_refused() {
    let control = ScriptedControl::ok();
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    rig.h.source.set_locked();
    let owner = rig.h.owner.clone();
    // An unlock challenge used on /api/ring/start.
    let cu = rig
        .h
        .challenge_of(&rig.h.unlock_options(&Via::Tailnet).await);
    let body = ring_body(&rig.h.valid_assertion(&owner, &cu), None, None);
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    // A ring challenge used on /api/unlock.
    let cr = rig
        .h
        .challenge_of(&ring_options(&rig.h, &Via::Tailnet).await);
    let body = rig.h.valid_assertion(&owner, &cr);
    assert_result(
        &rig.h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert!(
        rig.h.source.unlock_ids().is_empty(),
        "a ring challenge never unlocks"
    );
    assert_eq!(control.start_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn test_rng_start_without_uv_refused() {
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
    let c = rig
        .h
        .challenge_of(&ring_options(&rig.h, &Via::Tailnet).await);
    let up_only = (owner.flags() & !UV) | UP;
    let assertion = rig.h.assertion(&owner, &c, up_only, 0, Some(&OWNER_HANDLE));
    let body = ring_body(&assertion, None, None);
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(control.start_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn test_rng_start_replayed_assertion_refused() {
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
    let c = rig
        .h
        .challenge_of(&ring_options(&rig.h, &Via::Tailnet).await);
    let body = ring_body(&rig.h.valid_assertion(&owner, &c), None, None);
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, Some(&body)).await,
        200,
        "ringing",
    );
    assert_eq!(control.start_count(), 1);
    // The same challenge and assertion again (the double has no cooldown to hide behind).
    *control.since_end.lock().unwrap() = None;
    *control.phase.lock().unwrap() = RingPhase::Idle;
    assert_result(
        &ring_start(&rig.h, &Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(
        control.start_count(),
        1,
        "a replay never reaches the supervisor"
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_funnel_start_needs_web_session() {
    let control = ScriptedControl::ok();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    let anon = Via::funnel("203.0.113.77");
    assert_result(
        &ring_start(&rig.h, &anon, None).await,
        403,
        "login_required",
    );
    assert_result(&ring_options(&rig.h, &anon).await, 403, "login_required");
    let s = rig.h.session(IP_A).await;
    assert_result(&ring_start(&rig.h, &s, None).await, 403, "passkey_required");
    // A login assertion is not a ring assertion.
    let c = rig.h.challenge_of(&rig.h.login_options(&s).await);
    let body = ring_body(&rig.h.valid_assertion(&rig.h.owner.clone(), &c), None, None);
    assert_result(
        &ring_start(&rig.h, &s, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(control.start_count(), 0);
    // Session plus a fresh Ring assertion.
    let r = ring_start_with(&rig.h, &s, &rig.h.owner.clone(), None, None).await;
    assert_result(&r, 200, "ringing");
    assert_eq!(control.start_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn test_rng_stop_needs_no_passkey() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "not_ringing");
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    let r = ring_stop(&rig.h, &Via::Tailnet).await;
    assert_result(&r, 200, "stopped");
    assert_eq!(
        json_keys(&r.json()),
        vec!["result"],
        "restored is only reported when it failed"
    );
    rig.wait_idle().await;
    assert!(
        rig.restored(),
        "stop restores the previous volume before the reply"
    );
    assert!(rig.ending(EndReason::Stopped));
}

#[tokio::test(start_paused = true)]
async fn test_rng_stop_reports_restored_false_on_timeout() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.mock.fail_always(Op::Restore, AudioError::Exit(1));
    let stop = ring_stop(&rig.h, &Via::Tailnet);
    let drive = async {
        for _ in 0..40 {
            rig.advance(250).await;
        }
    };
    let (r, ()) = tokio::join!(stop, drive);
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["result"], "stopped");
    assert_eq!(r.json()["restored"], false, "{}", r.result_or_body());
}

// ---------------------------------------------------------------------------------------
// Gate order of the start (section 6.1)
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_start_gate_order() {
    // CSRF before ring_disabled.
    let off = start_ring_with(
        Options::passkeys(),
        RingSpec {
            ring: false,
            ..RingSpec::default()
        },
    )
    .await;
    for (path, good) in [
        (RING_OPTIONS_PATH, "ring-options"),
        (RING_START_PATH, "ring-start"),
    ] {
        let r = off
            .h
            .send(&Via::Tailnet, "POST", path, &[("Origin", ORIGIN)], None)
            .await;
        assert_result(&r, 403, "forbidden");
        for wrong in ["unlock", "camera-view", "camera-stop", "lock", "ring-stop"] {
            let r = off
                .h
                .send(
                    &Via::Tailnet,
                    "POST",
                    path,
                    &[("X-Soos-Action", wrong), ("Origin", ORIGIN)],
                    None,
                )
                .await;
            assert_result(&r, 403, "forbidden");
        }
        let r = off
            .h
            .send(
                &Via::Tailnet,
                "POST",
                path,
                &[("X-Soos-Action", good)],
                None,
            )
            .await;
        assert_result(&r, 403, "forbidden");
        let r = off
            .h
            .send(
                &Via::Tailnet,
                "POST",
                path,
                &[("X-Soos-Action", good), ("Origin", "https://evil.example")],
                None,
            )
            .await;
        assert_result(&r, 403, "forbidden");
    }
    let r = off
        .h
        .send(&Via::Tailnet, "POST", RING_STOP_PATH, &[], None)
        .await;
    assert_result(&r, 403, "forbidden");
    assert_result(
        &held_ring_start(&off.h, &Via::Tailnet, 300).await,
        403,
        "ring_disabled",
    );

    // A busy ring answers before any body byte is read.
    let rig = start_ring(Options::passkeys()).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        409,
        "already_ringing",
    );
    // A body too large, after the ring ended and the cooldown passed.
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
    rig.advance(RING_COOLDOWN_MS + 1_000).await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, soos_remote::MAX_AUTH_BODY_BYTES + 1).await,
        413,
        "body_too_large",
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_no_session_is_409_and_logind_error_is_503() {
    let rig = start_ring(Options::passkeys()).await;
    rig.h.source.set_no_session();
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        409,
        "no_session",
    );
    rig.h
        .source
        .set_error(soos_remote::logind::SourceError::BusUnavailable);
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        503,
        "unavailable",
    );
    rig.h.source.set_unlocked();
    // Ringing is allowed locked or unlocked (owner decision 5): there is no session_unlocked refusal.
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

#[tokio::test(start_paused = true)]
async fn test_rng_ring_error_mapping() {
    let table = [
        (RingError::AlreadyRinging, 409, "already_ringing"),
        (RingError::Busy, 409, "ring_busy"),
        (RingError::NoAudioTool, 503, "audio_unavailable"),
        (RingError::NoDefaultSink, 503, "audio_unavailable"),
        (RingError::AudioUnavailable, 503, "audio_unavailable"),
        (RingError::SupervisorGone, 503, "audio_unavailable"),
        (RingError::RestorePending, 503, "restore_pending"),
        (RingError::StartFailed, 503, "ring_failed"),
        (RingError::Aborted, 409, "ring_aborted"),
    ];
    for (error, status, result) in table {
        let control = ScriptedControl::failing(error.clone());
        let rig = start_ring_with(
            Options::passkeys(),
            RingSpec {
                control: Some(control.clone()),
                ..RingSpec::default()
            },
        )
        .await;
        let r = ring_default(&rig.h).await;
        assert_result(&r, status, result);
        assert_eq!(control.start_count(), 1, "{error:?}");
        assert_eq!(
            json_keys(&r.json()),
            vec!["result"],
            "a refusal carries no other field: {error:?}"
        );
    }
}

/// RNG-F11: \`Aborted\` is \`409 ring_aborted\` through a real supervisor too.
#[tokio::test(start_paused = true)]
async fn test_rng_aborted_maps_to_409() {
    let rig = start_ring(Options::passkeys()).await;
    let sup = rig.sup.clone().unwrap();
    let weak = std::sync::Arc::downgrade(&sup);
    rig.mock.set_hook(Op::ForceLevel, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_result(&ring_default(&rig.h).await, 409, "ring_aborted");
    rig.wait_idle().await;
    assert!(rig.restored());
}

// ---------------------------------------------------------------------------------------
// RNG-S10: single slot, cooldown, hourly cap, shared lockout
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_second_start_while_ringing_409() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        409,
        "already_ringing",
    );
    let r = ring_default(&rig.h).await;
    assert_result(&r, 409, "already_ringing");
    assert!(
        rig.mock
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Snapshot(_)))
            .count()
            == 1,
        "one ring, one snapshot"
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_cooldown_after_end_429() {
    let rig = start_ring(Options::passkeys()).await;
    ring_and_time_out(&rig).await;
    rig.advance(3_000).await;
    let r = held_ring_start(&rig.h, &Via::Tailnet, 300).await;
    assert_result(&r, 429, "ring_too_soon");
    assert_eq!(r.json()["retry_after_s"], 7, "{}", r.result_or_body());
    rig.advance(RING_COOLDOWN_MS - 3_000 - 1).await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
    rig.advance(1).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

/// RNG-F11: a timeout that ends INSIDE the supervisor thread starts the cooldown without any
/// handler running.
#[tokio::test(start_paused = true)]
async fn test_rng_timeout_end_starts_cooldown() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &ring_start_with(&rig.h, &Via::Tailnet, &rig.h.owner.clone(), None, Some(5)).await,
        200,
        "ringing",
    );
    rig.advance(5_000).await;
    rig.wait_idle().await;
    assert!(rig.restored());
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_cooldown_not_shortened_by_stop() {
    let rig = start_ring(Options::passkeys()).await;
    // A stop that ends a ring anchors the cooldown at the stop.
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.advance(2_000).await;
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
    rig.wait_idle().await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
    // A stop on an idle PC neither moves the anchor nor shortens the cooldown.
    rig.advance(6_000).await;
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "not_ringing");
    rig.advance(3_999).await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
    rig.advance(1).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

#[tokio::test(start_paused = true)]
async fn test_rng_hourly_cap_13th_start_429() {
    let rig = start_ring(Options::passkeys()).await;
    for i in 0..MAX_RINGS_PER_HOUR {
        let r = ring_start_with(
            &rig.h,
            &Via::Tailnet,
            &rig.h.owner.clone(),
            Some(100),
            Some(5),
        )
        .await;
        assert_result(&r, 200, "ringing");
        rig.advance(5_000).await;
        rig.wait_idle().await;
        rig.advance(RING_COOLDOWN_MS + OPTIONS_WINDOW_MS / u64::from(MAX_OPTIONS_PER_WINDOW))
            .await;
        assert!(rig.restored(), "ring {i} restored");
    }
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_hourly_cap",
    );
    // The sliding hour passes: allowed again.
    rig.advance(3_600_000).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

#[tokio::test(start_paused = true)]
async fn test_rng_failed_passkeys_lock_out_ring_and_unlock_together() {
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
    // Three wrong ring assertions (an unlock challenge) and two wrong unlock assertions.
    for _ in 0..3 {
        let cu = rig
            .h
            .challenge_of(&rig.h.unlock_options(&Via::Tailnet).await);
        let body = ring_body(&rig.h.valid_assertion(&owner, &cu), None, None);
        assert_result(
            &ring_start(&rig.h, &Via::Tailnet, Some(&body)).await,
            403,
            "passkey_rejected",
        );
    }
    for _ in 0..2 {
        let cr = rig
            .h
            .challenge_of(&ring_options(&rig.h, &Via::Tailnet).await);
        let body = rig.h.valid_assertion(&owner, &cr);
        assert_result(
            &rig.h.post_unlock(&Via::Tailnet, Some(&body)).await,
            403,
            "passkey_rejected",
        );
    }
    // The shared budget (5 failures) is spent: ring and unlock are both locked out.
    assert_result(
        &ring_options(&rig.h, &Via::Tailnet).await,
        429,
        "rate_limited",
    );
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "rate_limited",
    );
    assert_result(
        &rig.h.unlock_options(&Via::Tailnet).await,
        429,
        "rate_limited",
    );
    assert_eq!(control.start_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn test_rng_refused_start_does_not_burn_budget() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &ring_start_with(
            &rig.h,
            &Via::Tailnet,
            &rig.h.owner.clone(),
            Some(100),
            Some(5),
        )
        .await,
        200,
        "ringing",
    );
    // Refusals of every kind that consume nothing.
    for _ in 0..15 {
        assert_result(
            &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
            409,
            "already_ringing",
        );
    }
    rig.advance(5_000).await;
    rig.wait_idle().await;
    for _ in 0..15 {
        assert_result(
            &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
            429,
            "ring_too_soon",
        );
    }
    rig.advance(RING_COOLDOWN_MS + OPTIONS_WINDOW_MS / u64::from(MAX_OPTIONS_PER_WINDOW))
        .await;
    for _ in 1..MAX_RINGS_PER_HOUR {
        full_cycle(&rig).await;
    }
    // Exactly MAX_RINGS_PER_HOUR starts were counted: the refusals above counted for nothing.
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_hourly_cap",
    );
}

// ---------------------------------------------------------------------------------------
// RNG-S11 / RNG-F3: audit lines and the answer that never names a device
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_audit_lines() {
    let (capture, _guard) = capture_logs();
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    assert_result(
        &ring_start_with(
            &rig.h,
            &Via::Tailnet,
            &rig.h.owner.clone(),
            Some(73),
            Some(41),
        )
        .await,
        200,
        "ringing",
    );
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
    rig.wait_idle().await;
    rig.advance(1_000).await;
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
    settle().await;
    let text = capture.text();
    assert_eq!(count_lines(&text, "ring requested"), 1, "{text}");
    assert_eq!(count_lines(&text, "ring started"), 1, "{text}");
    assert_eq!(count_lines(&text, "ring ended"), 1, "{text}");
    assert!(count_lines(&text, "ring refused") >= 1, "{text}");
    for line in text.lines().filter(|l| l.contains("ring requested")) {
        assert!(
            line.contains("path="),
            "an attributed line names the path class: {line}"
        );
        assert!(
            line.contains("credential="),
            "and the credential hash: {line}"
        );
    }
    for message in ["ring started", "ring ended"] {
        for line in text.lines().filter(|l| l.contains(message)) {
            assert!(line.contains("INFO"), "{line}");
            assert!(
                line.trim_end().ends_with(message),
                "an audit line carries no field: {line}"
            );
        }
    }
    for line in text.lines().filter(|l| l.contains("ring refused")) {
        assert!(line.contains("WARN"), "{line}");
    }
    // No volume, duration, output, device name or secret in any audit line. Only the four
    // exact messages are scanned; the credential fingerprint is stripped first (it is hex
    // and may legitimately contain digits), and the numbers are compared as whole tokens.
    let audit: Vec<&str> = text
        .lines()
        .filter(|l| {
            [
                "ring requested",
                "ring started",
                "ring ended",
                "ring refused",
            ]
            .iter()
            .any(|m| l.contains(m))
        })
        .collect();
    assert!(audit.len() >= 4, "{text}");
    for line in audit {
        let stripped: String = line
            .split_whitespace()
            .filter(|t| !t.starts_with("credential="))
            .collect::<Vec<_>>()
            .join(" ");
        for token in stripped.split(|c: char| !c.is_ascii_alphanumeric()) {
            assert!(
                token != "73" && token != "41",
                "the volume or the duration leaked as a token in {line}"
            );
        }
        for leak in [
            BLUETOOTH_NAME,
            INTERNAL_NAME,
            "alsa",
            "bluez",
            "speaker",
            "volume",
            "duration",
            "output",
            "%",
        ] {
            assert!(!stripped.contains(leak), "{leak} leaked into {line}");
        }
    }
    for secret in rig.h.secrets.lock().unwrap().iter() {
        assert!(
            !text.contains(secret.as_str()),
            "a secret leaked into the logs"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn test_rng_start_response_has_output_enum_only() {
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    let r = ring_start_with(
        &rig.h,
        &Via::Tailnet,
        &rig.h.owner.clone(),
        Some(64),
        Some(45),
    )
    .await;
    assert_result(&r, 200, "ringing");
    assert_eq!(
        json_keys(&r.json()),
        vec!["duration_s", "output", "result", "volume_percent"]
    );
    assert_eq!(r.json()["output"], "internal_speaker");
    assert_eq!(r.json()["volume_percent"], 64);
    assert_eq!(r.json()["duration_s"], 45);
    let text = String::from_utf8_lossy(&r.body).to_string();
    for leak in [INTERNAL_NAME, BLUETOOTH_NAME, "alsa", "bluez", "pci-"] {
        assert!(!text.contains(leak), "{leak} leaked: {text}");
    }
    let plain = start_ring(Options::passkeys()).await;
    assert_eq!(
        ring_default(&plain.h).await.json()["output"],
        "default_output"
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_status_output_enum_only() {
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    let r = rig.h.get_via(&Via::Tailnet, RING_PATH).await;
    let output = r.json()["output"].clone();
    assert!(
        output == "internal_speaker" || output == "default_output",
        "{output}"
    );
    let text = String::from_utf8_lossy(&r.body).to_string();
    for leak in [INTERNAL_NAME, BLUETOOTH_NAME, "alsa", "bluez"] {
        assert!(!text.contains(leak), "{leak} leaked: {text}");
    }
}

// ---------------------------------------------------------------------------------------
// RNG-S12 / RNG-S13: stop triggers
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_kill_switch_refuses_start() {
    let flags = tempfile::tempdir().unwrap();
    let flag = flags.path().join("disabled");
    let rig = start_ring(Options {
        kill_switch: Some(flag.clone()),
        ..Options::passkeys()
    })
    .await;
    touch(&flag);
    assert_result(
        &ring_options(&rig.h, &Via::Tailnet).await,
        403,
        "ring_disabled",
    );
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        403,
        "ring_disabled",
    );
    assert!(
        rig.mock.calls().is_empty(),
        "the audio server is never touched"
    );
    std::fs::remove_file(&flag).unwrap();
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

#[tokio::test(start_paused = true)]
async fn test_rng_kill_switch_stops_running_ring() {
    let flags = tempfile::tempdir().unwrap();
    let flag = flags.path().join("disabled");
    let rig = start_ring(Options {
        kill_switch: Some(flag.clone()),
        ..Options::passkeys()
    })
    .await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.step(250, RING_SESSION_CHECK_MS).await;
    assert!(matches!(rig.control.phase(), RingPhase::Ringing { .. }));
    touch(&flag);
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(
        rig.ending(EndReason::KillSwitch),
        "{:?}",
        rig.phases.0.lock().unwrap()
    );
    assert!(rig.restored());
}

#[tokio::test(start_paused = true)]
async fn test_rng_unlock_edge_stops_and_restores() {
    let rig = start_ring(Options::passkeys()).await;
    rig.h.source.set_locked();
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.step(250, 2_000).await;
    assert!(
        matches!(rig.control.phase(), RingPhase::Ringing { .. }),
        "locked: keeps ringing"
    );
    rig.h.source.set_unlocked();
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(rig.ending(EndReason::Unlocked));
    assert!(rig.restored());
    assert!(!rig.mock.playback_alive());
}

/// RNG-S13: a ring that started unlocked is not stopped by being unlocked; only a lock followed
/// by an unlock (the edge) stops it.
#[tokio::test(start_paused = true)]
async fn test_rng_ring_started_unlocked_keeps_ringing() {
    let rig = start_ring(Options::passkeys()).await;
    rig.h.source.set_unlocked();
    assert_result(
        &ring_start_with(&rig.h, &Via::Tailnet, &rig.h.owner.clone(), None, Some(120)).await,
        200,
        "ringing",
    );
    rig.step(250, 10_000).await;
    assert!(
        matches!(rig.control.phase(), RingPhase::Ringing { .. }),
        "no level trigger"
    );
    rig.h.source.set_locked();
    rig.step(250, 3_000).await;
    assert!(
        matches!(rig.control.phase(), RingPhase::Ringing { .. }),
        "locking does not stop it"
    );
    rig.h.source.set_unlocked();
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(
        rig.ending(EndReason::Unlocked),
        "the locked to unlocked edge stops it"
    );
    assert!(rig.restored());
}

#[tokio::test(start_paused = true)]
async fn test_rng_logind_error_does_not_stop_ring() {
    let rig = start_ring(Options::passkeys()).await;
    rig.h.source.set_locked();
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.h
        .source
        .set_error(soos_remote::logind::SourceError::Timeout);
    rig.step(250, 5_000).await;
    assert!(
        matches!(rig.control.phase(), RingPhase::Ringing { .. }),
        "a read error never stops the ring"
    );
    // And an error is never taken as "unlocked": the first good read after it is the comparison.
    rig.h.source.set_locked();
    rig.step(250, 2_000).await;
    assert!(matches!(rig.control.phase(), RingPhase::Ringing { .. }));
    rig.h.source.set_unlocked();
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(rig.ending(EndReason::Unlocked));
}

#[tokio::test(start_paused = true)]
async fn test_rng_unlock_between_start_and_first_poll_stops_at_first_poll() {
    let rig = start_ring(Options::passkeys()).await;
    rig.h.source.set_locked();
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    // The owner unlocks right after the observation of step 7, before the first poll.
    rig.h.source.set_unlocked();
    rig.advance(RING_SESSION_CHECK_MS / 2).await;
    assert!(
        matches!(rig.control.phase(), RingPhase::Ringing { .. }),
        "not before the first poll"
    );
    rig.advance(RING_SESSION_CHECK_MS / 2 + 250).await;
    rig.wait_idle().await;
    assert!(rig.ending(EndReason::Unlocked));
    assert!(rig.restored());
}

#[tokio::test(start_paused = true)]
async fn test_rng_watcher_stops_when_session_vanishes() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.h.source.set_no_session();
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(rig.ending(EndReason::SessionGone));
    assert!(rig.restored());
}

#[tokio::test(start_paused = true)]
async fn test_rng_funnel_logout_stops_ring() {
    let rig = start_ring(Options::funnel()).await;
    let s = rig.h.session(IP_A).await;
    assert_result(
        &ring_start_with(&rig.h, &s, &rig.h.owner.clone(), None, None).await,
        200,
        "ringing",
    );
    assert_eq!(rig.h.logout(&s).await.status, 200);
    rig.step(250, RING_SESSION_CHECK_MS + 500).await;
    rig.wait_idle().await;
    assert!(
        rig.ending(EndReason::SessionRevoked),
        "{:?}",
        rig.phases.0.lock().unwrap()
    );
    assert!(rig.restored());
}

// ---------------------------------------------------------------------------------------
// RNG-S14: SIGTERM and server errors restore inside serve
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_serve_restores_on_shutdown_ok() {
    let rig = start_ring(Options::passkeys()).await;
    assert_result(
        &ring_start_with(&rig.h, &Via::Tailnet, &rig.h.owner.clone(), None, Some(120)).await,
        200,
        "ringing",
    );
    assert!(!rig.restored(), "the ring is loud");
    let RingRig { h, mock, .. } = rig;
    assert!(h.shutdown().await.is_ok());
    assert_eq!(
        mock.level_of(INTERNAL_NAME).unwrap(),
        original(),
        "serve returned only after the restore"
    );
    assert!(!mock.playback_alive());
}

#[tokio::test(start_paused = true)]
async fn test_rng_serve_restores_on_server_error() {
    let rig = start_ring(Options {
        seq_start: Some(u64::MAX),
        ..Options::passkeys()
    })
    .await;
    assert_result(
        &ring_start_with(&rig.h, &Via::Tailnet, &rig.h.owner.clone(), None, Some(120)).await,
        200,
        "ringing",
    );
    let RingRig { mut h, mock, .. } = rig;
    // Opening a stream wakes the poller, whose first reservation overflows.
    let mut stream = connect(&h.path).await;
    stream
        .write_all(&raw_request("GET", "/api/events", &with_identity(&[])))
        .await
        .unwrap();
    let result = h.await_server().await;
    assert!(matches!(result, Err(ServeError::PollerEnded)), "{result:?}");
    assert_eq!(
        mock.level_of(INTERNAL_NAME).unwrap(),
        original(),
        "a failing server still restores"
    );
    assert!(!mock.playback_alive());
}

#[tokio::test(start_paused = true)]
async fn test_rng_shutdown_during_starting_restores() {
    let rig = start_ring(Options::passkeys()).await;
    let sup = rig.sup.clone().unwrap();
    let weak = std::sync::Arc::downgrade(&sup);
    // SIGTERM arrives while the ring is starting (a zero deadline latches closing and returns).
    rig.mock.set_hook(Op::StartPlayback, move || {
        if let Some(s) = weak.upgrade() {
            let _ = s.shutdown(Duration::ZERO);
        }
    });
    assert_result(&ring_default(&rig.h).await, 409, "ring_aborted");
    let RingRig { h, mock, .. } = rig;
    assert!(h.shutdown().await.is_ok());
    assert_eq!(mock.level_of(INTERNAL_NAME).unwrap(), original());
    assert!(!mock.playback_alive());
}

// ---------------------------------------------------------------------------------------
// RNG-F11: start failure counts for the cooldown, not for the hourly cap
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_start_failed_counts_for_cooldown_not_hourly_cap() {
    let rig = start_ring(Options::passkeys()).await;
    rig.mock.fail_always(Op::StartPlayback, AudioError::Exit(1));
    assert_result(&ring_default(&rig.h).await, 503, "ring_failed");
    rig.wait_idle().await;
    assert!(rig.restored(), "restored before the reply");
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_too_soon",
    );
    rig.mock.clear_failure(Op::StartPlayback);
    rig.advance(RING_COOLDOWN_MS + OPTIONS_WINDOW_MS / u64::from(MAX_OPTIONS_PER_WINDOW))
        .await;
    // The failed start left no hourly-cap entry: twelve successful rings still fit.
    for _ in 0..MAX_RINGS_PER_HOUR {
        full_cycle(&rig).await;
    }
    assert_result(
        &held_ring_start(&rig.h, &Via::Tailnet, 300).await,
        429,
        "ring_hourly_cap",
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_pre_commit_failures_leave_no_cooldown() {
    let rig = start_ring(Options::passkeys()).await;
    rig.mock.fail_always(Op::DefaultSink, AudioError::Gone);
    let r = ring_default(&rig.h).await;
    assert_eq!(r.status, 503, "{}", r.result_or_body());
    assert!(["audio_unavailable"].contains(&r.result().as_str()));
    rig.mock.clear_failure(Op::DefaultSink);
    rig.advance(OPTIONS_WINDOW_MS / u64::from(MAX_OPTIONS_PER_WINDOW) + 100)
        .await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
}

// ---------------------------------------------------------------------------------------
// RNG-F12: Funnel without allow_funnel is refused before routing
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_funnel_disabled_refused_403_before_routing() {
    let control = ScriptedControl::ok();
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    let funnel = Via::funnel(IP_A);
    for (method, path) in [
        ("GET", RING_PATH),
        ("POST", RING_OPTIONS_PATH),
        ("POST", RING_START_PATH),
        ("POST", RING_STOP_PATH),
    ] {
        let r = rig
            .h
            .send(
                &funnel,
                method,
                path,
                &[("X-Soos-Action", "ring-stop"), ("Origin", ORIGIN)],
                None,
            )
            .await;
        assert_result(&r, 403, "forbidden");
    }
    assert_eq!(control.start_count(), 0);
    assert!(control.stops.lock().unwrap().is_empty());
}

// ---------------------------------------------------------------------------------------
// RNG-F10 through the whole stack: the chosen sink, never the default
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_bluetooth_default_rings_internal_through_the_route() {
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            default: bluetooth(),
            sinks: vec![bluetooth(), internal()],
            ..RingSpec::default()
        },
    )
    .await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    assert_eq!(
        rig.mock.level_of(BLUETOOTH_NAME).unwrap(),
        original(),
        "the default sink is untouched"
    );
    assert_ne!(rig.level(), original());
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
    rig.wait_idle().await;
    assert_eq!(rig.mock.level_of(BLUETOOTH_NAME).unwrap(), original());
    assert!(rig.restored());
}

// ---------------------------------------------------------------------------------------
// RNG13: Funnel activity push
// ---------------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn test_rng_funnel_start_pushes_activity_once() {
    let t = FakeTransport::new();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            push: Some(&t),
            ..RingSpec::default()
        },
    )
    .await;
    let ua = UaFixture::new(1);
    subscribe_one(&rig.h, &ua).await;
    let s = rig.h.session(IP_A).await;
    assert_result(
        &ring_start_with(&rig.h, &s, &rig.h.owner.clone(), Some(50), Some(30)).await,
        200,
        "ringing",
    );
    rig.step(500, 10_000).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1, "one notice for one accepted Funnel ring");
    assert_eq!(notices[0]["soos"]["funnel_rings"], 1);
    assert_eq!(notices[0]["soos"]["funnel_unlocks"], 0);
    assert_eq!(notices[0]["soos"]["kind"], "activity");
    assert_eq!(
        notices[0]["notification"]["body"],
        "PC rung over the Internet"
    );
    let text = notices[0].to_string();
    for leak in ["50", "volume", "speaker", "output"] {
        assert!(
            !text.contains(&format!("\"{leak}"))
                && !notices[0]["notification"].to_string().contains(leak),
            "{leak}: {text}"
        );
    }
    // A second ring inside the activity interval merges into one more notice.
    assert_result(&ring_stop(&rig.h, &s).await, 200, "stopped");
    rig.wait_idle().await;
    rig.advance(RING_COOLDOWN_MS + 7_000).await;
    assert_result(
        &ring_start_with(&rig.h, &s, &rig.h.owner.clone(), None, None).await,
        200,
        "ringing",
    );
    rig.step(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[1]["soos"]["funnel_rings"], 1);
}

#[tokio::test(start_paused = true)]
async fn test_rng_tailnet_start_does_not_push() {
    let t = FakeTransport::new();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            push: Some(&t),
            ..RingSpec::default()
        },
    )
    .await;
    let ua = UaFixture::new(2);
    subscribe_one(&rig.h, &ua).await;
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    rig.step(500, 10_000).await;
    assert_eq!(t.count(), 0, "a tailnet ring sends nothing");
}

#[tokio::test(start_paused = true)]
async fn test_rng_refused_start_does_not_push() {
    let t = FakeTransport::new();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            push: Some(&t),
            ..RingSpec::default()
        },
    )
    .await;
    let ua = UaFixture::new(3);
    subscribe_one(&rig.h, &ua).await;
    let s = rig.h.session(IP_A).await;
    // No assertion, a bad assertion, an out-of-range value and a cooldown: nothing is pushed.
    assert_result(&ring_start(&rig.h, &s, None).await, 403, "passkey_required");
    let c = rig.h.challenge_of(&ring_options(&rig.h, &s).await);
    let body = ring_body(
        &rig.h.valid_assertion(&rig.h.owner.clone(), &c),
        Some(Value::from(0)),
        None,
    );
    assert_result(
        &ring_start(&rig.h, &s, Some(&body)).await,
        400,
        "invalid_volume",
    );
    rig.step(500, 10_000).await;
    assert_eq!(t.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn test_rng_failed_start_does_not_push() {
    let t = FakeTransport::new();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            push: Some(&t),
            ..RingSpec::default()
        },
    )
    .await;
    let ua = UaFixture::new(4);
    subscribe_one(&rig.h, &ua).await;
    let s = rig.h.session(IP_A).await;
    rig.mock.fail_always(Op::StartPlayback, AudioError::Exit(1));
    assert_result(
        &ring_start_with(&rig.h, &s, &rig.h.owner.clone(), None, None).await,
        503,
        "ring_failed",
    );
    rig.step(500, 10_000).await;
    assert_eq!(t.count(), 0, "StartFailed is not an accepted ring");
}

#[tokio::test(start_paused = true)]
async fn test_rng_stop_does_not_push() {
    let t = FakeTransport::new();
    let rig = start_ring_with(
        Options::funnel(),
        RingSpec {
            push: Some(&t),
            ..RingSpec::default()
        },
    )
    .await;
    let ua = UaFixture::new(5);
    subscribe_one(&rig.h, &ua).await;
    let s = rig.h.session(IP_A).await;
    assert_result(
        &ring_start_with(&rig.h, &s, &rig.h.owner.clone(), None, Some(120)).await,
        200,
        "ringing",
    );
    rig.step(500, ACTIVITY_PUSH_MIN_INTERVAL_MS + 1_000).await;
    let before = t.count();
    assert_result(&ring_stop(&rig.h, &s).await, 200, "stopped");
    rig.step(500, ACTIVITY_PUSH_MIN_INTERVAL_MS + 1_000).await;
    assert_eq!(t.count(), before, "a stop sends nothing");
    assert_eq!(
        before, 1,
        "positive control: the Funnel start itself was pushed"
    );
}

/// T-10 (audit constraint 21): two valid starts in flight together cannot both pass a cooldown
/// that the first one's end created. The scripted control ends the first ring at once, so the
/// second start must be refused by the gate check that follows the passkey verification (a
/// pre-check alone, taken before the awaits, would let it through).
#[tokio::test(start_paused = true)]
async fn test_rng_two_concurrent_starts_cannot_bypass_the_cooldown() {
    let control = ScriptedControl::ok();
    control
        .end_instantly
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let rig = start_ring_with(
        Options::passkeys(),
        RingSpec {
            control: Some(control.clone()),
            ..RingSpec::default()
        },
    )
    .await;
    let owner = rig.h.owner.clone();
    let (a, b) = tokio::join!(
        ring_start_with(&rig.h, &Via::Tailnet, &owner, None, None),
        ring_start_with(&rig.h, &Via::Tailnet, &owner, None, None),
    );
    let mut results = [
        (a.status, a.result_or_body()),
        (b.status, b.result_or_body()),
    ];
    results.sort();
    assert_eq!(
        results,
        [
            (200, "ringing".to_string()),
            (429, "ring_too_soon".to_string())
        ],
        "exactly one start passes"
    );
    assert_eq!(
        control.start_count(),
        1,
        "the refused one never reached the supervisor"
    );
}
