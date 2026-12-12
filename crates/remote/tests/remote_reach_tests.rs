//! Contract tests of what a remote passkey reaches (security review 2026-11-10, batch 4,
//! GitHub #481; architect spec `AI/architect_spec_remote_passkey_reach.md` §10, matrix
//! RPR1–RPR8):
//!
//! - RPR1/RPR2 (#607): `allow_lock` / `allow_lock_funnel` and the per-caller lock gate;
//! - RPR3/RPR4 (#607): the unlock limiter and the `(Funnel, Unlock)` challenge pool are per
//!   web session;
//! - RPR5/RPR6 (#595): the camera view needs a locked session unless `camera_view_unlocked`;
//! - RPR7 (#637): `/etc/soos/disabled` (an injected path here) refuses unlock and camera,
//!   ends a running view and refuses a stream token issued before it;
//! - RPR8 (#607, #595): the three new `remote.toml` keys.
//!
//! Same deterministic harness as `camera_server_tests.rs` (frozen paused clock, scripted
//! logind, raw HTTP/1.1 over a Unix socket in a `TempDir`, WebAuthn ceremonies).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/passkey.rs"]
mod passkey;

#[path = "common/harness.rs"]
mod harness;

#[path = "common/push.rs"]
mod push;

#[path = "common/camera.rs"]
mod camera;

use std::path::Path;
use tokio::time::Instant as StdInstant;

use camera::*;
use harness::*;
use soos_remote::challenge::{ChallengeBinding, ChallengeError, ChallengePurpose, ChallengeStore};
use soos_remote::config::{parse_config_with_android, RemoteGates};
use soos_remote::identity::PathClass;
use soos_remote::{
    CAMERA_FIRST_FRAME_TIMEOUT_MS, CAMERA_SESSION_CHECK_MS, CHALLENGE_BYTES, KILL_SWITCH_PATH,
    MAX_AUTH_FAILURES, MAX_PENDING_CHALLENGES, MAX_WEB_SESSIONS, MIN_LOCK_INTERVAL_MS,
    MIN_UNLOCK_INTERVAL_MS,
};

const IP_A: &str = "203.0.113.10";
const IP_B: &str = "203.0.113.20";

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

