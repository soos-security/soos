//! ACT6, ACT7 and ACT9–ACT11 (GitHub #921, ADR 2026-12-26 "Last Way of Opening, Kept in the
//! Memory of the Daemon"; spec `AI/architect_spec_phone_activity.md` section 5): what the daemon
//! notes as the last yes of an account, and who may read it. The words of the security key are in
//! `hwkey_unlock_tests.rs`, the tap in `tap_unlock_notice_tests.rs`.
//!
//! Every exchange runs on a socket pair, so the daemon has finished with the connection, note
//! included, when `handle_connection` returns.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

use crate::common::{
    build_pipeline, build_worker, failing_clock, fast_presence_config, locked_session, Enrollment,
    PipelineOptions, PipelineParts, ScriptedAccountGuard, MS_NS,
};
use soos_daemon::config::{AuthConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::lock_state::LOCK_STATE_MAX_REQUESTS_PER_SEC;
use soos_daemon::lost_mode::{LostMode, LostModeSign};
use soos_daemon::pipeline::{current_boot_nanos, current_monotonic_nanos};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::logind::PresenceLogindError;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome};
use soos_daemon::unlock_grants::UnlockGrants;
use soos_daemon::DaemonError;
use soos_hwkey::KeyMode;
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    LastUnlockResponse, ReasonClass, Request, RequestKind, Response, UnlockGrant, UnlockMethod,
    Verdict, CURRENT_VERSION, REQUEST_ID_LEN,
};

const ID: [u8; REQUEST_ID_LEN] = [0x2C; REQUEST_ID_LEN];

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn config(dir: &tempfile::TempDir) -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections: 8,
        connection_timeout: Duration::from_millis(5_000),
        enforce_active_session: false,
        logind_sessions_dir: dir.path().join("sessions"),
    }
}

/// A dispatcher without a face pipeline, enough to read the table.
fn reader(grants: &UnlockGrants) -> ConnectionDispatcher {
    let dir = tempfile::tempdir().unwrap();
    ConnectionDispatcher::new(config(&dir), Arc::new(HealthState::new()))
        .with_unlock_grants(grants.clone())
}

struct Face {
    dispatcher: ConnectionDispatcher,
    grants: UnlockGrants,
    parts: PipelineParts,
    _dir: tempfile::TempDir,
}

/// A dispatcher that recognises the face of the peer, `sudo` and the like included.
async fn face() -> Face {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(own_uid(), Enrollment::LiveIdentity)];
    let parts = build_pipeline(options).await;
    let dir = tempfile::tempdir().unwrap();
    let grants = UnlockGrants::default();
    let dispatcher = ConnectionDispatcher::with_pipeline(
        config(&dir),
        Arc::new(HealthState::new()),
        parts.components.clone(),
    )
    .with_auth_config(AuthConfig {
        elevation: ElevationPolicy::Allow,
        ..AuthConfig::default()
    })
    .with_unlock_grants(grants.clone());
    Face {
        dispatcher,
        grants,
        parts,
        _dir: dir,
    }
}

fn request(kind: RequestKind, uid_hint: u32, service: &str) -> Vec<u8> {
    encode_request(&Request {
        version: CURRENT_VERSION,
        kind,
        request_id: ID,
        uid_hint,
        service: service.into(),
        deadline_monotonic_ns: u64::MAX,
    })
    .unwrap()
}

/// One request and its answer; the daemon is done with the connection when this returns.
async fn exchange(dispatcher: &ConnectionDispatcher, frame: &[u8]) -> Vec<u8> {
    let (mut client, server) = UnixStream::pair().unwrap();
    client.write_all(frame).await.unwrap();
    let ask = async move {
        let mut len = [0u8; 4];
        client.read_exact(&mut len).await.unwrap();
        let mut answer = len.to_vec();
        answer.resize(4 + u32::from_be_bytes(len) as usize, 0);
        client.read_exact(&mut answer[4..]).await.unwrap();
        answer
    };
    let (answer, _) = tokio::join!(ask, dispatcher.handle_connection(server));
    answer
}

async fn auth(face: &Face, service: &str) -> Verdict {
    let frame = request(RequestKind::Auth, own_uid(), service);
    let answer = exchange(&face.dispatcher, &frame).await;
    decode::<Response>(&answer).unwrap().verdict
}

