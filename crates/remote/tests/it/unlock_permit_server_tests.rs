//! End-to-end contract tests of the daemon's remote unlock permit in `soos-remote` (GitHub #817,
//! owner decision of 2026-12-19: in `key_only` and `key_and_face` the companion's remote unlock
//! is refused too; matrix HWK44).
//!
//! Same deterministic harness as `auth_server_tests.rs`; the daemon is replaced by a scripted
//! [`UnlockPermitSource`]. The permit is asked after the passkey assertion, the session checks
//! and the kill switch, right before `UnlockSession`: "the key is required" answers `403
//! key_required`, any failure to get an answer `503 unavailable`, and neither reaches logind or
//! consumes the unlock interval.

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
use soos_remote::unlock_permit::{UnlockPermit, UnlockPermitError, UnlockPermitSource};
use soos_remote::MIN_UNLOCK_INTERVAL_MS;

const IP_A: &str = "203.0.113.10";

/// Scripted daemon: counts the permit requests and answers a programmable result.
struct ScriptedPermit {
    calls: AtomicUsize,
    answer: Mutex<Result<UnlockPermit, UnlockPermitError>>,
}

impl ScriptedPermit {
    fn answering(answer: Result<UnlockPermit, UnlockPermitError>) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            answer: Mutex::new(answer),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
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

async fn harness_with(
    options: Options,
    answer: Result<UnlockPermit, UnlockPermitError>,
) -> (Harness, Arc<ScriptedPermit>) {
    let permit = ScriptedPermit::answering(answer);
    let h = Harness::start_with(Options {
        unlock_permit: Some(permit.clone()),
        ..options
    })
    .await;
    (h, permit)
}

/// Unlock options then `POST /api/unlock` with a valid assertion of the owner.
async fn unlock_with(h: &Harness, via: &Via) -> HttpResponse {
    let options = h.unlock_options(via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    h.post_unlock(via, Some(&body)).await
}

/// HWK44: a key mode that requires the key refuses the remote unlock on every path, with a
/// fixed reason and no `UnlockSession`; the refusal does not consume the unlock interval.
#[tokio::test(start_paused = true)]
async fn test_hwk44_key_required_refuses_the_remote_unlock() {
    let (h, permit) = harness_with(Options::funnel(), Ok(UnlockPermit::KeyRequired)).await;
    h.source.set_locked();
    assert_result(&unlock_with(&h, &Via::Tailnet).await, 403, "key_required");
    assert_eq!(permit.calls(), 1);
    assert!(h.source.unlock_ids().is_empty(), "no UnlockSession");
    let session = h.session(IP_A).await;
    assert_result(&unlock_with(&h, &session).await, 403, "key_required");
    assert_eq!(permit.calls(), 2);
    assert!(h.source.unlock_ids().is_empty(), "no UnlockSession");

    // The owner switches the mode back to `off`: the next unlock goes through at once.
    *permit.answer.lock().unwrap() = Ok(UnlockPermit::Permitted);
    assert_result(
        &unlock_with(&h, &Via::Tailnet).await,
        202,
        "unlock_requested",
    );
    assert_eq!(h.source.unlock_ids().len(), 1);
}

/// HWK44: without an answer from the daemon (down, an older daemon, a protocol error) the
/// remote unlock fails closed as `503 unavailable` and never reaches logind.
#[tokio::test(start_paused = true)]
async fn test_hwk44_no_permit_answer_fails_closed() {
    for error in [UnlockPermitError::Io, UnlockPermitError::Protocol] {
        let (h, permit) = harness_with(Options::passkeys(), Err(error)).await;
        h.source.set_locked();
        assert_result(&unlock_with(&h, &Via::Tailnet).await, 503, "unavailable");
        assert_eq!(permit.calls(), 1);
        assert!(h.source.unlock_ids().is_empty(), "no UnlockSession");
    }
}

/// HWK44: `off` and `fallback` (the daemon permits) unlock exactly as before.
#[tokio::test(start_paused = true)]
async fn test_hwk44_a_permit_unlocks_as_before() {
    let (h, permit) = harness_with(Options::passkeys(), Ok(UnlockPermit::Permitted)).await;
    h.source.set_locked();
    assert_result(
        &unlock_with(&h, &Via::Tailnet).await,
        202,
        "unlock_requested",
    );
    assert_eq!(permit.calls(), 1);
    assert_eq!(h.source.unlock_ids().len(), 1);
}

/// HWK44: the permit is asked only for an authenticated request that would otherwise reach
/// `UnlockSession`: never without a valid assertion, without a locked session, or with the
/// unlock disabled.
#[tokio::test(start_paused = true)]
async fn test_hwk44_permit_is_asked_last() {
    let (h, permit) = harness_with(Options::passkeys(), Ok(UnlockPermit::KeyRequired)).await;
    h.source.set_locked();
    assert_result(
        &h.post_unlock(&Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    h.source.set_unlocked();
    assert_result(
        &unlock_with(&h, &Via::Tailnet).await,
        409,
        "already_unlocked",
    );
    h.source.set_no_session();
    h.advance_ms(MIN_UNLOCK_INTERVAL_MS + 1).await;
    assert_result(&unlock_with(&h, &Via::Tailnet).await, 409, "no_session");
    assert_eq!(permit.calls(), 0, "no permit request before the last step");

    let (off, off_permit) = harness_with(
        Options {
            allow_unlock: false,
            ..Options::passkeys()
        },
        Ok(UnlockPermit::KeyRequired),
    )
    .await;
    off.source.set_locked();
    assert_result(
        &unlock_with(&off, &Via::Tailnet).await,
        403,
        "unlock_disabled",
    );
    assert_eq!(off_permit.calls(), 0);
}
