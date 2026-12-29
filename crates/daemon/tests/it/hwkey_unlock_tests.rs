//! HWK29: the security key unlock modes of the dispatcher (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes"). A real `ConnectionDispatcher` with
//! the shared mock face pipeline and the mock key (`MockAuthenticator`, the real authenticator
//! side of PIN/UV auth protocol 2) behind a test opener; the client plays `pam_soos.so` with the
//! pure `soos-ctap-pin` math. `off` answers exactly as without the feature, `key_only` never
//! runs the face, `key_and_face` needs both, `fallback` takes the key only when the camera is
//! unavailable, and a wrong PIN, a blocked key, a replayed or foreign relay message, a missing
//! key or an out-of-sequence frame never authorizes.
//!
//! HWS8–HWS9 (GitHub #817 PR 4): the plain stick with the face. A fake by-uuid link, sysfs
//! `dev` file and mountinfo point at a real directory, so the stick's pad is really read,
//! rotated and written.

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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{build_pipeline, PipelineOptions, PipelineParts};
use soos_ctap_pin::{relay_pin_hash, relay_pin_uv_auth_param, Pin};
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::config::{AuthConfig, DaemonConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dead_man::DeadManRule;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::hwkey_unlock::{
    KeyOpener, KeyRelayStart, KeyUnlock, RelayKey, KEY_MIN_PIN_RETRIES,
};
use soos_daemon::lock_state::LockStateBoard;
use soos_daemon::lost_mode::LostMode;
use soos_daemon::pipeline::current_monotonic_nanos;
use soos_daemon::presence::account::PasswordLock;
use soos_daemon::unlock_grants::UnlockGrants;
use soos_hwkey::FaceOutcome;
use soos_hwkey::{
    CredentialId, CredentialRecord, CredentialStore, KeyId, KeyMode, KeyPolicy, Label, PublicKey,
    UserName,
};
use soos_hwkey_adapter::{
    AssertionRequest, Authenticator, AuthenticatorError, AuthenticatorInfo, CredentialStoreFile,
    MockAuthenticator, PinRelay, RawAssertion, StickLocator,
};
use soos_policy::FaceBackoffConfig;
use soos_protocol::codec::{decode, encode};
use soos_protocol::key_relay::{
    decode_daemon_reply, sec1_point, split_sec1_point, DaemonReply, KeyPinHash, KeyPinParam,
};
use soos_protocol::types::{
    LockWidgetState, ReasonClass, Request, RequestKind, Response, UnlockMethod, Verdict,
    CURRENT_VERSION,
};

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

    fn read_pin_retries(&mut self, deadline: Instant) -> Result<u8, AuthenticatorError> {
        self.0.lock().unwrap().read_pin_retries(deadline)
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

/// Opens the shared key when it holds a credential of the user (or nothing).
struct TestOpener {
    key: Option<SharedKey>,
    opens: Arc<std::sync::atomic::AtomicUsize>,
}

impl KeyOpener for TestOpener {
    fn open_holding(
        &self,
        enrolled: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let mut key = self.key.clone().ok_or(AuthenticatorError::NoCredentials)?;
        soos_hwkey_adapter::holds_credential(&mut key, enrolled, user, deadline)?;
        Ok(Box::new(key))
    }
}

struct Harness {
    parts: PipelineParts,
    sock: PathBuf,
    key: SharedKey,
    opens: Arc<std::sync::atomic::AtomicUsize>,
    board: LockStateBoard,
    dead_man: Arc<DeadManRule>,
    dead_man_now: Arc<AtomicU64>,
    backoff: Arc<FaceBackoffStore>,
    store: CredentialStoreFile,
    stick: StickFixture,
    /// The last yes for each account (GitHub #921).
    grants: UnlockGrants,
    _dir: tempfile::TempDir,
}

/// The fake system view of one plain stick of `alice` (`ABCD-1234`), mounted at `mount`.
struct StickFixture {
    root: PathBuf,
    mount: PathBuf,
}

impl StickFixture {
    fn new(root: PathBuf) -> Self {
        use std::os::unix::fs::{symlink, MetadataExt};
        let mount = root.join("media/stick");
        std::fs::create_dir_all(&mount).unwrap();
        std::fs::create_dir_all(root.join("by-uuid")).unwrap();
        symlink("../../fake1", root.join("by-uuid/ABCD-1234")).unwrap();
        let dev = std::fs::metadata(&mount).unwrap().dev();
        let (major, minor) = (nix::sys::stat::major(dev), nix::sys::stat::minor(dev));
        std::fs::create_dir_all(root.join("block/fake1")).unwrap();
        std::fs::write(root.join("block/fake1/dev"), format!("{major}:{minor}\n")).unwrap();
        let fixture = Self { root, mount };
        fixture.plug(true);
        fixture
    }

    /// Mounts (or unmounts) the stick in the fake mount table.
    fn plug(&self, mounted: bool) {
        let dev = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(&self.mount).unwrap().dev()
        };
        let (major, minor) = (nix::sys::stat::major(dev), nix::sys::stat::minor(dev));
        let mut table = "22 1 0:21 / /proc rw shared:5 - proc proc rw\n".to_owned();
        if mounted {
            table.push_str(&format!(
                "36 25 {major}:{minor} / {} rw - vfat /dev/fake1 rw\n",
                self.mount.display()
            ));
        }
        std::fs::write(self.root.join("mountinfo"), table).unwrap();
    }

    fn locator(&self) -> StickLocator {
        StickLocator::new(
            self.root.join("by-uuid"),
            self.root.join("block"),
            self.root.join("mountinfo"),
        )
    }

    fn pad_path(&self) -> PathBuf {
        self.mount.join(soos_hwkey_adapter::stick::PAD_FILE_NAME)
    }

    fn generation(&self) -> u64 {
        soos_hwkey::decode_stick_pad(&std::fs::read(self.pad_path()).unwrap())
            .unwrap()
            .generation()
    }

    /// Enrols the stick for `alice` in `store`.
    fn enroll(&self, store: &CredentialStoreFile) {
        soos_hwkey_adapter::enroll_stick(
            store,
            &self.locator(),
            &soos_hwkey_adapter::StickEnrollRequest {
                user: &UserName::parse("alice").unwrap(),
                label: &Label::parse("usb").unwrap(),
                volume: &soos_hwkey::VolumeId::parse("ABCD-1234").unwrap(),
            },
            KeyId::from_bytes([0x52; 16]).unwrap(),
            soos_hwkey::PadSecret::from_bytes([0x33; 32]).unwrap(),
        )
        .unwrap();
    }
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

fn never_locked(_account: &str) -> PasswordLock {
    PasswordLock::NotLocked
}

fn always_locked(_account: &str) -> PasswordLock {
    PasswordLock::Locked
}

/// The harness knobs; [`harness`] keeps the defaults of the first HWK29 tests.
#[derive(Clone, Copy)]
struct Options {
    mode: Option<KeyMode>,
    enrolled_user: &'static str,
    plugged: bool,
    password_locked: bool,
    max_attempts: u32,
    /// `[hwkey] plain_stick` (with `key_and_face`).
    plain_stick: bool,
    /// A plain stick of `alice` is enrolled (and mounted).
    stick_enrolled: bool,
    /// `[dispatcher] connection_timeout_ms` (5000 for every earlier test).
    connection_timeout_ms: u64,
    /// The store's stick lock timeout (the adapter default for every earlier test).
    stick_lock_timeout: Option<Duration>,
    /// The boot clock of the dispatcher (the system's for every earlier test).
    boot_clock: fn() -> Result<u64, soos_daemon::DaemonError>,
    /// `[auth] elevation` (`allow` for every earlier test).
    elevation: ElevationPolicy,
}

impl Options {
    fn new(mode: Option<KeyMode>) -> Self {
        Self {
            mode,
            enrolled_user: "alice",
            plugged: true,
            password_locked: false,
            max_attempts: 40,
            plain_stick: false,
            stick_enrolled: false,
            connection_timeout_ms: 5_000,
            stick_lock_timeout: None,
            boot_clock: soos_daemon::pipeline::current_boot_nanos,
            elevation: ElevationPolicy::Allow,
        }
    }
}

/// A dispatcher with the mock face pipeline (the peer's face enrolled) and, unless `mode` is
/// `None`, the key unlock in that mode; the key is enrolled for `enrolled_user`.
async fn harness(mode: Option<KeyMode>, enrolled_user: &'static str, plugged: bool) -> Harness {
    harness_with(Options {
        enrolled_user,
        plugged,
        ..Options::new(mode)
    })
    .await
}

async fn harness_with(opts: Options) -> Harness {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(peer_uid(), common::Enrollment::LiveIdentity)];
    options.max_attempts = opts.max_attempts;
    let parts = build_pipeline(options).await;
    let dir = tempfile::tempdir().unwrap();
    let mock = MockAuthenticator::new(0x2d, CREDENTIAL, PIN);
    let mut store = enrolled_store(dir.path(), &mock, opts.enrolled_user);
    if let Some(timeout) = opts.stick_lock_timeout {
        store = store.with_stick_lock_timeout(timeout);
    }
    let stick = StickFixture::new(dir.path().join("stick-view"));
    if opts.stick_enrolled {
        stick.enroll(&store);
    }
    let key = SharedKey(Arc::new(Mutex::new(mock)));
    let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let board = LockStateBoard::new();
    let grants = UnlockGrants::default();
    let latch_dir = dir.path().join("latch");
    std::fs::create_dir_all(&latch_dir).unwrap();
    let dead_man_now = Arc::new(AtomicU64::new(1_000));
    let clock_now = Arc::clone(&dead_man_now);
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        LostMode::new(latch_dir),
        Duration::from_secs(3600),
        Arc::new(move || Ok(clock_now.load(Ordering::SeqCst))),
    ));
    let backoff = Arc::new(FaceBackoffStore::new_in_memory(FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 100_000_000_000,
        max_cooldown_ns: 100_000_000_000,
        decay_ns: 1_000_000_000_000,
        max_tracked_uids: 16,
    }));
    let mut dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(opts.connection_timeout_ms),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        Arc::new(HealthState::new()),
        parts.components.clone(),
    )
    .with_auth_config(AuthConfig {
        elevation: opts.elevation,
        ..AuthConfig::default()
    })
    .with_account_name_fn(alice_name)
    .with_password_lock_fn(if opts.password_locked {
        always_locked
    } else {
        never_locked
    })
    .with_lock_state_board(board.clone())
    .with_dead_man_rule(Arc::clone(&dead_man))
    .with_face_backoff_store(Arc::clone(&backoff))
    .with_boot_clock_fn(opts.boot_clock)
    .with_unlock_grants(grants.clone());
    if let Some(mode) = opts.mode {
        let unlock = KeyUnlock::new(
            KeyPolicy::new(mode, opts.plain_stick, false).unwrap(),
            store.clone(),
            Arc::new(TestOpener {
                key: opts.plugged.then(|| key.clone()),
                opens: Arc::clone(&opens),
            }),
        )
        .with_pin_entry_timeout(Duration::from_secs(2))
        .with_stick_locator(stick.locator());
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
        board,
        dead_man,
        dead_man_now,
        backoff,
        store,
        stick,
        grants,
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
    relay_client(&mut stream, request_id, client).await
}

