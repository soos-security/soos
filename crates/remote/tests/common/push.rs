//! Web Push fixtures of the push contract tests (ADR 2026-10-06 "Web Push Notifications for
//! Failed-Password Alerts Through a Separate Sender Unit", architect spec
//! `AI/architect_spec_remote_web_push.md` §12.5).
//!
//! - [`UaFixture`] (from `soos_web_crypto::soft_authenticator`): a subscription key pair held by the test (the phone's side): P-256
//!   private key + 16-byte auth secret, rendered as the browser's `toJSON` strings.
//! - [`decrypt_aes128gcm`]: RFC 8291 / RFC 8188 receiver side (test-only), so a test reads
//!   the exact plaintext the service encrypted.
//! - [`verify_vapid`]: splits `vapid t=<jwt>, k=<key>`, checks the ES256 raw signature and
//!   returns the decoded header and claims.
//! - [`FakeTransport`]: a `PushTransport` recording every `DeliveryRequest` (with the virtual
//!   time of the call) and answering scripted replies or errors, or holding forever.
//! - Endpoint and subscription body builders.
//!
//! Nothing here opens a network socket or contacts a push service.
//!
//! Include with `#[path = "common/push.rs"] mod push;` (needs `passkey.rs` for `sha256`,
//! `b64url`, `b64url_decode`).

#![allow(
    dead_code,
    unused_imports,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::collections::VecDeque;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::time::Instant;

use soos_push_protocol::{DeliveryReply, DeliveryRequest, Outcome};
use soos_remote::push::{PushStore, PushTransport, TransportError};

use super::passkey::{b64url, b64url_decode, own_uid, sha256};

// ---------------------------------------------------------------------------------------
// Endpoints
// ---------------------------------------------------------------------------------------

/// An Apple endpoint with a distinct token per `n`.
pub fn apple_endpoint(n: u32) -> String {
    format!("https://web.push.apple.com/QGuQyavXutnMH8l2ce1fmbpFBjgLv9SQK3-ASsYlvuDH_tok{n}")
}

/// A Mozilla endpoint with a distinct token per `n`.
pub fn mozilla_endpoint(n: u32) -> String {
    format!("https://updates.push.services.mozilla.com/wpush/v2/gAAAAABl3n0yK1b2Qz8sP-tok{n}")
}

/// An FCM endpoint with a distinct token per `n`.
pub fn fcm_endpoint(n: u32) -> String {
    format!("https://fcm.googleapis.com/fcm/send/dpH5lCsTSSM:APA91bHqjZxM0VImWW-tok{n}")
}

/// The path part of an endpoint (the capability token: a log or response needle).
pub fn endpoint_token(endpoint: &str) -> String {
    let rest = endpoint.strip_prefix("https://").unwrap();
    let slash = rest.find('/').unwrap();
    rest[slash + 1..].to_string()
}

// ---------------------------------------------------------------------------------------
// The phone's subscription keys, the RFC 8291 receiver and the VAPID check live in
// `soos_web_crypto::soft_authenticator` (owner answer Q5 of GitHub #671); re-exported here.
// ---------------------------------------------------------------------------------------

pub use soos_web_crypto::soft_authenticator::{
    decrypt_aes128gcm, decrypt_json, hmac_sha256, ua_keys, verify_vapid, UaFixture, Vapid,
};

/// `PushSubscription.toJSON()` as Safari sends it.
pub fn subscribe_body(endpoint: &str, ua: &UaFixture) -> String {
    format!(
        "{{\"endpoint\":\"{endpoint}\",\"expirationTime\":null,\"keys\":{{\"p256dh\":\"{}\",\"auth\":\"{}\"}}}}",
        ua.p256dh_b64(),
        ua.auth_b64()
    )
}

/// `{"endpoint":"…"}` of the unsubscribe route.
pub fn unsubscribe_body(endpoint: &str) -> String {
    format!("{{\"endpoint\":\"{endpoint}\"}}")
}

// ---------------------------------------------------------------------------------------
// Fake transport
// ---------------------------------------------------------------------------------------

/// What one call answers.
#[derive(Clone, Copy, Debug)]
pub enum Scripted {
    Reply(DeliveryReply),
    Fail(TransportError),
    /// Never completes.
    Hold,
}

pub const DELIVERED: DeliveryReply = DeliveryReply {
    outcome: Outcome::Delivered,
    status: Some(201),
    retry_after_s: None,
};

pub const fn reply(outcome: Outcome, status: Option<u16>, retry_after_s: Option<u32>) -> Scripted {
    Scripted::Reply(DeliveryReply {
        outcome,
        status,
        retry_after_s,
    })
}

/// One recorded call: virtual ms since the transport was made, the request, and the
/// scripted answer it was given.
#[derive(Clone)]
pub struct Call {
    pub at_ms: u64,
    pub request: DeliveryRequest,
    pub answer: Scripted,
}

