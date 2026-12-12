//! HWK29: the security key unlock modes of the dispatcher (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes"). A real `ConnectionDispatcher` with
//! the shared mock face pipeline and the mock key (`MockAuthenticator`, the real authenticator
//! side of PIN/UV auth protocol 2) behind a test opener; the client plays `pam_soos.so` with the
//! pure `soos-ctap-pin` math. `off` answers exactly as without the feature, `key_only` never
//! runs the face, `key_and_face` needs both, `fallback` takes the key only when the camera is
//! unavailable, and a wrong PIN, a blocked key, a replayed or foreign relay message, a missing
//! key or an out-of-sequence frame never authorizes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions"
)]

use crate::common;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{build_pipeline, PipelineOptions, PipelineParts};
use soos_ctap_pin::{relay_pin_hash, relay_pin_uv_auth_param, Pin};
use soos_daemon::config::{AuthConfig, DaemonConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::hwkey_unlock::{KeyOpener, KeyUnlock, RelayKey};
use soos_daemon::pipeline::current_monotonic_nanos;
use soos_hwkey::{
    CredentialId, CredentialRecord, KeyId, KeyMode, KeyPolicy, Label, PublicKey, UserName,
};
use soos_hwkey_adapter::{
    AssertionRequest, Authenticator, AuthenticatorError, AuthenticatorInfo, CredentialStoreFile,
    MockAuthenticator, PinRelay, RawAssertion,
};
use soos_protocol::codec::{decode, encode};
use soos_protocol::key_relay::{
    decode_daemon_reply, sec1_point, split_sec1_point, DaemonReply, KeyPinHash, KeyPinParam,
};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};

const PIN: &str = "4682";
const CREDENTIAL: &[u8] = b"mock-credential-daemon";

fn peer_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn alice_name(_uid: u32) -> Result<Option<String>, String> {
    Ok(Some("alice".to_owned()))
}

/// The plugged mock key, shared across opens (its PIN retries and counter persist).
#[derive(Clone)]
struct SharedKey(Arc<Mutex<MockAuthenticator>>);

impl Authenticator for SharedKey {
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError> {
        self.0.lock().unwrap().get_assertion(request, deadline)
    }
}

impl PinRelay for SharedKey {
    fn relay_info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        self.0.lock().unwrap().relay_info(deadline)
    }

    fn key_agreement(&mut self, deadline: Instant) -> Result<[u8; 65], AuthenticatorError> {
        self.0.lock().unwrap().key_agreement(deadline)
    }

    fn relay_pin_token(
        &mut self,
        info: &AuthenticatorInfo,
        platform: &[u8; 65],
        pin_hash_enc: &[u8; 32],
        deadline: Instant,
    ) -> Result<[u8; 48], AuthenticatorError> {
        self.0
            .lock()
            .unwrap()
            .relay_pin_token(info, platform, pin_hash_enc, deadline)
    }
}

/// Opens the shared key when it holds a credential of the allow list (or nothing).
struct TestOpener {
    key: Option<SharedKey>,
    opens: Arc<std::sync::atomic::AtomicUsize>,
}

impl KeyOpener for TestOpener {
    fn open_holding(
        &self,
        allow_list: &[&[u8]],
        deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let mut key = self.key.clone().ok_or(AuthenticatorError::NoCredentials)?;
        soos_hwkey_adapter::holds_credential(&mut key, allow_list, deadline)?;
        Ok(Box::new(key))
    }
}

struct Harness {
    parts: PipelineParts,
    sock: PathBuf,
    key: SharedKey,
    opens: Arc<std::sync::atomic::AtomicUsize>,
    _dir: tempfile::TempDir,
}

fn enrolled_store(dir: &Path, key: &MockAuthenticator, user: &str) -> CredentialStoreFile {
    let store = CredentialStoreFile::new(dir.join("hwkey"));
    store
        .update(|s| {
            s.enroll(CredentialRecord::fido2(
                KeyId::from_bytes([0x51; 16]).unwrap(),
                UserName::parse(user).unwrap(),
                Label::parse("yubikey").unwrap(),
                CredentialId::new(CREDENTIAL).unwrap(),
                PublicKey::from_sec1(&key.public_key()).unwrap(),
                0,
            ))
        })
        .unwrap();
    store
}