/// The client side (playing `pam_soos.so`) once the `Auth` request is sent.
async fn relay_client(stream: &mut UnixStream, request_id: [u8; 32], client: Client) -> Exchange {
    let mut challenged = false;
    let Some(first) = read_frame(stream).await else {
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
    let second = read_frame(stream).await;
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
    let last = read_frame(stream).await.unwrap();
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
    // Review MAJOR-2: the daemon stops relaying once the key would be left with fewer than
    // `KEY_MIN_PIN_RETRIES`, so wrong PINs can never block it.
    assert_eq!(
        h.key.0.lock().unwrap().pin_retries(),
        KEY_MIN_PIN_RETRIES - 1
    );
    // Below the floor: even the right PIN is never relayed and never unlocks.
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x40).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    // Blocked: even the right PIN never unlocks.
    h.key.0.lock().unwrap().set_pin_retries(0);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x41).await;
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

/// GitHub #927: a service refused by the default `[auth]` policy never reaches the key, in any
/// key mode, camera available or not.
#[tokio::test]
async fn test_efs6_a_refused_service_never_reaches_the_key() {
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace, KeyMode::Fallback] {
        let h = harness_with(Options {
            elevation: ElevationPolicy::default(),
            ..Options::new(Some(mode))
        })
        .await;
        h.parts.camera.never_ready.store(true, Ordering::SeqCst);
        for (nonce, service) in [(0x51, "doas"), (0x52, "site-setuid-helper")] {
            let request_id = [nonce; 32];
            let mut stream = UnixStream::connect(&h.sock).await.unwrap();
            let request = Request {
                service: service.into(),
                ..request(request_id, u64::MAX)
            };
            stream.write_all(&encode(&request).unwrap()).await.unwrap();
            let ex = relay_client(&mut stream, request_id, Client::Pin(PIN)).await;
            assert!(!ex.challenged, "{mode:?} {service}");
            assert_eq!(
                verdict(&ex),
                (Verdict::Unavailable, ReasonClass::PolicyRefused),
                "{mode:?} {service}"
            );
        }
        assert_eq!(h.opens.load(Ordering::SeqCst), 0, "{mode:?}: no key opened");
        assert_eq!(h.parts.camera.wakes(), 0, "{mode:?}: no camera wake");
    }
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

