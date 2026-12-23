//! The rate limit shared by the tap unlock and the remote unlock, companion side (GitHub #684,
//! owner decision of 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed
//! Challenge From the Paired Phone" item (16); matrix PTS8–PTS10).
//!
//! - PTS8: `DaemonUnlockPermitClient::with_tap_gate` asks with `RequestKind::RemoteUnlockGate`
//!   for its own uid and maps the four answers (permitted, key required, rate limited, locked
//!   out); anything else fails closed.
//! - PTS9: an older daemon closes the connection on the unknown kind: only then (closed before
//!   the first byte of a reply) one `RemoteUnlockPermit` request follows, mapped like the gate.
//!   A protocol error, a timeout or a missing daemon never falls back.
//! - PTS10: `POST /api/unlock` answers both new refusals with the existing `429 rate_limited`,
//!   never reaches logind, does not consume the companion's own interval and never counts a
//!   failure against the caller.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::harness;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use harness::*;
use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_remote::unlock_permit::{
    DaemonUnlockPermitClient, UnlockPermit, UnlockPermitError, UnlockPermitSource,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

// ---------------------------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------------------------

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn mono_now_ns() -> u64 {
    let ts = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(ts.tv_sec()).unwrap() * 1_000_000_000 + u64::try_from(ts.tv_nsec()).unwrap()
}

/// What the fake daemon does with one request kind.
#[derive(Clone, Copy, Debug)]
enum Reply {
    Fresh(Verdict, ReasonClass),
    /// Read the request, then close without a byte (an older daemon on an unknown kind).
    Close,
    /// A frame that is not a response.
    Garbage,
}

/// A fake daemon answering `RemoteUnlockGate` with the first script entry still queued (the
/// last one repeats) and `RemoteUnlockPermit` with `permit`.
struct Fake {
    path: PathBuf,
    requests: Arc<Mutex<Vec<Request>>>,
    gate: Arc<Mutex<Vec<Reply>>>,
    _dir: tempfile::TempDir,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn fake(gate: &[Reply], permit: Reply) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let script = Arc::new(Mutex::new(gate.to_vec()));
    let seen = Arc::clone(&requests);
    let queue = Arc::clone(&script);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let seen = Arc::clone(&seen);
            let queue = Arc::clone(&queue);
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
                let reply = match req.kind {
                    RequestKind::RemoteUnlockGate => {
                        let mut queue = queue.lock().unwrap();
                        if queue.len() > 1 {
                            queue.remove(0)
                        } else {
                            queue[0]
                        }
                    }
                    RequestKind::RemoteUnlockPermit => permit,
                    other => panic!("unexpected kind {other:?}"),
                };
                let now = mono_now_ns();
                let bytes = match reply {
                    Reply::Fresh(verdict, reason) => encode(&Response {
                        version: CURRENT_VERSION,
                        request_id: req.request_id,
                        verdict,
                        reason_class: reason,
                        issued_monotonic_ns: now,
                        expires_monotonic_ns: now + 2_000_000_000,
                    })
                    .unwrap(),
                    Reply::Close => Vec::new(),
                    Reply::Garbage => vec![0, 0, 0, 3, 1, 2, 3],
                };
                if !bytes.is_empty() {
                    stream.write_all(&bytes).await.unwrap();
                    stream.flush().await.unwrap();
                }
            });
        }
    });
    Fake {
        path,
        requests,
        gate: script,
        _dir: dir,
        task,
    }
}

impl Fake {
    fn client(&self) -> DaemonUnlockPermitClient {
        DaemonUnlockPermitClient::new(self.path.clone(), own_uid())
            .with_expected_daemon_uid(own_uid())
            .with_tap_gate()
    }

    fn kinds(&self) -> Vec<RequestKind> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.kind)
            .collect()
    }
}

const ALLOW: Reply = Reply::Fresh(Verdict::Allow, ReasonClass::PolicyRefused);
const KEY: Reply = Reply::Fresh(Verdict::Deny, ReasonClass::PolicyRefused);
const LIMITED: Reply = Reply::Fresh(Verdict::Deny, ReasonClass::RateLimited);
const LOCKED: Reply = Reply::Fresh(Verdict::Unavailable, ReasonClass::RateLimited);

/// PTS8: one `RemoteUnlockGate` request for the own uid, and the four answers.
#[tokio::test]
async fn test_pts8_gate_answers() {
    for (reply, expected) in [
        (ALLOW, UnlockPermit::Permitted),
        (KEY, UnlockPermit::KeyRequired),
        (LIMITED, UnlockPermit::RateLimited),
        (LOCKED, UnlockPermit::LockedOut),
    ] {
        let daemon = fake(&[reply], Reply::Garbage);
        assert_eq!(daemon.client().check().await, Ok(expected), "{reply:?}");
        let requests = daemon.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, RequestKind::RemoteUnlockGate);
        assert_eq!(requests[0].uid_hint, own_uid());
    }
}

/// PTS8: every other answer fails closed, without a fallback.
#[tokio::test]
async fn test_pts8_other_answers_fail_closed() {
    for reply in [
        Reply::Fresh(Verdict::Unavailable, ReasonClass::InternalError),
        Reply::Fresh(Verdict::ProtocolError, ReasonClass::RateLimited),
        Reply::Fresh(Verdict::ProtocolError, ReasonClass::UidMismatch),
        Reply::Fresh(Verdict::Allow, ReasonClass::RateLimited),
        Reply::Fresh(Verdict::Deny, ReasonClass::ScoreBelowThreshold),
        Reply::Garbage,
    ] {
        let daemon = fake(&[reply], ALLOW);
        assert_eq!(
            daemon.client().check().await,
            Err(UnlockPermitError::Protocol),
            "{reply:?}"
        );
        assert_eq!(daemon.kinds(), vec![RequestKind::RemoteUnlockGate]);
    }
}

