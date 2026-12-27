//! HWK42: the daemon decides whether the companion may unlock remotely (GitHub #817, owner
//! decision of 2026-12-19: in `key_only` and `key_and_face` the companion's opt-in,
//! passkey-authenticated remote unlock is refused too; "key required" means required
//! everywhere).
//!
//! `soos-remote` asks with `RequestKind::RemoteUnlockPermit` right before `UnlockSession`. The
//! daemon answers from `[hwkey] mode` alone: `Allow`/`PolicyRefused` ("permitted", never a
//! biometric match) in `off` and `fallback`, `Deny`/`PolicyRefused` in the modes that require
//! the key. The same `SO_PEERCRED` rule as `Auth` applies (a peer only for its own UID). The
//! answer never wakes the camera and never touches an attempt.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses direct assertions"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::hwkey_unlock::{KeyOpener, KeyUnlock, RelayKey};
use soos_hwkey::{CredentialStore, KeyMode, KeyPolicy, UserName};
use soos_hwkey_adapter::{AuthenticatorError, CredentialStoreFile};
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION, REQUEST_ID_LEN,
};

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// No key is ever plugged: the permit must not need one.
struct NoKey;

impl KeyOpener for NoKey {
    fn open_holding(
        &self,
        _store: &CredentialStore,
        _user: &UserName,
        _deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError> {
        Err(AuthenticatorError::NoCredentials)
    }
}

/// How the test wires the key mode into the dispatcher.
#[derive(Clone, Copy)]
enum Wiring {
    /// Nothing: the dispatcher of a daemon without `[hwkey]`.
    None,
    /// `with_key_mode` only, as `main.rs` does for every mode.
    KeyMode(KeyMode),
    /// `with_hwkey_unlock` only (the key unlock of the PAM path).
    HwkeyUnlock(KeyMode),
}

struct Daemon {
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn daemon(wiring: Wiring) -> Daemon {
    let dir = tempfile::tempdir().unwrap();
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    let mut dispatcher = ConnectionDispatcher::new(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(2_000),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        health,
    );
    match wiring {
        Wiring::None => {}
        Wiring::KeyMode(mode) => dispatcher = dispatcher.with_key_mode(mode),
        Wiring::HwkeyUnlock(mode) => {
            let unlock = KeyUnlock::new(
                KeyPolicy::new(mode, false, false).unwrap(),
                CredentialStoreFile::new(dir.path().join("hwkey")),
                Arc::new(NoKey),
            );
            dispatcher = dispatcher.with_hwkey_unlock(Arc::new(unlock));
        }
    }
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

async fn ask(daemon: &Daemon, uid_hint: u32) -> (Verdict, ReasonClass) {
    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::RemoteUnlockPermit,
        request_id: [0x42; REQUEST_ID_LEN],
        uid_hint,
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut stream = UnixStream::connect(&daemon.sock).await.unwrap();
    stream
        .write_all(&encode_request(&request).unwrap())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut len = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut len))
        .await
        .expect("the daemon answers within the bound")
        .unwrap();
    let mut frame = len.to_vec();
    frame.resize(4 + u32::from_be_bytes(len) as usize, 0);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    let response = decode::<Response>(&frame).unwrap();
    assert!(
        response.matches_request(&request.request_id),
        "bound to the request"
    );
    (response.verdict, response.reason_class)
}

const PERMITTED: (Verdict, ReasonClass) = (Verdict::Allow, ReasonClass::PolicyRefused);
const KEY_REQUIRED: (Verdict, ReasonClass) = (Verdict::Deny, ReasonClass::PolicyRefused);

/// The modes that require the key refuse the companion's remote unlock, wired as `main.rs` does.
#[tokio::test]
async fn test_hwk42_key_modes_refuse_the_remote_unlock() {
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace] {
        let daemon = daemon(Wiring::KeyMode(mode));
        assert_eq!(ask(&daemon, own_uid()).await, KEY_REQUIRED, "{mode:?}");
    }
}

/// `off` and `fallback` permit it, exactly as before the decision.
#[tokio::test]
async fn test_hwk42_off_and_fallback_permit_the_remote_unlock() {
    for mode in [KeyMode::Off, KeyMode::Fallback] {
        let daemon = daemon(Wiring::KeyMode(mode));
        assert_eq!(ask(&daemon, own_uid()).await, PERMITTED, "{mode:?}");
    }
    // A daemon without `[hwkey]` is `off`.
    assert_eq!(ask(&daemon(Wiring::None), own_uid()).await, PERMITTED);
}

/// The key unlock of the PAM path carries its mode to the permit too, so a dispatcher wired
/// only with `with_hwkey_unlock` never permits a remote unlock in a mode that requires the key.
#[tokio::test]
async fn test_hwk42_hwkey_unlock_wiring_also_refuses() {
    for (mode, expected) in [
        (KeyMode::KeyOnly, KEY_REQUIRED),
        (KeyMode::KeyAndFace, KEY_REQUIRED),
        (KeyMode::Fallback, PERMITTED),
    ] {
        let daemon = daemon(Wiring::HwkeyUnlock(mode));
        assert_eq!(ask(&daemon, own_uid()).await, expected, "{mode:?}");
    }
}

/// An unprivileged peer may ask only for its own UID (the `SO_PEERCRED` rule of `Auth`); the
/// answer is a refusal, never a permit.
#[tokio::test]
async fn test_hwk42_permit_for_another_uid_is_refused() {
    let uid = own_uid();
    if uid == 0 {
        // Root may ask for any UID; the rule under test is the unprivileged one.
        return;
    }
    let other = uid.wrapping_add(1);
    for wiring in [Wiring::None, Wiring::KeyMode(KeyMode::Off)] {
        let (verdict, reason) = ask(&daemon(wiring), other).await;
        assert_eq!(verdict, Verdict::ProtocolError);
        assert_eq!(reason, ReasonClass::UidMismatch);
    }
}
