//! End-to-end contract tests of arming lost mode from the phone through `soos-remote`
//! (security review 2026-11-10, PPHY-02 / GitHub #570; matrix RMC-LM1..RMC-LM9).
//!
//! Same deterministic harness as `auth_server_tests.rs` (frozen paused clock, scripted logind,
//! raw HTTP/1.1 over the Unix socket in a `TempDir`); the daemon is replaced by a scripted
//! [`LostModeSink`] that records every arming request. Owner rulings under test: arming needs a
//! fresh passkey assertion like every other state-changing route, is audited, and has **no**
//! remote counterpart that clears it (a stolen session must not be able to remove the
//! restriction).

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

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use harness::*;
use passkey::*;
use soos_remote::lost_mode::{LostModeError, LostModeSink};

const IP_A: &str = "203.0.113.10";

/// Scripted daemon: counts arming requests and answers a programmable result.
#[derive(Default)]
struct ScriptedSink {
    calls: AtomicUsize,
    fail: Mutex<Option<LostModeError>>,
}

impl LostModeSink for ScriptedSink {
    fn arm(&self) -> Pin<Box<dyn Future<Output = Result<(), LostModeError>> + Send + '_>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let outcome = self.fail.lock().unwrap().map_or(Ok(()), Err);
        Box::pin(async move { outcome })
    }
}

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

async fn harness_with(options: Options) -> (Harness, Arc<ScriptedSink>) {
    let sink = Arc::new(ScriptedSink::default());
    let h = Harness::start_with(Options {
        lost_mode: Some(sink.clone()),
        ..options
    })
    .await;
    (h, sink)
}

