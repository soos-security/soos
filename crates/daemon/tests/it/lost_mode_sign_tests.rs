//! LMS6–LMS7 (GitHub #908, owner decision 4 of 2026-12-23): the daemon side of the lost-mode
//! sign. Discreet by default: off, every answer shows nothing, armed or not; on, the sign shows
//! only while the latch is armed, with the configured contact line.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::{DaemonConfig, DispatcherConfig};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::error::DaemonError;
use soos_daemon::health::HealthState;
use soos_daemon::lost_mode::{LostMode, LostModeSign};
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    LostModeSignResponse, Request, RequestKind, Response, Verdict, CURRENT_VERSION, REQUEST_ID_LEN,
};

struct Daemon {
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn daemon(lost: LostMode, sign: LostModeSign) -> Daemon {
    let dir = tempfile::tempdir().unwrap();
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    let dispatcher = ConnectionDispatcher::new(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(2_000),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        health,
    )
    .with_lost_mode(lost)
    .with_lost_mode_sign(sign);
    let sock = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let dispatcher = Arc::new(dispatcher);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = Arc::clone(&dispatcher);
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });
    Daemon { sock, _dir: dir }
}

async fn ask_raw(daemon: &Daemon, uid_hint: u32) -> (Vec<u8>, [u8; REQUEST_ID_LEN]) {
    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::LostModeSign,
        request_id: [0x6B; REQUEST_ID_LEN],
        uid_hint,
        service: "soos-lockstatus".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut stream = UnixStream::connect(&daemon.sock).await.unwrap();
    stream
        .write_all(&encode_request(&request).unwrap())
        .await
        .unwrap();
    let mut len = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut len))
        .await
        .expect("answered within the bound")
        .unwrap();
    let mut frame = len.to_vec();
    frame.resize(4 + u32::from_be_bytes(len) as usize, 0);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    (frame, request.request_id)
}

async fn ask(daemon: &Daemon) -> LostModeSignResponse {
    let (frame, id) = ask_raw(daemon, nix::unistd::getuid().as_raw()).await;
    let answer = decode::<LostModeSignResponse>(&frame).expect("a sign answer");
    assert!(answer.is_current() && answer.matches_request(&id));
    answer
}

/// LMS6: off (the default), nothing is shown, armed or not; on, the sign follows the latch and
/// carries the contact line only while shown.
#[tokio::test]
async fn test_lms6_sign_follows_the_setting_and_the_latch() {
    let runtime = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let lost =
        LostMode::new(runtime.path().to_path_buf()).with_state_dir(state.path().to_path_buf());
    let off = daemon(lost.clone(), LostModeSign::default());
    let on = daemon(
        lost.clone(),
        LostModeSign::new(true, "Reward if found".into()),
    );
    for d in [&off, &on] {
        let a = ask(d).await;
        assert!(!a.show && a.contact.is_empty(), "unarmed");
    }
    lost.arm().unwrap();
    let a = ask(&off).await;
    assert!(!a.show && a.contact.is_empty(), "discreet by default");
    let a = ask(&on).await;
    assert!(a.show);
    assert_eq!(a.contact, "Reward if found");
}

/// LMS6: the same `SO_PEERCRED` rule as `Auth`: another UID is refused with a plain `Response`.
#[tokio::test]
async fn test_lms6_other_uid_is_refused() {
    let runtime = tempfile::tempdir().unwrap();
    let lost = LostMode::new(runtime.path().to_path_buf());
    lost.arm().unwrap();
    let d = daemon(lost, LostModeSign::new(true, String::new()));
    let me = nix::unistd::getuid().as_raw();
    if me == 0 {
        return;
    }
    let (frame, _) = ask_raw(&d, me.wrapping_add(1)).await;
    assert!(decode::<LostModeSignResponse>(&frame).is_err());
    let refusal = decode::<Response>(&frame).unwrap();
    assert_ne!(refusal.verdict, Verdict::Allow);
}

/// LMS7: the configuration keys: off and empty by default; a boolean and a valid contact are
/// accepted; a wrong type or an invalid contact is a hard error naming the key.
#[test]
fn test_lms7_lock_screen_sign_configuration() {
    let config = DaemonConfig::from_toml_str("").unwrap();
    assert!(!config.lost_mode.lock_screen_sign);
    assert!(config.lost_mode.lock_screen_contact.is_empty());
    let config = DaemonConfig::from_toml_str(
        "[lost_mode]\nlock_screen_sign = true\nlock_screen_contact = \"Call +33 6 00 00 00 00\"\n",
    )
    .unwrap();
    assert!(config.lost_mode.lock_screen_sign);
    assert_eq!(
        config.lost_mode.lock_screen_contact,
        "Call +33 6 00 00 00 00"
    );
    for (toml, key) in [
        (
            "[lost_mode]\nlock_screen_sign = \"yes\"\n",
            "lock_screen_sign",
        ),
        ("[lost_mode]\nlock_screen_sign = 1\n", "lock_screen_sign"),
        (
            "[lost_mode]\nlock_screen_contact = 42\n",
            "lock_screen_contact",
        ),
        (
            "[lost_mode]\nlock_screen_contact = \"line\\nbreak\"\n",
            "lock_screen_contact",
        ),
        (
            "[lost_mode]\nlock_screen_contact = \"rtl\\u202Eoverride\"\n",
            "lock_screen_contact",
        ),
    ] {
        match DaemonConfig::from_toml_str(toml) {
            Err(DaemonError::Config(msg)) => assert!(msg.contains(key), "{toml}: {msg}"),
            other => panic!("{toml} must be refused, got {other:?}"),
        }
    }
    let long = format!(
        "[lost_mode]\nlock_screen_contact = \"{}\"\n",
        "x".repeat(65)
    );
    assert!(DaemonConfig::from_toml_str(&long).is_err());
}

/// LMS6: the lock-screen quota: a burst beyond `LOCK_STATE_MAX_REQUESTS_PER_SEC` is refused with
/// `ProtocolError`/`RateLimited`, never answered with the sign.
#[tokio::test]
async fn test_lms6_burst_is_rate_limited() {
    use soos_protocol::types::ReasonClass;
    let runtime = tempfile::tempdir().unwrap();
    let lost = LostMode::new(runtime.path().to_path_buf());
    let d = daemon(lost, LostModeSign::default());
    let me = nix::unistd::getuid().as_raw();
    let mut refused = 0;
    for _ in 0..(soos_daemon::lock_state::LOCK_STATE_MAX_REQUESTS_PER_SEC + 4) {
        let (frame, _) = ask_raw(&d, me).await;
        if decode::<LostModeSignResponse>(&frame).is_err() {
            let refusal = decode::<Response>(&frame).unwrap();
            assert_eq!(
                (refusal.verdict, refusal.reason_class),
                (Verdict::ProtocolError, ReasonClass::RateLimited)
            );
            refused += 1;
        }
    }
    assert!(refused >= 1, "the burst meets the quota");
}