fn capture_logs() -> (LogCapture, tracing::subscriber::DefaultGuard) {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(capture.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (capture, guard)
}

fn gates(allow_lock: bool, allow_lock_funnel: bool, camera_view_unlocked: bool) -> RemoteGates {
    RemoteGates {
        allow_lock,
        allow_lock_funnel,
        camera_view_unlocked,
    }
}

async fn lock_via(h: &Harness, via: &Via) -> HttpResponse {
    h.send(via, "POST", "/api/lock", &[("X-Soos-Action", "lock")], None)
        .await
}

/// A started and shown view (head plus first part).
async fn shown_view(h: &Harness, spy: &SourceSpy, via: &Via) -> ViewClient {
    let path = ready_view(h, via).await;
    let view = open_view(h, spy, via, &path, CAMERA_FIRST_FRAME_TIMEOUT_MS + 1000)
        .await
        .view();
    assert!(!view.parts.is_empty(), "the head comes with the first part");
    view
}

// ---------------------------------------------------------------------------------------
// RPR1/RPR2 — remote lock gates (#607)
// ---------------------------------------------------------------------------------------

/// RPR1: `allow_lock = false` answers `403 lock_disabled` on every path without a logind
/// read; `allow_lock_funnel = false` answers `403 lock_tailnet_only` over Funnel while the
/// tailnet keeps locking.
#[tokio::test(start_paused = true)]
async fn test_rpr_lock_disabled_and_tailnet_only() {
    let h = Harness::start_with(Options {
        gates: Some(gates(false, true, false)),
        ..Options::funnel()
    })
    .await;
    // Setup (GitHub #751): the tailnet locks below need a tailnet web session.
    h.sign_in_tailnet().await;
    assert_result(&h.lock(&[]).await, 403, "lock_disabled");
    let s = h.session(IP_A).await;
    let reads = h.source.reads();
    assert_result(&lock_via(&h, &s).await, 403, "lock_disabled");
    assert!(h.source.lock_ids().is_empty(), "no LockSession call");
    assert_eq!(
        h.source.reads(),
        reads,
        "a disabled lock never reads logind"
    );

    let h = Harness::start_with(Options {
        gates: Some(gates(true, false, false)),
        ..Options::funnel()
    })
    .await;
    // Setup (GitHub #751): the tailnet locks below need a tailnet web session.
    h.sign_in_tailnet().await;
    let s = h.session(IP_A).await;
    assert_result(&lock_via(&h, &s).await, 403, "lock_tailnet_only");
    assert!(h.source.lock_ids().is_empty());
    assert_result(&h.lock(&[]).await, 202, "lock_requested");
    assert_eq!(h.source.lock_ids(), vec![SESSION_ID.to_string()]);

    // The default gates keep the lock on both paths.
    assert_eq!(RemoteGates::default(), gates(true, true, false));
}

/// RPR2: the `MIN_LOCK_INTERVAL_MS` gate is kept per caller (the tailnet, each Funnel web
/// session): one caller's lock never makes another caller's lock answer `429`; every
/// accepted lock leaves one `remote lock requested` audit line.
#[tokio::test(start_paused = true)]
async fn test_rpr_lock_gate_is_per_caller() {
    let (capture, _guard) = capture_logs();
    let h = Harness::start_with(Options::funnel()).await;
    // Setup (GitHub #751): the tailnet locks below need a tailnet web session.
    h.sign_in_tailnet().await;
    let a = h.session(IP_A).await;
    let b = h.session(IP_B).await;
    assert_result(&lock_via(&h, &a).await, 202, "lock_requested");
    assert_result(&lock_via(&h, &a).await, 429, "rate_limited");
    assert_result(&lock_via(&h, &b).await, 202, "lock_requested");
    assert_result(&h.lock(&[]).await, 202, "lock_requested");
    assert_result(&h.lock(&[]).await, 429, "rate_limited");
    assert_eq!(h.source.lock_ids().len(), 3);
    h.advance_ms(MIN_LOCK_INTERVAL_MS + 1).await;
    assert_result(&lock_via(&h, &a).await, 202, "lock_requested");
    assert_eq!(h.source.lock_ids().len(), 4);
    let text = capture.text();
    assert_eq!(
        text.matches("remote lock requested").count(),
        4,
        "one audit line per accepted lock: {text}"
    );
}

// ---------------------------------------------------------------------------------------
// RPR3/RPR4 — per-session unlock limiter and pool (#607)
// ---------------------------------------------------------------------------------------

/// RPR3: `MAX_AUTH_FAILURES` rejected unlock bodies of web session A lock A out, not B.
#[tokio::test(start_paused = true)]
async fn test_rpr_unlock_limiter_is_per_session() {
    let h = Harness::start_with(Options::funnel()).await;
    h.source.set_locked();
    let a = h.session(IP_A).await;
    let b = h.session(IP_B).await;
    for _ in 0..MAX_AUTH_FAILURES {
        let r = h.post_unlock(&a, Some("{\"garbage\":true}")).await;
        assert_eq!(r.status, 400, "{}", r.result_or_body());
    }
    assert_result(
        &h.post_unlock(&a, Some("{\"garbage\":true}")).await,
        429,
        "rate_limited",
    );
    let owner = h.owner.clone();
    assert_result(&h.unlock_with(&b, &owner).await, 202, "unlock_requested");
    assert_eq!(h.source.unlock_ids(), vec![SESSION_ID.to_string()]);
}

/// RPR4: session A holding `MAX_PENDING_CHALLENGES` unlock challenges leaves session B
/// its own; the pool keeps a global cap of `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS`.
#[tokio::test(start_paused = true)]
async fn test_rpr_unlock_pool_is_per_session() {
    let h = Harness::start_with(Options::funnel()).await;
    let a = h.session(IP_A).await;
    let b = h.session(IP_B).await;
    for _ in 0..MAX_PENDING_CHALLENGES {
        assert_eq!(h.unlock_options(&a).await.status, 200);
    }
    assert_ne!(
        h.unlock_options(&a).await.status,
        200,
        "A's own pool is full"
    );
    let r = h.unlock_options(&b).await;
    assert_eq!(r.status, 200, "B keeps its pool: {}", r.result_or_body());

    // Store level: per binding, then the global cap.
    let t0 = StdInstant::now();
    let mut store = ChallengeStore::new();
    let mut n: u8 = 0;
    let mut next = || {
        n = n.wrapping_add(1);
        [n; CHALLENGE_BYTES]
    };
    for s in 0..MAX_WEB_SESSIONS {
        let binding = ChallengeBinding::WebSession([s as u8 + 1; 32]);
        for _ in 0..MAX_PENDING_CHALLENGES {
            assert_eq!(
                store.issue(
                    t0,
                    PathClass::Funnel,
                    ChallengePurpose::Unlock,
                    binding.clone(),
                    None,
                    next()
                ),
                Ok(0)
            );
        }
        assert_eq!(
            store.issue(
                t0,
                PathClass::Funnel,
                ChallengePurpose::Unlock,
                binding,
                None,
                next()
            ),
            Err(ChallengeError::PoolFull)
        );
    }
    assert_eq!(
        store.issue(
            t0,
            PathClass::Funnel,
            ChallengePurpose::Unlock,
            ChallengeBinding::WebSession([0xee; 32]),
            None,
            next()
        ),
        Err(ChallengeError::PoolFull),
        "global cap"
    );
    assert_eq!(
        store.pending(PathClass::Funnel, ChallengePurpose::Unlock),
        MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS
    );
}

// ---------------------------------------------------------------------------------------
// RPR5/RPR6 — camera only while locked (#595)
// ---------------------------------------------------------------------------------------

/// RPR5: with `camera_view_unlocked = false` a valid camera start answers
/// `409 session_unlocked` while the session is unlocked and `409 no_session` without one;
/// a locked session gets `200 view_ready`; `camera_view_unlocked = true` keeps the old
/// behaviour.
#[tokio::test(start_paused = true)]
async fn test_rpr_camera_start_refused_while_unlocked() {
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            gates: Some(RemoteGates::default()),
            ..Options::passkeys()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    let owner = h.owner.clone();
    assert_result(
        &camera_start_with(&h, &Via::Tailnet, &owner).await,
        409,
        "session_unlocked",
    );
    assert_eq!(camera_state(&h, &Via::Tailnet).await["state"], "idle");
    h.source.set_no_session();
    assert_result(
        &camera_start_with(&h, &Via::Tailnet, &owner).await,
        409,
        "no_session",
    );
    h.source.set_locked();
    let r = camera_start_with(&h, &Via::Tailnet, &owner).await;
    assert_result(&r, 200, "view_ready");

    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            gates: Some(gates(true, true, true)),
            ..Options::passkeys()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    let owner = h.owner.clone();
    let r = camera_start_with(&h, &Via::Tailnet, &owner).await;
    assert_result(&r, 200, "view_ready");
}

/// RPR6: a view started on a locked session ends at the next session check after the
/// session unlocks.
#[tokio::test(start_paused = true)]
async fn test_rpr_camera_view_ends_when_session_unlocks() {
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            gates: Some(RemoteGates::default()),
            ..Options::passkeys()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    h.source.set_locked();
    let mut view = shown_view(&h, &spy, &Via::Tailnet).await;
    assert!(
        view.ends_within(&h, &spy, CAMERA_SESSION_CHECK_MS + 1000, 100)
            .await
            .is_none(),
        "a locked session keeps the view"
    );
    h.source.set_unlocked();
    assert!(
        view.ends_within(&h, &spy, CAMERA_SESSION_CHECK_MS + 1000, 100)
            .await
            .is_some(),
        "the view ends at the next session check"
    );
    assert!(view.trailer);
}

// ---------------------------------------------------------------------------------------
// RPR7 — kill switch (#637)
// ---------------------------------------------------------------------------------------

fn touch(path: &Path) {
    std::fs::write(path, b"").unwrap();
}

/// RPR7: while the kill-switch flag exists (any entry, a dangling symlink included, and a
/// stat error other than "not found"), unlock options, unlock, camera options and camera
/// start are refused without an `UnlockSession` call; lock keeps working.
#[tokio::test(start_paused = true)]
async fn test_rpr_kill_switch_refuses_unlock_and_camera() {
    assert_eq!(KILL_SWITCH_PATH, "/etc/soos/disabled");
    let flags = tempfile::tempdir().unwrap();
    let flag = flags.path().join("disabled");
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            gates: Some(gates(true, true, false)),
            kill_switch: Some(flag.clone()),
            ..Options::passkeys()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    h.source.set_locked();
    let owner = h.owner.clone();

    // Engaged: a regular file.
    touch(&flag);
    assert_result(
        &h.unlock_options(&Via::Tailnet).await,
        403,
        "unlock_disabled",
    );
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some("{}")).await,
        403,
        "unlock_disabled",
    );
    assert_result(
        &camera_options(&h, &Via::Tailnet).await,
        403,
        "camera_disabled",
    );
    assert_result(
        &camera_start(&h, &Via::Tailnet, Some("{}")).await,
        403,
        "camera_disabled",
    );
    assert!(h.source.unlock_ids().is_empty());
    h.source.set_unlocked();
    assert_result(&h.lock(&[]).await, 202, "lock_requested");
    h.source.set_locked();

    // A dangling symlink counts.
    std::fs::remove_file(&flag).unwrap();
    std::os::unix::fs::symlink(flags.path().join("nowhere"), &flag).unwrap();
    assert_result(
        &h.unlock_options(&Via::Tailnet).await,
        403,
        "unlock_disabled",
    );
    std::fs::remove_file(&flag).unwrap();

    // Not engaged: the unlock goes through.
    assert_result(
        &h.unlock_with(&Via::Tailnet, &owner).await,
        202,
        "unlock_requested",
    );
    assert_eq!(h.source.unlock_ids().len(), 1);

    // Fail closed: a stat error other than "not found" (the parent is a file).
    let parent_file = flags.path().join("file");
    touch(&parent_file);
    let h2 = Harness::start_with(Options {
        kill_switch: Some(parent_file.join("disabled")),
        ..Options::passkeys()
    })
    .await;
    assert_result(
        &h2.unlock_options(&Via::Tailnet).await,
        403,
        "unlock_disabled",
    );

    // Re-checked right before UnlockSession: a flag created while the snapshot is read.
    h.advance_ms(MIN_UNLOCK_INTERVAL_MS + 1).await;
    let options = h.unlock_options(&Via::Tailnet).await;
    assert_eq!(options.status, 200);
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&owner, &challenge);
    let reads = h.source.reads();
    h.source.hold_next(1);
    let pending = spawn_exchange(
        &h.path,
        request_bytes(
            &Via::Tailnet,
            "POST",
            "/api/unlock",
            &[("X-Soos-Action", "unlock")],
            Some(&body),
        ),
    );
    h.source.wait_reads_at_least(reads + 1).await;
    touch(&flag);
    h.source.release();
    let r = match pending.await.unwrap() {
        Outcome::Response(r) => r,
        _ => panic!("no response"),
    };
    assert_result(&r, 403, "unlock_disabled");
    assert_eq!(h.source.unlock_ids().len(), 1, "no second UnlockSession");
}