// ---------------------------------------------------------------------------------------
// Review follow-ups of #817 PR 3 (MAJOR-1, MAJOR-2, MINOR-3, MINOR-4, MINOR-5)
// ---------------------------------------------------------------------------------------

/// HWK31: the daemon reads the key's PIN retries first and never relays a PIN to a key left
/// with fewer than `KEY_MIN_PIN_RETRIES`: no PIN is asked and no retry is spent.
#[tokio::test]
async fn test_hwk31_low_pin_retries_are_never_relayed() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    h.key
        .0
        .lock()
        .unwrap()
        .set_pin_retries(KEY_MIN_PIN_RETRIES - 1);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x81).await;
    assert!(!ex.challenged, "no PIN is asked");
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    assert_eq!(
        h.key.0.lock().unwrap().pin_retries(),
        KEY_MIN_PIN_RETRIES - 1,
        "no retry spent"
    );
    // Exactly at the floor the PIN is relayed; a wrong one takes the key below it, and the
    // next attempt (a lock screen sending the login password, say) is refused untouched.
    h.key.0.lock().unwrap().set_pin_retries(KEY_MIN_PIN_RETRIES);
    let ex = exchange(&h.sock, Client::Pin("not-the-pin"), 0x82).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    let ex = exchange(&h.sock, Client::Pin("not-the-pin"), 0x83).await;
    assert!(!ex.challenged);
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    assert_eq!(
        h.key.0.lock().unwrap().pin_retries(),
        KEY_MIN_PIN_RETRIES - 1
    );
}

/// HWK33: a locked account (shadow password lock, PSTKB-01 / #579) never unlocks with its
/// key, in every key mode, and no key is ever opened for it.
#[tokio::test]
async fn test_hwk33_locked_account_never_unlocks_with_the_key() {
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace, KeyMode::Fallback] {
        let h = harness_with(Options {
            password_locked: true,
            ..Options::new(Some(mode))
        })
        .await;
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x91).await;
        assert!(!ex.challenged, "{mode:?}: no PIN for a locked account");
        assert_ne!(verdict(&ex).0, Verdict::Allow, "{mode:?}");
        // Camera unavailable (fallback's key path) and a swapped camera (the 8b'' refusal
        // that used to precede the lock check): still never the key.
        h.parts.camera.never_ready.store(true, Ordering::SeqCst);
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x92).await;
        assert!(!ex.challenged, "{mode:?}");
        assert_ne!(verdict(&ex).0, Verdict::Allow, "{mode:?}");
        h.parts.camera.never_ready.store(false, Ordering::SeqCst);
        h.parts.camera.identity_changes.store(1, Ordering::SeqCst);
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x93).await;
        assert!(!ex.challenged, "{mode:?}");
        assert_ne!(verdict(&ex).0, Verdict::Allow, "{mode:?}");
        assert_eq!(h.opens.load(Ordering::SeqCst), 0, "{mode:?}: no key opened");
    }
}

/// HWK33: the swapped-camera path of `fallback` does reach the key for an account that is
/// not locked (so the refusal above is the lock check, not the camera).
#[tokio::test]
async fn test_hwk33_fallback_after_a_camera_change_reaches_the_key() {
    let h = harness(Some(KeyMode::Fallback), "alice", true).await;
    h.parts.camera.identity_changes.store(1, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x94).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
}