/// PTS9: an older daemon closes the connection on the unknown kind: the client asks once with
/// `RemoteUnlockPermit`, on every check, and maps it like the gate (a daemon that knows the new
/// kind applies the shared limit to the permit kind too).
#[tokio::test]
async fn test_pts9_older_daemon_falls_back_to_the_permit() {
    for (permit, expected) in [
        (ALLOW, Ok(UnlockPermit::Permitted)),
        (KEY, Ok(UnlockPermit::KeyRequired)),
        (LIMITED, Ok(UnlockPermit::RateLimited)),
        (LOCKED, Ok(UnlockPermit::LockedOut)),
        (Reply::Garbage, Err(UnlockPermitError::Protocol)),
        (Reply::Close, Err(UnlockPermitError::Io)),
    ] {
        let daemon = fake(&[Reply::Close], permit);
        let client = daemon.client();
        assert_eq!(client.check().await, expected, "{permit:?}");
        assert_eq!(client.check().await, expected, "{permit:?}");
        assert_eq!(
            daemon.kinds(),
            vec![
                RequestKind::RemoteUnlockGate,
                RequestKind::RemoteUnlockPermit,
                RequestKind::RemoteUnlockGate,
                RequestKind::RemoteUnlockPermit,
            ]
        );
    }
}

/// PTS9: a served answer, then a closed connection (a daemon at its connection cap closes
/// unanswered too): the fallback asks the permit kind, which carries the same limit; a locked
/// out answer stays locked out.
#[tokio::test]
async fn test_pts9_closed_after_a_served_answer_keeps_the_limit() {
    let daemon = fake(&[ALLOW, Reply::Close], LOCKED);
    let client = daemon.client();
    assert_eq!(client.check().await, Ok(UnlockPermit::Permitted));
    assert_eq!(client.check().await, Ok(UnlockPermit::LockedOut));
    assert_eq!(
        daemon.kinds(),
        vec![
            RequestKind::RemoteUnlockGate,
            RequestKind::RemoteUnlockGate,
            RequestKind::RemoteUnlockPermit,
        ]
    );
    assert_eq!(daemon.gate.lock().unwrap().len(), 1);
}

/// PTS9: no daemon at all is an I/O failure, never a permit; the default client (without
/// `with_tap_gate`) still asks with `RemoteUnlockPermit` only.
#[tokio::test]
async fn test_pts9_missing_daemon_and_default_client() {
    let missing =
        DaemonUnlockPermitClient::new(PathBuf::from("/nonexistent/daemon.sock"), own_uid())
            .with_tap_gate();
    assert_eq!(missing.check().await, Err(UnlockPermitError::Io));

    let daemon = fake(&[LOCKED], ALLOW);
    let plain = DaemonUnlockPermitClient::new(daemon.path.clone(), own_uid())
        .with_expected_daemon_uid(own_uid());
    assert_eq!(plain.check().await, Ok(UnlockPermit::Permitted));
    assert_eq!(daemon.kinds(), vec![RequestKind::RemoteUnlockPermit]);
}

// ---------------------------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------------------------

struct ScriptedPermit {
    calls: AtomicUsize,
    answer: Mutex<Result<UnlockPermit, UnlockPermitError>>,
}

impl UnlockPermitSource for ScriptedPermit {
    fn check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<UnlockPermit, UnlockPermitError>> + Send + '_>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let answer = *self.answer.lock().unwrap();
        Box::pin(async move { answer })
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

async fn unlock_with(h: &Harness, via: &Via) -> HttpResponse {
    let options = h.unlock_options(via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    h.post_unlock(via, Some(&body)).await
}

/// PTS10: the shared interval and the tap lockout answer `429 rate_limited`, never reach
/// logind, never consume the companion's own interval and never count a failure against the
/// caller: after more refusals than the per-caller lockout allows, the next permitted unlock
/// goes through at once.
#[tokio::test(start_paused = true)]
async fn test_pts10_refusals_answer_rate_limited() {
    for refusal in [UnlockPermit::RateLimited, UnlockPermit::LockedOut] {
        let permit = Arc::new(ScriptedPermit {
            calls: AtomicUsize::new(0),
            answer: Mutex::new(Ok(refusal)),
        });
        let h = Harness::start_with(Options {
            unlock_permit: Some(permit.clone()),
            ..Options::passkeys()
        })
        .await;
        h.source.set_locked();
        for round in 1..=7 {
            assert_result(&unlock_with(&h, &Via::Tailnet).await, 429, "rate_limited");
            assert_eq!(permit.calls.load(Ordering::SeqCst), round, "{refusal:?}");
        }
        assert!(h.source.unlock_ids().is_empty(), "no UnlockSession");

        *permit.answer.lock().unwrap() = Ok(UnlockPermit::Permitted);
        assert_result(
            &unlock_with(&h, &Via::Tailnet).await,
            202,
            "unlock_requested",
        );
        assert_eq!(h.source.unlock_ids().len(), 1, "{refusal:?}");
    }
}