/// A dispatcher with the mock face pipeline (the peer's face enrolled) and, unless `mode` is
/// `None`, the key unlock in that mode; the key is enrolled for `enrolled_user`.
async fn harness(mode: Option<KeyMode>, enrolled_user: &str, plugged: bool) -> Harness {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(peer_uid(), common::Enrollment::LiveIdentity)];
    let parts = build_pipeline(options).await;
    let dir = tempfile::tempdir().unwrap();
    let mock = MockAuthenticator::new(0x2d, CREDENTIAL, PIN);
    let store = enrolled_store(dir.path(), &mock, enrolled_user);
    let key = SharedKey(Arc::new(Mutex::new(mock)));
    let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        Arc::new(HealthState::new()),
        parts.components.clone(),
    )
    .with_auth_config(AuthConfig {
        elevation: ElevationPolicy::Allow,
    })
    .with_account_name_fn(alice_name);
    if let Some(mode) = mode {
        let unlock = KeyUnlock::new(
            KeyPolicy::new(mode, false, false).unwrap(),
            store,
            Arc::new(TestOpener {
                key: plugged.then(|| key.clone()),
                opens: Arc::clone(&opens),
            }),
        )
        .with_pin_entry_timeout(Duration::from_secs(2));
        dispatcher = dispatcher.with_hwkey_unlock(Arc::new(unlock));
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
    Harness {
        parts,
        sock,
        key,
        opens,
        _dir: dir,
    }
}

/// How the client (playing `pam_soos.so`) behaves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    /// Types this PIN and answers faithfully.
    Pin(&'static str),
    /// Answers the token with a `pinUvAuthParam` computed for another `clientDataHash`.
    ReplayedParam,
    /// Sends its PIN hash under another request id.
    ForeignHash,
    /// Sends garbage instead of the PIN hash.
    Garbage,
    /// Never answers the challenge.
    Silent,
}

/// What the exchange looked like.
#[derive(Debug)]
struct Exchange {
    challenged: bool,
    final_response: Option<Response>,
}

async fn read_frame(stream: &mut UnixStream) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut body).await.ok()?;
    Some(body)
}

fn request(request_id: [u8; 32], deadline: u64) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id,
        uid_hint: peer_uid(),
        service: "swaylock".into(),
        deadline_monotonic_ns: deadline,
    }
}

async fn exchange(sock: &Path, client: Client, nonce: u8) -> Exchange {
    exchange_with_deadline(sock, client, nonce, u64::MAX).await
}