/// HWK33: every key attempt counts against the per-UID attempt limit (exactly one per
/// request, whatever the mode), and a rejected reservation never opens a key.
#[tokio::test]
async fn test_hwk33_key_attempts_count_against_the_rate_limit() {
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace, KeyMode::Fallback] {
        let h = harness_with(Options {
            max_attempts: 3,
            ..Options::new(Some(mode))
        })
        .await;
        if mode == KeyMode::Fallback {
            h.parts.camera.never_ready.store(true, Ordering::SeqCst);
        }
        let before = h.parts.remaining_attempts(peer_uid());
        let ex = exchange(&h.sock, Client::Pin(PIN), 0xa1).await;
        assert_eq!(verdict(&ex).0, Verdict::Allow, "{mode:?}");
        assert_eq!(
            h.parts.remaining_attempts(peer_uid()),
            before - 1,
            "{mode:?}: one attempt per request"
        );
        let _ = exchange(&h.sock, Client::Pin("0000"), 0xa2).await;
        let _ = exchange(&h.sock, Client::Pin("0000"), 0xa3).await;
        let opens = h.opens.load(Ordering::SeqCst);
        let ex = exchange(&h.sock, Client::Pin(PIN), 0xa4).await;
        assert!(!ex.challenged, "{mode:?}");
        assert_eq!(
            verdict(&ex),
            (Verdict::ProtocolError, ReasonClass::RateLimited),
            "{mode:?}"
        );
        assert_eq!(h.opens.load(Ordering::SeqCst), opens, "{mode:?}");
    }
}

/// HWK33: the face presentation-attack back-off (GitHub #507) also refuses the key.
#[tokio::test]
async fn test_hwk33_face_backoff_also_refuses_the_key() {
    for mode in [KeyMode::KeyOnly, KeyMode::Fallback] {
        let h = harness(Some(mode), "alice", true).await;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64;
        h.backoff.record_veto(peer_uid(), now);
        h.parts.camera.never_ready.store(true, Ordering::SeqCst);
        let ex = exchange(&h.sock, Client::Pin(PIN), 0xb1).await;
        assert!(!ex.challenged, "{mode:?}");
        assert_eq!(
            verdict(&ex),
            (Verdict::ProtocolError, ReasonClass::RateLimited),
            "{mode:?}"
        );
        assert_eq!(h.opens.load(Ordering::SeqCst), 0, "{mode:?}");
    }
}

/// Opens whichever plugged key holds a credential of the user.
struct MultiOpener(Vec<SharedKey>);

