//! LMV8 (GitHub #908, owner decision 3 of 2026-12-23; spec `AI/architect_spec_lost_mode_v2.md`
//! section 4): while lost mode is armed the daemon refuses the remote unlock permit with
//! `Unavailable`/`PolicyRefused`; the companion answers it with the existing `403
//! unlock_disabled` (the kill-switch class and wording, no new reason), never reaches logind,
//! and records neither its unlock interval nor a caller failure.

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
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use harness::*;
use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::types::{ReasonClass, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_remote::unlock_permit::{
    DaemonUnlockPermitClient, UnlockPermit, UnlockPermitError, UnlockPermitSource,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn mono_now_ns() -> u64 {
    let ts = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(ts.tv_sec()).unwrap() * 1_000_000_000 + u64::try_from(ts.tv_nsec()).unwrap()
}

/// A fake daemon answering every request with a fresh, bound `(verdict, reason)`.
async fn fake_daemon(
    verdict: Verdict,
    reason: ReasonClass,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    Arc<Mutex<Vec<RequestKind>>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let kinds = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&kinds);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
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
                seen.lock().unwrap().push(req.kind);
                let now = mono_now_ns();
                let bytes = encode(&Response {
                    version: CURRENT_VERSION,
                    request_id: req.request_id,
                    verdict,
                    reason_class: reason,
                    issued_monotonic_ns: now,
                    expires_monotonic_ns: now + 2_000_000_000,
                })
                .unwrap();
                stream.write_all(&bytes).await.unwrap();
                stream.flush().await.unwrap();
            });
        }
    });
    (dir, path, kinds)
}

/// LMV8: the client maps exactly `Unavailable`/`PolicyRefused` to `UnlockPermit::LostMode`; the
/// existing answers keep their meaning.
#[tokio::test]
async fn test_lmv8_client_maps_the_lost_mode_refusal() {
    for (verdict, reason, expected) in [
        (
            Verdict::Unavailable,
            ReasonClass::PolicyRefused,
            Ok(UnlockPermit::LostMode),
        ),
        (
            Verdict::Allow,
            ReasonClass::PolicyRefused,
            Ok(UnlockPermit::Permitted),
        ),
        (
            Verdict::Deny,
            ReasonClass::PolicyRefused,
            Ok(UnlockPermit::KeyRequired),
        ),
        (
            Verdict::Unavailable,
            ReasonClass::InternalError,
            Err(UnlockPermitError::Protocol),
        ),
    ] {
        let (_dir, path, kinds) = fake_daemon(verdict, reason).await;
        let client =
            DaemonUnlockPermitClient::new(path, own_uid()).with_expected_daemon_uid(own_uid());
        assert_eq!(client.check().await, expected, "{verdict:?}/{reason:?}");
        assert_eq!(kinds.lock().unwrap().len(), 1, "one request");
    }
}

/// Scripted daemon answer for the HTTP harness.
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

async fn unlock_with(h: &Harness, via: &Via) -> HttpResponse {
    let options = h.unlock_options(via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    h.post_unlock(via, Some(&body)).await
}

/// LMV8: lost mode refuses the remote unlock on the tailnet and over Funnel with the existing
/// `403 unlock_disabled`, without `UnlockSession`; repeated refusals lock nobody out and do not
/// consume the unlock interval, so once root clears lost mode the next unlock goes through.
#[tokio::test(start_paused = true)]
async fn test_lmv8_lost_mode_refuses_the_remote_unlock_with_the_existing_reason() {
    let permit = Arc::new(ScriptedPermit {
        calls: AtomicUsize::new(0),
        answer: Mutex::new(Ok(UnlockPermit::LostMode)),
    });
    let h = Harness::start_with(Options {
        unlock_permit: Some(permit.clone()),
        ..Options::funnel()
    })
    .await;
    h.source.set_locked();
    for _ in 0..7 {
        let r = unlock_with(&h, &Via::Tailnet).await;
        assert_eq!(
            (r.status, r.result_or_body()),
            (403, "unlock_disabled".to_string())
        );
        r.assert_mandatory_headers();
    }
    let session = h.session("203.0.113.10").await;
    let r = unlock_with(&h, &session).await;
    assert_eq!(
        (r.status, r.result_or_body()),
        (403, "unlock_disabled".to_string())
    );
    assert_eq!(permit.calls.load(Ordering::SeqCst), 8);
    assert!(h.source.unlock_ids().is_empty(), "no UnlockSession");

    *permit.answer.lock().unwrap() = Ok(UnlockPermit::Permitted);
    let r = unlock_with(&h, &Via::Tailnet).await;
    assert_eq!(
        (r.status, r.result_or_body()),
        (202, "unlock_requested".to_string())
    );
    assert_eq!(h.source.unlock_ids().len(), 1);
}