impl Call {
    pub fn endpoint(&self) -> &str {
        self.request.endpoint.as_str()
    }

    pub fn topic(&self) -> Option<&str> {
        self.request.topic.as_deref()
    }

    /// Whether this call was answered `Gone` (the service then removes the subscription
    /// from the store on the blocking pool before its next delivery).
    pub fn answered_gone(&self) -> bool {
        matches!(
            self.answer,
            Scripted::Reply(DeliveryReply {
                outcome: Outcome::Gone,
                ..
            })
        )
    }
}

pub struct FakeInner {
    pub start: Instant,
    pub calls: Mutex<Vec<Call>>,
    /// Answers handed out before `default` (front first, one per call).
    pub queue: Mutex<VecDeque<Scripted>>,
    pub default: Mutex<Scripted>,
    /// The push store of the service this transport serves (`bind_store`): its VAPID key
    /// derives the opaque wire `Topic` of each message kind (GitHub #602).
    pub store: Mutex<Option<PathBuf>>,
}

/// A `PushTransport` driven by the test.
#[derive(Clone)]
pub struct FakeTransport(pub Arc<FakeInner>);

impl FakeTransport {
    /// Every call answers `Delivered` (201) unless scripted.
    pub fn new() -> Self {
        Self(Arc::new(FakeInner {
            start: Instant::now(),
            calls: Mutex::new(Vec::new()),
            queue: Mutex::new(VecDeque::new()),
            default: Mutex::new(Scripted::Reply(DELIVERED)),
            store: Mutex::new(None),
        }))
    }

    pub fn set_default(&self, answer: Scripted) {
        *self.0.default.lock().unwrap() = answer;
    }

    pub fn queue(&self, answers: &[Scripted]) {
        self.0.queue.lock().unwrap().extend(answers.iter().copied());
    }

    pub fn calls(&self) -> Vec<Call> {
        self.0.calls.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.0.calls.lock().unwrap().len()
    }

    /// The index and endpoint of the latest call answered `Gone`, if any.
    pub fn last_gone(&self) -> Option<(usize, String)> {
        let calls = self.0.calls.lock().unwrap();
        calls
            .iter()
            .enumerate()
            .rev()
            .find(|(_, call)| call.answered_gone())
            .map(|(index, call)| (index, call.endpoint().to_string()))
    }

    /// Records the push store of the service this transport is handed to (harness setup).
    pub fn bind_store(&self, store: &Path) {
        *self.0.store.lock().unwrap() = Some(store.to_path_buf());
    }

    /// The wire `Topic` of the message kind `label` (`PUSH_TOPIC`, `PUSH_OFFLINE_TOPIC`, …):
    /// the opaque per-install value derived from the VAPID key of the bound store (GitHub
    /// #602, ADR 2026-12-12 "Opaque Per-Install Web Push Topics").
    pub fn wire_topic(&self, label: &str) -> String {
        self.stored_wire_topic(label)
            .expect("bind_store, and the service created its push store")
    }

    /// [`Self::wire_topic`], or `None` while no store is bound or the store file is absent.
    fn stored_wire_topic(&self, label: &str) -> Option<String> {
        let store = self.0.store.lock().unwrap().clone()?;
        let file = PushStore::new(store, own_uid()).load().unwrap()?;
        Some(file.key.message_topic(label).unwrap())
    }

    /// Calls of the message kind `label`: whose wire topic is [`Self::wire_topic`] of it.
    /// Without a push store there is no VAPID key, so no call at all can have been made.
    pub fn calls_with_topic(&self, label: &str) -> Vec<Call> {
        let calls = self.calls();
        let Some(topic) = self.stored_wire_topic(label) else {
            assert!(calls.is_empty(), "calls were made without a push store");
            return Vec::new();
        };
        calls
            .into_iter()
            .filter(|c| c.topic() == Some(topic.as_str()))
            .collect()
    }

    /// Calls to `endpoint`.
    pub fn calls_to(&self, endpoint: &str) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|c| c.endpoint() == endpoint)
            .collect()
    }

    /// The `Arc<dyn PushTransport>` handed to `ServerState::with_push`.
    pub fn transport(&self) -> Arc<dyn PushTransport> {
        Arc::new(self.clone())
    }
}

impl Default for FakeTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl PushTransport for FakeTransport {
    fn deliver(
        &self,
        request: DeliveryRequest,
    ) -> Pin<Box<dyn Future<Output = Result<DeliveryReply, TransportError>> + Send + '_>> {
        let at_ms = self.0.start.elapsed().as_millis() as u64;
        let answer = self
            .0
            .queue
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(*self.0.default.lock().unwrap());
        self.0.calls.lock().unwrap().push(Call {
            at_ms,
            request,
            answer,
        });
        Box::pin(async move {
            match answer {
                Scripted::Reply(reply) => Ok(reply),
                Scripted::Fail(error) => Err(error),
                Scripted::Hold => std::future::pending().await,
            }
        })
    }
}