impl KeyOpener for MultiOpener {
    fn open_holding(
        &self,
        enrolled: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError> {
        // The selection loop of the production opener.
        let plugged = self.0.iter().cloned().map(Ok);
        let key = soos_hwkey_adapter::first_holding(plugged, enrolled, user, deadline)?;
        Ok(Box::new(key))
    }
}

fn two_users(uid: u32) -> Result<Option<String>, String> {
    Ok(Some(if uid == 1 { "alice" } else { "bob" }.to_owned()))
}

/// Runs one relay on a socket pair and writes its verdict as the dispatcher's Phase 2 would.
fn spawn_run(
    unlock: &Arc<KeyUnlock>,
    uid: u32,
    request_id: [u8; 32],
) -> (
    UnixStream,
    tokio::task::JoinHandle<Option<(Verdict, ReasonClass)>>,
) {
    let (mut daemon_end, client_end) = UnixStream::pair().unwrap();
    let unlock = Arc::clone(unlock);
    let task = tokio::spawn(async move {
        let start = KeyRelayStart {
            request_id,
            uid,
            face: FaceOutcome::NotMatched,
        };
        let result = unlock
            .run(
                &mut daemon_end,
                start,
                two_users,
                Duration::from_secs(5),
                &mut None,
            )
            .await
            .ok()?;
        let response = Response {
            version: CURRENT_VERSION,
            request_id,
            verdict: result.0,
            reason_class: result.1,
            issued_monotonic_ns: 1,
            expires_monotonic_ns: u64::MAX,
        };
        let _ = daemon_end.write_all(&encode(&response).unwrap()).await;
        Some(result)
    });
    (client_end, task)
}

/// HWK34 (review MINOR-3): a ceremony waiting at a PIN prompt never blocks another account's
/// key unlock; a second ceremony of the same account is refused while the first waits.
#[tokio::test]
async fn test_hwk34_a_waiting_pin_prompt_does_not_block_other_users() {
    let dir = tempfile::tempdir().unwrap();
    let alice_key = MockAuthenticator::new(0x2d, CREDENTIAL, PIN);
    let bob_credential = b"mock-credential-bob";
    let bob_key = MockAuthenticator::new(0x3e, bob_credential, PIN);
    let store = CredentialStoreFile::new(dir.path().join("hwkey"));
    store
        .update(|s| {
            s.enroll(CredentialRecord::fido2(
                KeyId::from_bytes([0x51; 16]).unwrap(),
                UserName::parse("alice").unwrap(),
                Label::parse("alice-key").unwrap(),
                CredentialId::new(CREDENTIAL).unwrap(),
                PublicKey::from_sec1(&alice_key.public_key()).unwrap(),
                0,
            ))?;
            s.enroll(CredentialRecord::fido2(
                KeyId::from_bytes([0x52; 16]).unwrap(),
                UserName::parse("bob").unwrap(),
                Label::parse("bob-key").unwrap(),
                CredentialId::new(bob_credential).unwrap(),
                PublicKey::from_sec1(&bob_key.public_key()).unwrap(),
                0,
            ))
        })
        .unwrap();
    let unlock = Arc::new(
        KeyUnlock::new(
            KeyPolicy::new(KeyMode::KeyOnly, false, false).unwrap(),
            store,
            Arc::new(MultiOpener(vec![
                SharedKey(Arc::new(Mutex::new(alice_key))),
                SharedKey(Arc::new(Mutex::new(bob_key))),
            ])),
        )
        .with_pin_entry_timeout(Duration::from_secs(4)),
    );

    // Alice's ceremony reaches the PIN prompt and waits there.
    let (mut alice, alice_task) = spawn_run(&unlock, 1, [1; 32]);
    let challenge = read_frame(&mut alice).await.expect("alice is challenged");
    assert!(matches!(
        decode_daemon_reply(&challenge).unwrap(),
        DaemonReply::KeyPinChallenge(_)
    ));

    // A second ceremony of Alice is refused at once.
    let (mut alice_again, again_task) = spawn_run(&unlock, 1, [3; 32]);
    let again = relay_client(&mut alice_again, [3; 32], Client::Pin(PIN)).await;
    assert!(!again.challenged);
    assert_eq!(
        verdict(&again),
        (Verdict::Unavailable, ReasonClass::RateLimited)
    );
    let _ = again_task.await;

    // Bob unlocks meanwhile, well before Alice's PIN wait ends.
    let started = Instant::now();
    let (mut bob, bob_task) = spawn_run(&unlock, 2, [2; 32]);
    let ex = relay_client(&mut bob, [2; 32], Client::Pin(PIN)).await;
    assert!(ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        bob_task.await.unwrap(),
        Some((Verdict::Allow, ReasonClass::FaceMatch))
    );

    // Alice never typed her PIN: her relay ends without a verdict.
    drop(alice);
    assert_eq!(alice_task.await.unwrap(), None);
}

/// A key unlock of `alice` (uid 1) with the genuine key enrolled and `plugged` scanned in order.
fn alice_unlock(
    dir: &Path,
    genuine: &MockAuthenticator,
    plugged: Vec<SharedKey>,
) -> Arc<KeyUnlock> {
    Arc::new(
        KeyUnlock::new(
            KeyPolicy::new(KeyMode::KeyOnly, false, false).unwrap(),
            enrolled_store(dir, genuine, "alice"),
            Arc::new(MultiOpener(plugged)),
        )
        .with_pin_entry_timeout(Duration::from_secs(4)),
    )
}

/// HWK48 (GitHub #928): a device that names the enrolled credential without holding its key is
/// passed over although it comes first. It gets no part of the PIN exchange, and the genuine
/// key behind it unlocks.
#[tokio::test]
async fn test_hwk48_a_lying_device_before_the_genuine_key_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let plug = |seed| {
        SharedKey(Arc::new(Mutex::new(MockAuthenticator::new(
            seed, CREDENTIAL, PIN,
        ))))
    };
    let (liar, genuine) = (plug(0x66), plug(0x2d));
    let unlock = alice_unlock(
        dir.path(),
        &MockAuthenticator::new(0x2d, CREDENTIAL, PIN),
        vec![liar.clone(), genuine],
    );
    let (mut client, task) = spawn_run(&unlock, 1, [0x48; 32]);
    let ex = relay_client(&mut client, [0x48; 32], Client::Pin(PIN)).await;
    assert!(ex.challenged);
    assert_eq!(
        liar.0.lock().unwrap().relay_calls(),
        0,
        "no key agreement and no PIN hash for the lying device"
    );
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(
        task.await.unwrap(),
        Some((Verdict::Allow, ReasonClass::FaceMatch))
    );
}

/// HWK48: with the lying device alone (the genuine key is not plugged in) the PIN is never
/// asked and the request is refused.
#[tokio::test]
async fn test_hwk48_a_lying_device_alone_never_gets_a_pin_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let genuine = MockAuthenticator::new(0x2d, CREDENTIAL, PIN);
    let liar = SharedKey(Arc::new(Mutex::new(MockAuthenticator::new(
        0x66, CREDENTIAL, PIN,
    ))));
    let unlock = alice_unlock(dir.path(), &genuine, vec![liar.clone()]);
    let (mut client, _task) = spawn_run(&unlock, 1, [0x49; 32]);
    let ex = relay_client(&mut client, [0x49; 32], Client::Pin(PIN)).await;
    assert!(!ex.challenged, "no PIN is asked");
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    assert_eq!(liar.0.lock().unwrap().relay_calls(), 0);
}

/// HWK35 (review MINOR-4): in `key_and_face` a matched face alone records no success: the
/// dead-man countdown and the lock-screen "recognized" end wait for the key's `Allow`.
#[tokio::test]
async fn test_hwk35_key_and_face_records_success_only_after_the_key() {
    let h = harness(Some(KeyMode::KeyAndFace), "alice", true).await;
    // Face matched, wrong PIN.
    h.dead_man_now.store(2_000, Ordering::SeqCst);
    let t0 = current_monotonic_nanos().unwrap();
    let ex = exchange(&h.sock, Client::Pin("0000"), 0xc1).await;
    assert!(ex.challenged, "the face matched");
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    assert_eq!(h.dead_man.last_success_ns(), 1_000, "no success recorded");
    let view = h.board.view(peer_uid(), t0 + 4_500_000_000);
    assert_eq!(view.state, LockWidgetState::NotRecognized);
    // Face matched and the key allows: both recorded.
    h.dead_man_now.store(3_000, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xc2).await;
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(h.dead_man.last_success_ns(), 3_000);
    let t1 = current_monotonic_nanos().unwrap();
    let view = h.board.view(peer_uid(), t1 + 4_500_000_000);
    assert_eq!(view.state, LockWidgetState::Idle);
}