async fn exchange_with_deadline(sock: &Path, client: Client, nonce: u8, deadline: u64) -> Exchange {
    let request_id = [nonce; 32];
    let mut stream = UnixStream::connect(sock).await.unwrap();
    stream
        .write_all(&encode(&request(request_id, deadline)).unwrap())
        .await
        .unwrap();
    let mut challenged = false;
    let Some(first) = read_frame(&mut stream).await else {
        return Exchange {
            challenged,
            final_response: None,
        };
    };
    let challenge = match decode_daemon_reply(&first).unwrap() {
        DaemonReply::Response(response) => {
            return Exchange {
                challenged,
                final_response: Some(response),
            }
        }
        DaemonReply::KeyPinChallenge(challenge) => challenge,
        DaemonReply::KeyPinToken(_) => panic!("token before the PIN hash"),
    };
    challenged = true;
    assert!(challenge.continues(&request_id));
    let point = sec1_point(&challenge.key_agreement_x, &challenge.key_agreement_y);
    let pin = match client {
        Client::Pin(pin) => pin,
        _ => PIN,
    };
    let pin = Pin::from_bytes(pin.as_bytes()).unwrap();
    let (platform, shared, pin_hash_enc) =
        relay_pin_hash(&[0x61; 32], &[0x17; 16], &point, &pin).unwrap();
    let (platform_x, platform_y) = split_sec1_point(&platform).unwrap();
    let mut hash_id = request_id;
    if client == Client::ForeignHash {
        hash_id[3] ^= 0x40;
    }
    let hash = KeyPinHash {
        version: CURRENT_VERSION,
        request_id: hash_id,
        platform_x,
        platform_y,
        pin_hash_enc,
    };
    match client {
        Client::Silent => {}
        Client::Garbage => {
            stream.write_all(&[0, 0, 0, 3, 1, 2, 0xA2]).await.unwrap();
        }
        _ => stream.write_all(&hash.encode().unwrap()).await.unwrap(),
    }
    let second = read_frame(&mut stream).await;
    let Some(second) = second else {
        return Exchange {
            challenged,
            final_response: None,
        };
    };
    let token = match decode_daemon_reply(&second).unwrap() {
        DaemonReply::Response(response) => {
            return Exchange {
                challenged,
                final_response: Some(response),
            }
        }
        DaemonReply::KeyPinToken(token) => token,
        DaemonReply::KeyPinChallenge(_) => panic!("second challenge"),
    };
    assert!(token.continues(&request_id));
    let mut sealed = [0u8; 48];
    sealed[..16].copy_from_slice(&token.token_iv);
    sealed[16..].copy_from_slice(&token.token_ciphertext);
    let mut cdh = token.client_data_hash;
    if client == Client::ReplayedParam {
        cdh[0] ^= 0xff;
    }
    let param = relay_pin_uv_auth_param(&shared, &sealed, &cdh).unwrap();
    let message = KeyPinParam {
        version: CURRENT_VERSION,
        request_id,
        pin_uv_auth_param: *param,
    };
    stream.write_all(&message.encode().unwrap()).await.unwrap();
    let last = read_frame(&mut stream).await.unwrap();
    let mut framed = (last.len() as u32).to_be_bytes().to_vec();
    framed.extend_from_slice(&last);
    let response: Response = decode(&framed).unwrap();
    assert_eq!(response.request_id, request_id);
    Exchange {
        challenged,
        final_response: Some(response),
    }
}

fn verdict(exchange: &Exchange) -> (Verdict, ReasonClass) {
    let response = exchange.final_response.as_ref().expect("a final answer");
    (response.verdict, response.reason_class)
}

#[test]
fn test_hwk29_mode_is_off_by_default_and_parsed_strictly() {
    assert_eq!(DaemonConfig::default().hwkey.mode, KeyMode::Off);
    for (text, mode) in [
        ("off", KeyMode::Off),
        ("key_only", KeyMode::KeyOnly),
        ("key_and_face", KeyMode::KeyAndFace),
        ("fallback", KeyMode::Fallback),
    ] {
        let config = DaemonConfig::from_toml_str(&format!("[hwkey]\nmode = \"{text}\"\n")).unwrap();
        assert_eq!(config.hwkey.mode, mode);
    }
    for bad in ["\"on\"", "\"KEY_ONLY\"", "\"\"", "true", "1"] {
        assert!(
            DaemonConfig::from_toml_str(&format!("[hwkey]\nmode = {bad}\n")).is_err(),
            "{bad}"
        );
    }
}

/// Off (no key unlock, or a policy whose mode is `off`) answers exactly as before: the face
/// runs, the answer is a plain untagged `Response`, no key is ever opened.
#[tokio::test]
async fn test_hwk29_off_is_identical_to_today() {
    for mode in [None, Some(KeyMode::Off)] {
        let h = harness(mode, "alice", true).await;
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x01).await;
        assert!(!ex.challenged);
        assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
        assert!(h.parts.camera.captures() > 0, "the face ran");
        h.parts.other_identity.store(true, Ordering::SeqCst);
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x02).await;
        assert!(!ex.challenged);
        assert_ne!(verdict(&ex).0, Verdict::Allow);
        assert_eq!(h.opens.load(Ordering::SeqCst), 0, "no key opened");
    }
}

#[tokio::test]
async fn test_hwk29_key_only_unlocks_without_the_face() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x11).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(h.parts.camera.wakes(), 0, "the camera is never used");
    assert_eq!(h.parts.camera.captures(), 0);
}

