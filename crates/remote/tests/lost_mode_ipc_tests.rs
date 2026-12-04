//! Contract tests of the daemon client that arms lost mode (security review 2026-11-10,
//! PPHY-02 / GitHub #570; matrix RMC-LM10..RMC-LM12).
//!
//! A fake `soos-daemon` listens on a socket inside a `TempDir`, decodes the request with
//! `soos-protocol` and answers from a per-test script. The client must send exactly one
//! `RequestKind::LostMode` request for its own uid, treat only a fresh, request-bound `Allow`
//! as success, and refuse a daemon peer that is not root.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_remote::lost_mode::{DaemonLostModeClient, LostModeError, LostModeSink};
use soos_remote::CAMERA_DAEMON_SERVICE;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn mono_now_ns() -> u64 {
    let ts = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(ts.tv_sec()).unwrap() * 1_000_000_000 + u64::try_from(ts.tv_nsec()).unwrap()
}

/// What the fake answers.
#[derive(Clone, Copy)]
enum Answer {
    Fresh(Verdict, ReasonClass),
    ForeignNonce,
    Stale,
    Garbage,
    Silent,
}

struct Fake {
    path: PathBuf,
    requests: Arc<Mutex<Vec<Request>>>,
    _dir: tempfile::TempDir,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn fake(answer: Answer) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let seen = Arc::clone(&seen);
            tokio::spawn(async move {
                let mut len = [0u8; 4];
                stream.read_exact(&mut len).await.unwrap();
                let mut payload = vec![0u8; usize::try_from(u32::from_be_bytes(len)).unwrap()];
                stream.read_exact(&mut payload).await.unwrap();
                let (message, _) = decode_client_message(&payload).expect("decodable request");
                let ClientMessage::Request(req) = message else {
                    panic!("the lost-mode client must send a Request");
                };
                seen.lock().unwrap().push(req.clone());
                let now = mono_now_ns();
                let bytes = match answer {
                    Answer::Fresh(verdict, reason) => encode(&Response {
                        version: CURRENT_VERSION,
                        request_id: req.request_id,
                        verdict,
                        reason_class: reason,
                        issued_monotonic_ns: now,
                        expires_monotonic_ns: now + 2_000_000_000,
                    })
                    .unwrap(),
                    Answer::ForeignNonce => {
                        let mut id = req.request_id;
                        id[0] ^= 0xFF;
                        encode(&Response {
                            version: CURRENT_VERSION,
                            request_id: id,
                            verdict: Verdict::Allow,
                            reason_class: ReasonClass::PolicyRefused,
                            issued_monotonic_ns: now,
                            expires_monotonic_ns: now + 2_000_000_000,
                        })
                        .unwrap()
                    }
                    Answer::Stale => encode(&Response {
                        version: CURRENT_VERSION,
                        request_id: req.request_id,
                        verdict: Verdict::Allow,
                        reason_class: ReasonClass::PolicyRefused,
                        issued_monotonic_ns: now.saturating_sub(3_000_000_000),
                        expires_monotonic_ns: now.saturating_sub(1_000_000_000),
                    })
                    .unwrap(),
                    Answer::Garbage => vec![0, 0, 0, 3, 1, 2, 3],
                    Answer::Silent => Vec::new(),
                };
                if !bytes.is_empty() {
                    stream.write_all(&bytes).await.unwrap();
                    stream.flush().await.unwrap();
                }
                if matches!(answer, Answer::Silent) {
                    // Keep the connection open: the client must give up on its own bound.
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                }
            });
        }
    });
    Fake {
        path,
        requests,
        _dir: dir,
        task,
    }
}

impl Fake {
    fn client(&self) -> DaemonLostModeClient {
        DaemonLostModeClient::new(self.path.clone(), own_uid()).with_expected_daemon_uid(own_uid())
    }
}

/// RMC-LM10: one `LostMode` request for the own uid, and a fresh bound `Allow` is success.
#[tokio::test]
async fn test_rmclm10_sends_one_lost_mode_request_for_its_own_uid() {
    let daemon = fake(Answer::Fresh(Verdict::Allow, ReasonClass::PolicyRefused));
    daemon.client().arm().await.unwrap();
    let requests = daemon.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].kind, RequestKind::LostMode);
    assert_eq!(requests[0].uid_hint, own_uid());
    assert_eq!(requests[0].service, CAMERA_DAEMON_SERVICE);
}

/// RMC-LM11: every other verdict, a foreign nonce, a stale stamp and garbage are failures,
/// never "armed".
#[tokio::test]
async fn test_rmclm11_only_a_fresh_bound_allow_is_success() {
    for (answer, expected) in [
        (
            Answer::Fresh(Verdict::Unavailable, ReasonClass::InternalError),
            LostModeError::Refused,
        ),
        (
            Answer::Fresh(Verdict::ProtocolError, ReasonClass::UidMismatch),
            LostModeError::Refused,
        ),
        (
            Answer::Fresh(Verdict::Deny, ReasonClass::PolicyRefused),
            LostModeError::Refused,
        ),
        (Answer::ForeignNonce, LostModeError::Protocol),
        (Answer::Stale, LostModeError::Protocol),
        (Answer::Garbage, LostModeError::Protocol),
    ] {
        let daemon = fake(answer);
        assert_eq!(daemon.client().arm().await.unwrap_err(), expected);
    }
}

/// RMC-LM12: a missing socket, a silent daemon and a non-root daemon peer fail closed within
/// the bounds.
#[tokio::test]
async fn test_rmclm12_io_failures_and_a_non_root_peer_fail_closed() {
    let missing = DaemonLostModeClient::new(PathBuf::from("/nonexistent/daemon.sock"), own_uid());
    assert_eq!(missing.arm().await.unwrap_err(), LostModeError::Io);

    let silent = fake(Answer::Silent);
    assert_eq!(silent.client().arm().await.unwrap_err(), LostModeError::Io);

    // The default expected daemon uid is root: the (non-root) fake is refused before any byte
    // is written, so the request never reaches it.
    if own_uid() != 0 {
        let daemon = fake(Answer::Fresh(Verdict::Allow, ReasonClass::PolicyRefused));
        let client = DaemonLostModeClient::new(daemon.path.clone(), own_uid());
        assert_eq!(client.arm().await.unwrap_err(), LostModeError::Io);
        assert!(daemon.requests.lock().unwrap().is_empty());
    }
}