/// HWK36 (review MINOR-5): a key mode with a `connection_timeout_ms` too short for the key
/// search and the touch is flagged at startup; `off` never is.
#[test]
fn test_hwk36_key_mode_with_a_short_connection_timeout_is_flagged() {
    let config = DaemonConfig::from_toml_str("[hwkey]\nmode = \"key_only\"\n").unwrap();
    assert!(config.key_mode_timeout_too_short(), "the default 2500 ms");
    let config = DaemonConfig::from_toml_str(&format!(
        "[dispatcher]\nconnection_timeout_ms = {}\n[hwkey]\nmode = \"fallback\"\n",
        soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS
    ))
    .unwrap();
    assert!(!config.key_mode_timeout_too_short());
    let config = DaemonConfig::from_toml_str("[hwkey]\nmode = \"off\"\n").unwrap();
    assert!(!config.key_mode_timeout_too_short());
    assert!(!DaemonConfig::default().key_mode_timeout_too_short());
}

/// HWS8: `[hwkey] plain_stick` is off by default, a strict boolean, and refused outside
/// `key_and_face` (a plain stick never stands without the face).
#[test]
fn test_hws8_plain_stick_is_off_by_default_and_needs_key_and_face() {
    assert!(!DaemonConfig::default().hwkey.plain_stick);
    let config =
        DaemonConfig::from_toml_str("[hwkey]\nmode = \"key_and_face\"\nplain_stick = true\n")
            .unwrap();
    assert!(config.hwkey.plain_stick);
    for mode in ["off", "key_only", "fallback"] {
        assert!(
            DaemonConfig::from_toml_str(&format!(
                "[hwkey]\nmode = \"{mode}\"\nplain_stick = true\n"
            ))
            .is_err(),
            "{mode}"
        );
    }
    assert!(DaemonConfig::from_toml_str("[hwkey]\nplain_stick = true\n").is_err());
    assert!(DaemonConfig::from_toml_str(
        "[hwkey]\nmode = \"key_and_face\"\nplain_stick = \"yes\"\n"
    )
    .is_err());
    let off =
        DaemonConfig::from_toml_str("[hwkey]\nmode = \"key_only\"\nplain_stick = false\n").unwrap();
    assert!(!off.hwkey.plain_stick);
}

fn stick_options() -> Options {
    Options {
        plain_stick: true,
        stick_enrolled: true,
        ..Options::new(Some(KeyMode::KeyAndFace))
    }
}

/// HWS9: a matched face and the genuine stick unlock without any relay or PIN, and the pad
/// rotates at every use.
#[tokio::test]
async fn test_hws9_face_and_genuine_stick_unlock_without_a_pin() {
    let h = harness_with(stick_options()).await;
    assert_eq!(h.stick.generation(), 0);
    for (round, nonce) in [(1, 0xd1), (2, 0xd2)] {
        let ex = exchange(&h.sock, Client::Silent, nonce).await;
        assert!(!ex.challenged, "no PIN relay for the stick");
        assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
        assert_eq!(h.stick.generation(), round);
    }
    assert_eq!(h.opens.load(Ordering::SeqCst), 0, "no FIDO2 key opened");
}

/// HWS9: a copy presented after a rotation is refused and the stick is marked compromised in
/// the store.
#[tokio::test]
async fn test_hws9_stick_copy_is_refused_and_persisted() {
    let h = harness_with(stick_options()).await;
    let copy = std::fs::read(h.stick.pad_path()).unwrap();
    let ex = exchange(&h.sock, Client::Silent, 0xd3).await;
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    std::fs::write(h.stick.pad_path(), &copy).unwrap();
    let ex = exchange(&h.sock, Client::Silent, 0xd4).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Deny, ReasonClass::PolicyRefused));
    let listing = h.store.load().unwrap().listing();
    let stick = listing
        .iter()
        .find(|l| l.kind == soos_hwkey::KeyKind::PlainStick)
        .unwrap();
    assert!(stick.compromised);
}

/// HWS9: the stick is never read without a matched face, and the stick alone never unlocks.
#[tokio::test]
async fn test_hws9_stick_is_untouched_without_a_matched_face() {
    let h = harness_with(stick_options()).await;
    h.parts.other_identity.store(true, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Silent, 0xd5).await;
    assert!(!ex.challenged);
    assert_ne!(verdict(&ex).0, Verdict::Allow);
    assert_eq!(h.stick.generation(), 0, "the stick was not rotated");
}

/// HWS9: without a mounted stick the FIDO2 relay runs as before; without the opt-in an
/// enrolled, mounted stick is ignored.
#[tokio::test]
async fn test_hws9_no_stick_or_no_opt_in_keeps_the_fido2_path() {
    let h = harness_with(stick_options()).await;
    h.stick.plug(false);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xd6).await;
    assert!(ex.challenged, "the FIDO2 relay runs");
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));

    let h = harness_with(Options {
        plain_stick: false,
        ..stick_options()
    })
    .await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xd7).await;
    assert!(ex.challenged, "the stick is ignored without plain_stick");
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(h.stick.generation(), 0);
}

/// HWS9 (review SUGGESTION-1 of #817 PR 4): a stick that is found but cannot be used (here its
/// write fails) ends the request: no FIDO2 key is opened and no PIN relay starts.
#[tokio::test]
async fn test_hws9_a_found_stick_refused_for_io_ends_the_request() {
    let h = harness_with(stick_options()).await;
    std::fs::create_dir(h.stick.mount.join(soos_hwkey_adapter::stick::PAD_TEMP_NAME)).unwrap();
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xd8).await;
    assert!(!ex.challenged, "no FIDO2 relay after a found stick");
    assert_eq!(
        verdict(&ex),
        (Verdict::Unavailable, ReasonClass::InternalError)
    );
    assert_eq!(h.opens.load(Ordering::SeqCst), 0);
    assert_eq!(h.stick.generation(), 0);
}