/// The grant of `uid`, or the refusal.
async fn last_unlock(
    dispatcher: &ConnectionDispatcher,
    uid: u32,
) -> Result<Option<UnlockGrant>, (Verdict, ReasonClass)> {
    let frame = request(RequestKind::LastUnlock, uid, "soos-remote");
    let answer = exchange(dispatcher, &frame).await;
    match decode::<LastUnlockResponse>(&answer) {
        Ok(answer) => {
            assert!(answer.is_current() && answer.matches_request(&ID));
            Ok(answer.grant)
        }
        Err(_) => {
            let refusal = decode::<Response>(&answer).expect("an answer or a refusal");
            Err((refusal.verdict, refusal.reason_class))
        }
    }
}

/// ACT6: a yes for the lock screen is noted, with a time read while it was decided, and served.
#[tokio::test]
async fn test_act6_a_delivered_face_is_noted() {
    let face = face().await;
    let before = current_boot_nanos().unwrap() / MS_NS;
    assert_eq!(auth(&face, "swaylock").await, Verdict::Allow);
    let after = current_boot_nanos().unwrap() / MS_NS;
    let grant = last_unlock(&face.dispatcher, own_uid())
        .await
        .unwrap()
        .expect("noted");
    assert_eq!(grant.method, UnlockMethod::Face);
    assert!((before..=after).contains(&grant.boot_ms));
}

/// ACT6: a yes that never reached the lock screen opened nothing.
#[tokio::test]
async fn test_act6_an_undelivered_yes_is_not_noted() {
    let face = face().await;
    let (mut client, server) = UnixStream::pair().unwrap();
    client
        .write_all(&request(RequestKind::Auth, own_uid(), "swaylock"))
        .await
        .unwrap();
    drop(client);
    assert!(face.dispatcher.handle_connection(server).await.is_err());
    assert!(face.parts.camera.wakes() > 0, "the face was checked");
    let now = current_boot_nanos().unwrap();
    assert_eq!(face.grants.view(own_uid(), now), None);
}

/// ACT7: `sudo` and the like open no session, and a refusal or the permit of the remote unlock is
/// not a yes for one.
#[tokio::test]
async fn test_act7_only_the_yes_for_a_session_is_noted() {
    let face = face().await;
    let noted = || {
        face.grants
            .view(own_uid(), current_boot_nanos().unwrap())
            .is_some()
    };
    for service in [
        "sudo",
        "sudo-i",
        "su",
        "su-l",
        "runuser",
        "runuser-l",
        "polkit-1",
    ] {
        assert_eq!(auth(&face, service).await, Verdict::Allow, "{service}");
        assert!(!noted(), "{service}");
    }
    let permit = request(RequestKind::RemoteUnlockPermit, own_uid(), "soos-remote");
    let answer = exchange(&face.dispatcher, &permit).await;
    assert_eq!(decode::<Response>(&answer).unwrap().verdict, Verdict::Allow);
    assert!(!noted(), "a permit");

    face.parts.other_identity.store(true, Ordering::SeqCst);
    assert_ne!(auth(&face, "swaylock").await, Verdict::Allow);
    assert!(!noted(), "a refusal");
    face.parts.other_identity.store(false, Ordering::SeqCst);
    assert_eq!(auth(&face, "swaylock").await, Verdict::Allow);
    assert!(noted(), "the rig does note a session");
}

/// GitHub #927: `doas` and `please` open no session either.
#[tokio::test]
async fn test_efs7_doas_and_please_are_not_noted_as_an_unlock() {
    let face = face().await;
    for service in ["doas", "please"] {
        assert_eq!(auth(&face, service).await, Verdict::Allow, "{service}");
        let noted = face.grants.view(own_uid(), current_boot_nanos().unwrap());
        assert!(noted.is_none(), "{service}");
    }
}

/// ACT9: an account reads its own slot only, for thirty seconds, and never without a clock.
#[tokio::test]
async fn test_act9_own_account_while_it_is_recent() {
    static OFFSET: AtomicU64 = AtomicU64::new(0);
    fn boot() -> Result<u64, DaemonError> {
        current_boot_nanos().map(|now| now + OFFSET.load(Ordering::SeqCst))
    }
    let uid = own_uid();
    let grants = UnlockGrants::default();
    let dispatcher = reader(&grants).with_boot_clock_fn(boot);
    assert_eq!(last_unlock(&dispatcher, uid).await, Ok(None));
    let at = boot().unwrap();
    grants.record(uid + 1, UnlockMethod::Tap, at);
    assert_eq!(last_unlock(&dispatcher, uid).await, Ok(None));
    if uid != 0 {
        assert_eq!(
            last_unlock(&dispatcher, uid + 1).await,
            Err((Verdict::ProtocolError, ReasonClass::UidMismatch))
        );
    }
    grants.record(uid, UnlockMethod::Tap, at);
    let grant = UnlockGrant {
        method: UnlockMethod::Tap,
        boot_ms: at / MS_NS,
    };
    assert_eq!(last_unlock(&dispatcher, uid).await, Ok(Some(grant)));
    let blind = reader(&grants).with_boot_clock_fn(failing_clock);
    assert_eq!(last_unlock(&blind, uid).await, Ok(None));
    OFFSET.store(31_000 * MS_NS, Ordering::SeqCst);
    assert_eq!(last_unlock(&dispatcher, uid).await, Ok(None));
}

