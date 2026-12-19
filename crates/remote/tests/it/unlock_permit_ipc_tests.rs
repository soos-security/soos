//! Contract tests of the daemon client that asks whether the companion may unlock remotely
//! (GitHub #817, owner decision of 2026-12-19; matrix HWK43).
//!
//! A fake `soos-daemon` listens on a socket inside a `TempDir`, decodes the request with
//! `soos-protocol` and answers from a per-test script. The client must send exactly one
//! `RequestKind::RemoteUnlockPermit` request for its own uid, treat only a fresh, request-bound
//! `Allow` as a permit and a fresh, bound `Deny`/`PolicyRefused` as "the key is required", and
//! fail closed on everything else, a non-root daemon peer included.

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
use soos_remote::unlock_permit::{
    DaemonUnlockPermitClient, UnlockPermit, UnlockPermitError, UnlockPermitSource,
};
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
                    panic!("the permit client must send a Request");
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
    fn client(&self) -> DaemonUnlockPermitClient {
        DaemonUnlockPermitClient::new(self.path.clone(), own_uid())
            .with_expected_daemon_uid(own_uid())
    }
}

/// HWK43: one `RemoteUnlockPermit` request for the own uid; a fresh bound `Allow` permits and a
/// fresh bound `Deny`/`PolicyRefused` says the key is required.
#[tokio::test]
async fn test_hwk43_sends_one_permit_request_for_its_own_uid() {
    let daemon = fake(Answer::Fresh(Verdict::Allow, ReasonClass::PolicyRefused));
    assert_eq!(daemon.client().check().await, Ok(UnlockPermit::Permitted));
    {
        let requests = daemon.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, RequestKind::RemoteUnlockPermit);
        assert_eq!(requests[0].uid_hint, own_uid());
        assert_eq!(requests[0].service, CAMERA_DAEMON_SERVICE);
    }

    let daemon = fake(Answer::Fresh(Verdict::Deny, ReasonClass::PolicyRefused));
    assert_eq!(daemon.client().check().await, Ok(UnlockPermit::KeyRequired));
}

/// HWK43: every other verdict or reason (an older daemon answers `ProtocolError`/
/// `MalformedRequest`), a foreign nonce, a stale stamp and garbage are failures, never a permit.
#[tokio::test]
async fn test_hwk43_only_a_fresh_bound_allow_permits() {
    for (answer, expected) in [
        (
            Answer::Fresh(Verdict::Unavailable, ReasonClass::InternalError),
            UnlockPermitError::Protocol,
        ),
        (
            Answer::Fresh(Verdict::ProtocolError, ReasonClass::MalformedRequest),
            UnlockPermitError::Protocol,
        ),
        (
            Answer::Fresh(Verdict::ProtocolError, ReasonClass::UidMismatch),
            UnlockPermitError::Protocol,
        ),
        (
            Answer::Fresh(Verdict::Deny, ReasonClass::ScoreBelowThreshold),
            UnlockPermitError::Protocol,
        ),
        (Answer::ForeignNonce, UnlockPermitError::Protocol),
        (Answer::Stale, UnlockPermitError::Protocol),
        (Answer::Garbage, UnlockPermitError::Protocol),
    ] {
        let daemon = fake(answer);
        assert_eq!(daemon.client().check().await, Err(expected));
    }
}

/// HWK43: a missing socket, a silent daemon and a non-root daemon peer fail closed within the
/// bounds.
#[tokio::test]
async fn test_hwk43_io_failures_and_a_non_root_peer_fail_closed() {
    let missing =
        DaemonUnlockPermitClient::new(PathBuf::from("/nonexistent/daemon.sock"), own_uid());
    assert_eq!(missing.check().await, Err(UnlockPermitError::Io));

    let silent = fake(Answer::Silent);
    let started = std::time::Instant::now();
    assert_eq!(silent.client().check().await, Err(UnlockPermitError::Io));
    assert!(
        started.elapsed() < std::time::Duration::from_millis(soos_remote::UNLOCK_FLOW_DEADLINE_MS),
        "the permit gives up inside the unlock flow deadline"
    );

    // The default expected daemon uid is root: the (non-root) fake is refused before any byte
    // is written, so the request never reaches it.
    if own_uid() != 0 {
        let daemon = fake(Answer::Fresh(Verdict::Allow, ReasonClass::PolicyRefused));
        let client = DaemonUnlockPermitClient::new(daemon.path.clone(), own_uid());
        assert_eq!(client.check().await, Err(UnlockPermitError::Io));
        assert!(daemon.requests.lock().unwrap().is_empty());
    }
}