/// HWS9 (review MAJOR-1 of #817 PR 4): while an earlier rotation still holds the rotation lock
/// (a timed-out request whose thread still writes), a new request is refused without touching
/// the stick and without falling back to FIDO2.
#[tokio::test]
async fn test_hws9_a_running_rotation_refuses_a_retry() {
    let h = harness_with(stick_options()).await;
    let held = h.store.stick_lock(&stick_volume()).unwrap();
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xd9).await;
    assert!(!ex.challenged);
    assert_eq!(
        verdict(&ex),
        (Verdict::Unavailable, ReasonClass::RateLimited)
    );
    assert_eq!(h.opens.load(Ordering::SeqCst), 0);
    assert_eq!(h.stick.generation(), 0);
    drop(held);
    let ex = exchange(&h.sock, Client::Silent, 0xda).await;
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(h.stick.generation(), 1);
}

/// The filesystem UUID of the enrolled plain stick of `alice` ([`StickFixture::enroll`]).
fn stick_volume() -> soos_hwkey::VolumeId {
    soos_hwkey::VolumeId::parse("ABCD-1234").unwrap()
}

// ---------------------------------------------------------------------------------------
// HWP5–HWP6: review follow-ups fixed in #817 PR 5
// ---------------------------------------------------------------------------------------

/// HWP5 (review of #817 PR 4): a stick whose rotation hangs (here: its rotation lock is held,
/// with a long wait) times the request out for real; while the blocking thread still holds the
/// stick, a retry is refused at once without touching it, an account step without a mounted
/// stick goes on to FIDO2 (the stick is located before it is claimed), and once the hung
/// rotation ends the genuine stick keeps working (no false copy detection).
#[tokio::test]
async fn test_hwp5_a_hung_stick_times_out_and_holds_back_only_itself() {
    let h = harness_with(Options {
        connection_timeout_ms: 1_000,
        stick_lock_timeout: Some(Duration::from_secs(30)),
        ..stick_options()
    })
    .await;
    let held = h.store.stick_lock(&stick_volume()).unwrap();
    let ex = exchange(&h.sock, Client::Silent, 0xe1).await;
    assert!(!ex.challenged);
    assert_eq!(verdict(&ex), (Verdict::Unavailable, ReasonClass::Timeout));
    // The first request's thread still waits with the stick claimed: the retry is refused.
    let ex = exchange(&h.sock, Client::Silent, 0xe2).await;
    assert!(!ex.challenged);
    assert_eq!(
        verdict(&ex),
        (Verdict::Unavailable, ReasonClass::RateLimited)
    );
    assert_eq!(
        h.opens.load(Ordering::SeqCst),
        0,
        "no FIDO2 after a found stick"
    );
    assert_eq!(h.stick.generation(), 0);
    // Without a mounted stick the FIDO2 relay runs, even though a stick is held.
    h.stick.plug(false);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0xe3).await;
    assert!(ex.challenged, "FIDO2 is not held back by the hung stick");
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    // The hang ends: the first request's late rotation completes on its own.
    h.stick.plug(true);
    drop(held);
    let started = Instant::now();
    let mut nonce = 0xe4u8;
    let ex = loop {
        let ex = exchange(&h.sock, Client::Silent, nonce).await;
        if verdict(&ex) != (Verdict::Unavailable, ReasonClass::RateLimited) {
            break ex;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the hung rotation never released the stick"
        );
        nonce = nonce.wrapping_add(1);
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(h.stick.generation(), 2, "the late rotation and this one");
    let listing = h.store.load().unwrap().listing();
    assert!(listing.iter().all(|row| !row.compromised), "no false copy");
}

/// HWP6 (review MINOR-1 of #817 PR 3): the PIN retries are read again right before the PIN
/// hash reaches the key; a key that dropped below the floor during the PIN entry (another use
/// of the key meanwhile) gets no PIN, and no retry is spent.
#[tokio::test]
async fn test_hwp6_retries_are_read_again_before_the_pin_reaches_the_key() {
    let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
    let request_id = [0xf1; 32];
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&encode(&request(request_id, u64::MAX)).unwrap())
        .await
        .unwrap();
    let first = read_frame(&mut stream).await.unwrap();
    let DaemonReply::KeyPinChallenge(challenge) = decode_daemon_reply(&first).unwrap() else {
        panic!("a PIN challenge");
    };
    // Meanwhile the key is used elsewhere and falls below the floor.
    h.key
        .0
        .lock()
        .unwrap()
        .set_pin_retries(KEY_MIN_PIN_RETRIES - 1);
    let point = sec1_point(&challenge.key_agreement_x, &challenge.key_agreement_y);
    let pin = Pin::from_bytes(PIN.as_bytes()).unwrap();
    let (platform, _shared, pin_hash_enc) =
        relay_pin_hash(&[0x61; 32], &[0x17; 16], &point, &pin).unwrap();
    let (platform_x, platform_y) = split_sec1_point(&platform).unwrap();
    let hash = KeyPinHash {
        version: CURRENT_VERSION,
        request_id,
        platform_x,
        platform_y,
        pin_hash_enc,
    };
    stream.write_all(&hash.encode().unwrap()).await.unwrap();
    let second = read_frame(&mut stream).await.unwrap();
    let DaemonReply::Response(response) = decode_daemon_reply(&second).unwrap() else {
        panic!("a final answer, never a PIN token");
    };
    assert_eq!(
        (response.verdict, response.reason_class),
        (Verdict::Deny, ReasonClass::PolicyRefused)
    );
    assert_eq!(
        h.key.0.lock().unwrap().pin_retries(),
        KEY_MIN_PIN_RETRIES - 1,
        "no retry spent"
    );
}