#[tokio::test]
async fn test_hwk29_wrong_pin_and_blocked_key_never_unlock() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    let retries = h.key.0.lock().unwrap().pin_retries();
    let ex = exchange(&h.sock, Client::Pin("0000"), 0x21).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    assert_eq!(h.key.0.lock().unwrap().pin_retries(), retries - 1);
    for nonce in 0x22..0x22 + retries - 1 {
        let ex = exchange(&h.sock, Client::Pin("0000"), nonce).await;
        assert_ne!(verdict(&ex).0, Verdict::Allow);
    }
    assert_eq!(h.key.0.lock().unwrap().pin_retries(), 0);
    // Blocked: even the right PIN never unlocks.
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x40).await;
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
}

#[tokio::test]
async fn test_hwk29_replayed_or_foreign_relay_messages_never_unlock() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    // A pinUvAuthParam for another clientDataHash: the key refuses it.
    let ex = exchange(&h.sock, Client::ReplayedParam, 0x31).await;
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    // A PIN hash for another request.
    let ex = exchange(&h.sock, Client::ForeignHash, 0x32).await;
    assert_eq!(
        verdict(&ex),
        (Verdict::ProtocolError, ReasonClass::MalformedRequest)
    );
    // A malformed relay message.
    let ex = exchange(&h.sock, Client::Garbage, 0x33).await;
    assert_eq!(
        verdict(&ex),
        (Verdict::ProtocolError, ReasonClass::MalformedRequest)
    );
    // The PIN never typed: the connection closes without an answer.
    let ex = exchange(&h.sock, Client::Silent, 0x34).await;
    assert!(ex.challenged);
    assert!(ex.final_response.is_none());
    // The right PIN still unlocks afterwards (no state leaked between attempts).
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x35).await;
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
}

/// A relay message as the first frame of a connection is refused without an answer.
#[tokio::test]
async fn test_hwk29_relay_message_out_of_sequence_is_refused() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    let hash = KeyPinHash {
        version: CURRENT_VERSION,
        request_id: [9; 32],
        platform_x: [1; 32],
        platform_y: [2; 32],
        pin_hash_enc: [3; 32],
    };
    stream.write_all(&hash.encode().unwrap()).await.unwrap();
    assert!(read_frame(&mut stream).await.is_none());
    assert_eq!(h.opens.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn test_hwk29_no_key_for_the_account_never_unlocks() {
    // The key holds another account's credential.
    let h = harness(Some(KeyMode::KeyOnly), "bob", true).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x51).await;
    assert!(!ex.challenged, "no PIN is asked without an enrolled key");
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    // No key plugged.
    let h = harness(Some(KeyMode::KeyOnly), "alice", false).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x52).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
}

/// `key_only` keeps every gate: an expired request deadline is answered before any key.
#[tokio::test]
async fn test_hwk29_key_only_keeps_the_gates() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    let ex = exchange_with_deadline(&h.sock, Client::Pin(PIN), 0x58, 1).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Unavailable, ReasonClass::Timeout));
    assert_eq!(h.opens.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn test_hwk29_key_and_face_needs_both() {
    let h = harness(Some(KeyMode::KeyAndFace), "alice", true).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x61).await;
    assert!(ex.challenged, "a matched face goes on to the key");
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    // Face matched, wrong PIN: refused.
    let ex = exchange(&h.sock, Client::Pin("0000"), 0x62).await;
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    // Face not matched: refused without asking the PIN.
    h.parts.other_identity.store(true, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x63).await;
    assert!(!ex.challenged);
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    // Face matched, no key plugged: refused.
    let h = harness(Some(KeyMode::KeyAndFace), "alice", false).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x64).await;
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
}

#[tokio::test]
async fn test_hwk29_fallback_only_when_the_camera_is_unavailable() {
    let h = harness(Some(KeyMode::Fallback), "alice", true).await;
    // The camera works and the face matches: the face decides, no PIN.
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x71).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    // The face does not match: refused, never the key.
    h.parts.other_identity.store(true, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x72).await;
    assert!(!ex.challenged, "never the key after a face mismatch");
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    // The camera is unavailable: the key unlocks.
    h.parts.camera.never_ready.store(true, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x73).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    // The camera is unavailable and the PIN is wrong: refused.
    let ex = exchange(&h.sock, Client::Pin("0000"), 0x74).await;
    assert_ne!(verdict(&ex).0, Verdict::Allow);
}