/// Lost-mode options then `POST /api/lost-mode` with a valid assertion of the owner.
async fn arm_with(h: &Harness, via: &Via) -> HttpResponse {
    let options = h.lost_mode_options(via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    h.post_lost_mode(via, Some(&body)).await
}

/// RMC-LM1: a valid assertion arms lost mode on the tailnet path and on the Funnel path.
#[tokio::test(start_paused = true)]
async fn test_rmclm1_a_fresh_passkey_assertion_arms_lost_mode() {
    let (h, sink) = harness_with(Options::funnel()).await;
    assert_result(&arm_with(&h, &Via::Tailnet).await, 202, "lost_mode_armed");
    assert_eq!(sink.calls.load(Ordering::SeqCst), 1);
    let session = h.session(IP_A).await;
    assert_result(&arm_with(&h, &session).await, 202, "lost_mode_armed");
    assert_eq!(sink.calls.load(Ordering::SeqCst), 2);
}

/// RMC-LM2: no assertion, a replayed assertion and an assertion of another purpose never arm.
#[tokio::test(start_paused = true)]
async fn test_rmclm2_without_a_valid_assertion_nothing_is_armed() {
    let (h, sink) = harness_with(Options::funnel()).await;
    assert_result(
        &h.post_lost_mode(&Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    // A replay of a consumed assertion.
    let challenge = h.challenge_of(&h.lost_mode_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_result(
        &h.post_lost_mode(&Via::Tailnet, Some(&body)).await,
        202,
        "lost_mode_armed",
    );
    assert_result(
        &h.post_lost_mode(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    // An unlock-purpose challenge is not a lost-mode challenge.
    let unlock_challenge = h.challenge_of(&h.unlock_options(&Via::Tailnet).await);
    let unlock_body = h.valid_assertion(&h.owner.clone(), &unlock_challenge);
    assert_result(
        &h.post_lost_mode(&Via::Tailnet, Some(&unlock_body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(
        sink.calls.load(Ordering::SeqCst),
        1,
        "only the valid one armed"
    );
}

/// RMC-LM3: the converse. A lost-mode challenge can never be redeemed to unlock the PC.
#[tokio::test(start_paused = true)]
async fn test_rmclm3_a_lost_mode_assertion_cannot_unlock() {
    let (h, sink) = harness_with(Options::funnel()).await;
    h.source.set_locked();
    let challenge = h.challenge_of(&h.lost_mode_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert!(h.source.unlock_ids().is_empty(), "no UnlockSession call");
    assert_eq!(sink.calls.load(Ordering::SeqCst), 0);
}

/// RMC-LM4: a Funnel caller needs a session; the challenge is bound to it.
#[tokio::test(start_paused = true)]
async fn test_rmclm4_funnel_needs_a_session_and_the_challenge_is_bound_to_it() {
    let (h, sink) = harness_with(Options::funnel()).await;
    let anonymous = Via::funnel(IP_A);
    assert_result(
        &h.post_lost_mode(&anonymous, None).await,
        403,
        "login_required",
    );
    assert_result(
        &h.lost_mode_options(&anonymous).await,
        403,
        "login_required",
    );
    let s1 = h.session(IP_A).await;
    let s2 = h.session("203.0.113.20").await;
    let challenge = h.challenge_of(&h.lost_mode_options(&s1).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_result(
        &h.post_lost_mode(&s2, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(sink.calls.load(Ordering::SeqCst), 0);
}

/// RMC-LM5: arming is a restriction, so it is **not** gated by `allow_unlock`: a PC that never
/// allows remote unlock can still be put in lost mode from the phone.
#[tokio::test(start_paused = true)]
async fn test_rmclm5_arming_is_not_gated_by_allow_unlock() {
    let (h, sink) = harness_with(Options {
        allow_unlock: false,
        ..Options::funnel()
    })
    .await;
    assert_result(&arm_with(&h, &Via::Tailnet).await, 202, "lost_mode_armed");
    assert_eq!(sink.calls.load(Ordering::SeqCst), 1);
}

/// RMC-LM6: passkeys not configured, or no daemon client wired: closed, nothing armed.
#[tokio::test(start_paused = true)]
async fn test_rmclm6_unconfigured_paths_fail_closed() {
    let (none, sink) = harness_with(Options {
        allow_unlock: true,
        ..Options::default()
    })
    .await;
    assert_result(
        &none.post_lost_mode(&Via::Tailnet, None).await,
        403,
        "passkeys_not_configured",
    );
    assert_result(
        &none.lost_mode_options(&Via::Tailnet).await,
        403,
        "passkeys_not_configured",
    );
    assert_eq!(sink.calls.load(Ordering::SeqCst), 0);

    // A valid assertion but no daemon client wired: 503, never a false "armed".
    let h = Harness::start_with(Options::funnel()).await;
    assert_result(&arm_with(&h, &Via::Tailnet).await, 503, "unavailable");
}

/// RMC-LM7: a daemon that refuses or fails answers 503; the answer never claims "armed".
#[tokio::test(start_paused = true)]
async fn test_rmclm7_a_daemon_failure_is_never_reported_as_armed() {
    let (h, sink) = harness_with(Options::funnel()).await;
    for err in [
        LostModeError::Io,
        LostModeError::Protocol,
        LostModeError::Refused,
    ] {
        *sink.fail.lock().unwrap() = Some(err);
        assert_result(&arm_with(&h, &Via::Tailnet).await, 503, "unavailable");
    }
    *sink.fail.lock().unwrap() = None;
    assert_result(&arm_with(&h, &Via::Tailnet).await, 202, "lost_mode_armed");
}

/// RMC-LM8 (the reversibility ruling): the companion has no route that clears lost mode, under
/// any verb or path a client might guess.
#[tokio::test(start_paused = true)]
async fn test_rmclm8_no_remote_route_clears_lost_mode() {
    let (h, sink) = harness_with(Options::funnel()).await;
    let owner = h.owner.clone();
    for path in [
        "/api/lost-mode/clear",
        "/api/lost-mode/disarm",
        "/api/lost-mode/off",
        "/api/auth/lost-mode/clear",
        "/api/clear-lost-mode",
    ] {
        assert_eq!(
            h.send(&Via::Tailnet, "POST", path, &[("Origin", ORIGIN)], None)
                .await
                .status,
            404,
            "{path}"
        );
    }
    for verb in ["GET", "DELETE", "PUT", "PATCH"] {
        let r = h
            .send(&Via::Tailnet, verb, "/api/lost-mode", &[], None)
            .await;
        assert!(
            r.status == 405 || r.status == 404 || r.status == 400,
            "{verb}: {}",
            r.status
        );
        assert_eq!(sink.calls.load(Ordering::SeqCst), 0, "{verb} arms nothing");
    }
    // An armed request body cannot carry a "clear" instruction either: the body is only ever
    // an assertion.
    let challenge = h.challenge_of(&h.lost_mode_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&owner, &challenge);
    assert_result(
        &h.post_lost_mode(&Via::Tailnet, Some(&body)).await,
        202,
        "lost_mode_armed",
    );
}

/// RMC-LM9: one audited `WARN remote lost mode requested path=… credential=…` line per accepted
/// request, no secret in any log line, and a refusal line for a rejected assertion.
#[tokio::test(start_paused = true)]
async fn test_rmclm9_arming_is_audited_without_secrets() {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(capture.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let (h, _sink) = harness_with(Options::funnel()).await;
    let owner = h.owner.clone();
    // A rejected assertion, then an accepted one.
    let challenge = h.challenge_of(&h.lost_mode_options(&Via::Tailnet).await);
    let bad = h.assertion(&owner, &challenge, UP, 0, Some(&OWNER_HANDLE));
    assert_eq!(
        h.post_lost_mode(&Via::Tailnet, Some(&bad)).await.status,
        403
    );
    assert_result(&arm_with(&h, &Via::Tailnet).await, 202, "lost_mode_armed");

    let text = capture.text();
    let lines =
        |needle: &str| -> Vec<&str> { text.lines().filter(|l| l.contains(needle)).collect() };
    let requested = lines("remote lost mode requested");
    assert_eq!(requested.len(), 1, "{text}");
    assert!(requested[0].contains("WARN"), "{}", requested[0]);
    assert!(requested[0].contains("tailnet"), "{}", requested[0]);
    assert!(requested[0].contains("credential"), "{}", requested[0]);
    assert_eq!(lines("remote lost mode refused").len(), 1, "{text}");
    let mut forbidden: Vec<String> = h.secrets.lock().unwrap().clone();
    forbidden.extend([
        owner.credential_id_b64(),
        to_hex(&owner.credential_id),
        b64url(&owner.public_key()),
        b64url(&OWNER_HANDLE),
        LOGIN.to_string(),
    ]);
    for needle in forbidden {
        assert!(!text.contains(&needle), "log leaks {needle}");
    }
}