/// How soos last opened the session of the peer, once the daemon had time to note it.
async fn last_method(h: &Harness) -> Option<UnlockMethod> {
    let read = || {
        let now = soos_daemon::pipeline::current_boot_nanos().unwrap();
        h.grants.view(peer_uid(), now).map(|grant| grant.method)
    };
    for _ in 0..40 {
        if read().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    read()
}

/// ACT6 (GitHub #921): the exact word of every mode with a key. The answer on the wire says
/// `FaceMatch` in all of them; the word comes from the factor that decided.
#[tokio::test]
async fn test_act6_the_word_is_the_factor_that_decided() {
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace] {
        let h = harness(Some(mode), "alice", true).await;
        let ex = exchange(&h.sock, Client::Pin(PIN), 0x11).await;
        assert_eq!(verdict(&ex).0, Verdict::Allow);
        assert_eq!(last_method(&h).await, Some(UnlockMethod::SecurityKey));
    }

    // The stick, and no FIDO2 key.
    let h = harness_with(stick_options()).await;
    let ex = exchange(&h.sock, Client::Silent, 0x12).await;
    assert_eq!(verdict(&ex).0, Verdict::Allow);
    assert_eq!(last_method(&h).await, Some(UnlockMethod::UsbStick));

    // The key is only a fallback: the face alone, then the key when the camera is gone.
    let h = harness(Some(KeyMode::Fallback), "alice", true).await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x13).await;
    assert!(!ex.challenged && verdict(&ex).0 == Verdict::Allow);
    assert_eq!(last_method(&h).await, Some(UnlockMethod::Face));
    let h = harness(Some(KeyMode::Fallback), "alice", true).await;
    h.parts.camera.never_ready.store(true, Ordering::SeqCst);
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x14).await;
    assert!(ex.challenged && verdict(&ex).0 == Verdict::Allow);
    assert_eq!(last_method(&h).await, Some(UnlockMethod::SecurityKey));
}

/// ACT6: a matched face that the key then refuses is no yes, and a clock that fails notes
/// nothing without changing the verdict.
#[tokio::test]
async fn test_act6_a_refused_key_or_a_failed_clock_notes_nothing() {
    let h = harness(Some(KeyMode::KeyAndFace), "alice", true).await;
    let ex = exchange(&h.sock, Client::Pin("0000"), 0x21).await;
    assert!(ex.challenged && verdict(&ex).0 != Verdict::Allow);
    assert_eq!(last_method(&h).await, None);

    let h = harness_with(Options {
        boot_clock: common::failing_clock,
        ..Options::new(Some(KeyMode::KeyOnly))
    })
    .await;
    let ex = exchange(&h.sock, Client::Pin(PIN), 0x22).await;
    assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
    assert_eq!(last_method(&h).await, None);
}

/// HWK53 (GitHub #931): keys enrolled as `soos-admin key enroll` does, then used through the real
/// relay of the daemon: PIN protocol 2 unlocks; protocol 1 alone, or no protocol list, enrols
/// and never unlocks. No PIN is asked, and the journal names the reason without a secret.
#[tokio::test]
async fn test_hwk53_only_a_key_with_pin_protocol_2_unlocks_through_the_relay() {
    let (log, _guard) = common::capture_logs();
    for (nonce, protocols, unlocks) in [
        (0xd1, vec![2, 1], true),
        (0xd2, vec![1], false),
        (0xd3, vec![], false),
    ] {
        let h = harness(Some(KeyMode::KeyOnly), "alice", true).await;
        h.store
            .update(|s| {
                s.revoke(&KeyId::from_bytes([0x51; 16]).unwrap())?;
                s.purge_revoked();
                Ok(())
            })
            .unwrap();
        let key_id = {
            let mut key = h.key.0.lock().unwrap();
            key.set_info(AuthenticatorInfo {
                client_pin: Some(true),
                pin_uv_auth_token: true,
                cred_protect: true,
                pin_protocols: protocols.clone(),
            });
            soos_hwkey_adapter::enroll(
                &h.store,
                soos_hwkey_adapter::EnrollRequest {
                    user: &UserName::parse("alice").unwrap(),
                    label: &Label::parse("yubikey").unwrap(),
                },
                &mut *key,
                &soos_hwkey_adapter::Pin::new(PIN.into()).unwrap(),
                Instant::now() + Duration::from_secs(5),
                || {},
            )
            .unwrap()
        };
        let before = log.contents().len();
        let ex = exchange(&h.sock, Client::Pin(PIN), nonce).await;
        assert_eq!(ex.challenged, unlocks, "{protocols:?}: the PIN prompt");
        let journal = log.contents()[before..].to_owned();
        if unlocks {
            assert_eq!(verdict(&ex), (Verdict::Allow, ReasonClass::FaceMatch));
            continue;
        }
        assert_eq!(
            verdict(&ex),
            (Verdict::Unavailable, ReasonClass::InternalError)
        );
        assert_eq!(h.key.0.lock().unwrap().relay_calls(), 0);
        let line = journal
            .lines()
            .find(|l| l.contains("PIN protocol 2"))
            .unwrap_or_else(|| panic!("no reason in {journal}"));
        // Without its timestamp, whose digits could look like the PIN.
        let (_, message) = line.split_once("WARN").unwrap();
        assert!(message.contains("lock on removal"), "{message}");
        for secret in [
            "mock-credential",
            "6d6f636b2d63726564",
            PIN,
            key_id.to_hex().as_str(),
        ] {
            assert!(!message.contains(secret), "{secret}: {message}");
        }
    }
}