/// ACT9: the quota is the one of the lock screen, shared with its other questions.
#[tokio::test]
async fn test_act9_the_lock_screen_quota_is_shared() {
    fn frozen() -> Result<u64, DaemonError> {
        Ok(5_000 * MS_NS)
    }
    let dispatcher = reader(&UnlockGrants::default()).with_clock_fn(frozen);
    for _ in 1..LOCK_STATE_MAX_REQUESTS_PER_SEC {
        let sign = request(RequestKind::LostModeSign, own_uid(), "soos-lockstatus");
        exchange(&dispatcher, &sign).await;
    }
    assert_eq!(last_unlock(&dispatcher, own_uid()).await, Ok(None));
    assert_eq!(
        last_unlock(&dispatcher, own_uid()).await,
        Err((Verdict::ProtocolError, ReasonClass::RateLimited))
    );
}

/// ACT10: the answer is the same bytes whether lost mode is on or not and whatever the key mode.
#[tokio::test]
async fn test_act10_the_answer_says_nothing_of_lost_mode_or_of_the_key_mode() {
    for noted in [false, true] {
        let runtime = tempfile::tempdir().unwrap();
        let lost = LostMode::new(runtime.path().to_path_buf());
        let grants = UnlockGrants::default();
        if noted {
            grants.record(own_uid(), UnlockMethod::Face, current_boot_nanos().unwrap());
        }
        let question = request(RequestKind::LastUnlock, own_uid(), "soos-remote");
        let plain = exchange(&reader(&grants), &question).await;
        assert!(decode::<LastUnlockResponse>(&plain).is_ok());
        for engaged in [false, true] {
            if engaged {
                lost.arm().unwrap();
            }
            for mode in [
                KeyMode::Off,
                KeyMode::KeyOnly,
                KeyMode::KeyAndFace,
                KeyMode::Fallback,
            ] {
                let dispatcher = reader(&grants)
                    .with_lost_mode(lost.clone())
                    .with_lost_mode_sign(LostModeSign::new(true, "Call me".into()))
                    .with_key_mode(mode);
                assert_eq!(exchange(&dispatcher, &question).await, plain);
            }
        }
    }
}

/// ACT11: an arrival is noted once logind accepted the unlock, with a time read before the call; a
/// failed or silent logind notes nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_act11_an_arrival_is_noted_after_the_unlock_call() {
    const UID: u32 = 1000;
    for (result, noted) in [
        (Ok(()), true),
        (Err(PresenceLogindError::BusUnavailable), false),
        (Err(PresenceLogindError::Timeout), false),
    ] {
        test_clock!(OFFSET, clock);
        OFFSET.store(0, Ordering::SeqCst);
        let mut fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        let grants = UnlockGrants::default();
        fx.worker = fx.worker.with_unlock_grants(grants.clone());
        fx.logind
            .set_sessions(vec![locked_session("2", UID, "alice")]);
        *fx.logind.0.unlock_result.lock().unwrap() = result;
        let at_call: Arc<Mutex<Option<(u64, bool)>>> = Arc::default();
        let (seen, table) = (Arc::clone(&at_call), grants.clone());
        *fx.logind.0.on_unlock.lock().unwrap() = Some(Box::new(move || {
            let now = current_boot_nanos().unwrap();
            *seen.lock().unwrap() = Some((now / MS_NS, table.view(UID, now).is_some()));
            // Long enough that a time read after the call differs in milliseconds.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }));
        fx.worker.tick().await;
        OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
        let tick = fx.worker.tick().await;
        assert_eq!(
            matches!(tick, PresenceTick::Scanned(ScanOutcome::Unlocked { .. })),
            noted,
            "{tick:?}"
        );
        let (called_at, early) = at_call.lock().unwrap().expect("UnlockSession was called");
        assert!(!early, "noted before the call");
        let grant = grants.view(UID, current_boot_nanos().unwrap());
        assert_eq!(grant.is_some(), noted);
        if let Some(grant) = grant {
            assert_eq!(grant.method, UnlockMethod::Arrival);
            assert!(grant.boot_ms <= called_at, "read before the call");
        }
    }
}