/// RPR7b (#637, candid review round 1): the kill switch also reaches the camera view
/// itself. (a) A view already running ends at the next periodic check once the flag
/// exists, even with no web session and no lock-state gate (the check exists because a
/// kill-switch path is set). (b) A stream token issued before the flag is never redeemed
/// while the flag exists: `GET /api/camera/stream/<token>` answers `403 camera_disabled`
/// without building a preview source.
#[tokio::test(start_paused = true)]
async fn test_rpr_kill_switch_ends_running_view_and_refuses_stream() {
    let flags = tempfile::tempdir().unwrap();
    let flag = flags.path().join("disabled");
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            gates: Some(gates(true, true, true)),
            kill_switch: Some(flag.clone()),
            ..Options::passkeys()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    h.source.set_locked();

    // (a) A running view ends at the next check after the flag is engaged.
    let mut view = shown_view(&h, &spy, &Via::Tailnet).await;
    assert!(
        view.ends_within(&h, &spy, CAMERA_SESSION_CHECK_MS + 1000, 100)
            .await
            .is_none(),
        "without the flag the view keeps going"
    );
    touch(&flag);
    assert!(
        view.ends_within(&h, &spy, CAMERA_SESSION_CHECK_MS + 1000, 100)
            .await
            .is_some(),
        "the view ends at the next check once the flag exists"
    );
    assert!(view.trailer);
    drop(view);
    assert_result(
        &camera_start(&h, &Via::Tailnet, Some("{}")).await,
        403,
        "camera_disabled",
    );

    // (b) A token issued before the flag is refused at redemption.
    std::fs::remove_file(&flag).unwrap();
    h.advance_ms(CAMERA_SESSION_CHECK_MS).await;
    let path = ready_view(&h, &Via::Tailnet).await;
    let built = spy.built();
    touch(&flag);
    let r = open_view(
        &h,
        &spy,
        &Via::Tailnet,
        &path,
        CAMERA_FIRST_FRAME_TIMEOUT_MS + 1000,
    )
    .await
    .refused();
    assert_result(&r, 403, "camera_disabled");
    assert_eq!(spy.built(), built, "no preview source for a refused token");
}

// ---------------------------------------------------------------------------------------
// RPR8 — configuration keys (#607, #595)
// ---------------------------------------------------------------------------------------

/// RPR8: `allow_lock`, `allow_lock_funnel` (default `true`) and `camera_view_unlocked`
/// (default `false`) are optional TOML booleans; any other type is refused.
#[test]
fn test_rpr_config_gate_keys() {
    let base = "allowed_logins = [\"owner@example.com\"]\n";
    let loaded = parse_config_with_android(base, Some(Path::new("/run/user/1000"))).unwrap();
    assert_eq!(loaded.gates, gates(true, true, false));
    let text = format!(
        "{base}allow_lock = false\nallow_lock_funnel = false\ncamera_view_unlocked = true\n"
    );
    let loaded = parse_config_with_android(&text, Some(Path::new("/run/user/1000"))).unwrap();
    assert_eq!(loaded.gates, gates(false, false, true));
    for bad in [
        "allow_lock = \"false\"\n",
        "allow_lock_funnel = 0\n",
        "camera_view_unlocked = \"yes\"\n",
    ] {
        assert!(
            parse_config_with_android(&format!("{base}{bad}"), Some(Path::new("/run/user/1000")))
                .is_err(),
            "{bad}"
        );
    }
}
