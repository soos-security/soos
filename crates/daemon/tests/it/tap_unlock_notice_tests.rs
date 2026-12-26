//! Contract tests of the tap unlock notice in `soos-daemon` (GitHub #684, the activity notice of a
//! proximity tap unlock; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired
//! Phone" item (15); spec `AI/architect_spec_tap_unlock_activity_notice.md` section 4; matrix
//! PTN4–PTN7).
//!
//! `soos-remote` asks with `RequestKind::TapUnlockNotice`. With tap unlock off (the default) the
//! dispatcher has no notice board and answers one fixed refusal. With it on, the answer is the
//! record of the asking UID: a count, the time of the newest accepted tap unlock and a 32-bit
//! fingerprint of the paired phone. The driver writes the record only after the `UnlockSession`
//! call returned, so the notice can neither delay nor change an unlock decision.
//!
//! Nothing here talks to the system bus: the phone and logind are doubles
//! (`AI/MOCK_STRATEGY.md` "Proximity Token Doubles").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::{DispatcherConfig, ProximitySettings};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::presence::account::{AccountRefusal, AccountState};
use soos_daemon::presence::logind::{LogindSessionState, SessionId};
use soos_daemon::proximity::{
    BluezError, LockFailure, ProximityGate, SeatLock, TapNoticeBoard, TapSessions, TapStep,
    TapTransport, TapUnlockDriver, TAP_NOTICE_MAX_REQUESTS_PER_SEC,
};
use soos_daemon::unlock_grants::UnlockGrants;
use soos_daemon::DaemonError;
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    ReasonClass, Request, RequestKind, Response, TapUnlockNoticeResponse, UnlockMethod, Verdict,
    CURRENT_VERSION, REQUEST_ID_LEN, TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD,
};
use soos_proximity::{
    AdapterHealth, ChallengeSignature, DeviceId, DevicePublicKey, GateMode, IdentityAddress,
    PairedDevice, PairingState, ProximityChallenge, ProximityState, TapNoticeRecord, TapRefusal,
    TapResponse, CHALLENGE_LEN, MIN_TAP_ATTEMPT_INTERVAL_MS,
};

use crate::common::{session, user, StaticAccountGuard};

const T0: u64 = 1_800_000_000_000;
const OWNER: &str = "owner";
const OWNER_UID: u32 = 1000;
const PHONE_ID: [u8; 16] = [
    0xa1, 0xb2, 0xc3, 0xd4, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10,
];
const PHONE: u32 = 0xa1b2_c3d4;

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

// ---------------------------------------------------------------------------------------
// Dispatcher side
// ---------------------------------------------------------------------------------------

struct Daemon {
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn daemon(
    board: Option<TapNoticeBoard>,
    clock: Option<fn() -> Result<u64, DaemonError>>,
) -> Daemon {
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
    if let Some(board) = board {
        dispatcher = dispatcher.with_tap_notice_board(board);
    }
    if let Some(clock) = clock {
        dispatcher = dispatcher.with_clock_fn(clock);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reply {
    Notice(TapNoticeRecord),
    Refused(Verdict, ReasonClass),
}

fn request(uid_hint: u32, nonce: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::TapUnlockNotice,
        request_id: [nonce; REQUEST_ID_LEN],
        uid_hint,
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

/// One request on `stream`; the answer is bound to the request whatever its type.
async fn ask_on(stream: &mut UnixStream, request: &Request) -> Reply {
    stream
        .write_all(&encode_request(request).unwrap())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut len = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut len))
        .await
        .expect("the daemon answers within the bound")
        .unwrap();
    let size = u32::from_be_bytes(len) as usize;
    let mut frame = len.to_vec();
    frame.resize(4 + size, 0);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    if let Ok(answer) = decode::<TapUnlockNoticeResponse>(&frame) {
        assert!(size <= TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
        assert!(answer.is_current());
        assert!(
            answer.matches_request(&request.request_id),
            "bound to the request"
        );
        return Reply::Notice(TapNoticeRecord {
            sequence: answer.sequence,
            last_unix_ms: answer.last_unix_ms,
            phone: answer.phone,
        });
    }
    let response = decode::<Response>(&frame).expect("a notice or a refusal");
    assert!(
        response.matches_request(&request.request_id),
        "bound to the request"
    );
    assert_ne!(response.verdict, Verdict::Allow, "never an Allow");
    Reply::Refused(response.verdict, response.reason_class)
}

async fn ask(daemon: &Daemon, uid_hint: u32, nonce: u8) -> Reply {
    let mut stream = UnixStream::connect(&daemon.sock).await.unwrap();
    ask_on(&mut stream, &request(uid_hint, nonce)).await
}

const NEUTRAL: Reply = Reply::Notice(TapNoticeRecord {
    sequence: 0,
    last_unix_ms: 0,
    phone: 0,
});
const NOT_SERVED: Reply = Reply::Refused(Verdict::Deny, ReasonClass::PolicyRefused);

/// PTN4: with tap unlock off (no board wired, the default of every dispatcher) the kind is
/// answered with the fixed refusal `Deny`/`PolicyRefused`, never with a record, and a board that
/// is not wired into the dispatcher is never read.
#[tokio::test]
async fn test_ptn4_off_answers_the_fixed_refusal() {
    let off = daemon(None, None);
    for nonce in 0..3 {
        assert_eq!(ask(&off, own_uid(), nonce).await, NOT_SERVED);
    }
    // A board that exists elsewhere but was not handed to the dispatcher changes nothing.
    let unshared = TapNoticeBoard::new();
    unshared.record(own_uid(), &DeviceId::from_bytes(PHONE_ID), T0);
    assert_eq!(ask(&off, own_uid(), 9).await, NOT_SERVED);
}

static READ_NOW_NS: AtomicU64 = AtomicU64::new(9_000_000_000);
fn read_clock() -> Result<u64, DaemonError> {
    Ok(READ_NOW_NS.load(Ordering::SeqCst))
}

/// PTN5: with a board, a UID without a tap unlock reads the neutral record; after an accepted
/// tap unlock it reads the count, the time and the phone fingerprint; the count grows.
#[tokio::test]
async fn test_ptn5_on_answers_the_record_of_the_asking_uid() {
    let board = TapNoticeBoard::new();
    let on = daemon(Some(board.clone()), Some(read_clock));
    assert_eq!(ask(&on, own_uid(), 1).await, NEUTRAL);

    let phone = DeviceId::from_bytes(PHONE_ID);
    board.record(own_uid(), &phone, T0);
    assert_eq!(
        ask(&on, own_uid(), 2).await,
        Reply::Notice(TapNoticeRecord {
            sequence: 1,
            last_unix_ms: T0,
            phone: PHONE,
        })
    );
    // Past the one-second quota window of the two reads above.
    READ_NOW_NS.fetch_add(2_000_000_000, Ordering::SeqCst);
    board.record(own_uid(), &phone, T0 + 7_000);
    assert_eq!(
        ask(&on, own_uid(), 3).await,
        Reply::Notice(TapNoticeRecord {
            sequence: 2,
            last_unix_ms: T0 + 7_000,
            phone: PHONE,
        })
    );
    assert_eq!(board.view(own_uid()).sequence, 2, "reading changes nothing");
}

/// PTN5: the record of another account is never served: an unprivileged peer asking for
/// another UID is refused by the `SO_PEERCRED` rule, and its own answer stays neutral.
#[tokio::test]
async fn test_ptn5_only_the_own_uid() {
    let uid = own_uid();
    if uid == 0 {
        // Root may ask for any UID; the rule under test is the unprivileged one.
        return;
    }
    let other = uid.wrapping_add(1);
    let board = TapNoticeBoard::new();
    board.record(other, &DeviceId::from_bytes(PHONE_ID), T0);
    let on = daemon(Some(board), None);
    assert_eq!(
        ask(&on, other, 1).await,
        Reply::Refused(Verdict::ProtocolError, ReasonClass::UidMismatch)
    );
    assert_eq!(ask(&on, uid, 2).await, NEUTRAL, "another account's record");
    let off = daemon(None, None);
    assert_eq!(
        ask(&off, other, 3).await,
        Reply::Refused(Verdict::ProtocolError, ReasonClass::UidMismatch)
    );
}

static QUOTA_NOW_NS: AtomicU64 = AtomicU64::new(5_000_000_000);
fn quota_clock() -> Result<u64, DaemonError> {
    Ok(QUOTA_NOW_NS.load(Ordering::SeqCst))
}

/// PTN6: at most `TAP_NOTICE_MAX_REQUESTS_PER_SEC` answers per second per peer UID; the request
/// beyond it is `ProtocolError`/`RateLimited`, and the quota refills with time.
#[tokio::test]
async fn test_ptn6_quota_per_peer_uid() {
    assert_eq!(TAP_NOTICE_MAX_REQUESTS_PER_SEC, 2);
    let on = daemon(Some(TapNoticeBoard::new()), Some(quota_clock));
    let mut stream = UnixStream::connect(&on.sock).await.unwrap();
    let mut nonce = 0u8;
    for _ in 0..TAP_NOTICE_MAX_REQUESTS_PER_SEC {
        nonce += 1;
        assert_eq!(
            ask_on(&mut stream, &request(own_uid(), nonce)).await,
            NEUTRAL
        );
    }
    for _ in 0..3 {
        nonce += 1;
        assert_eq!(
            ask_on(&mut stream, &request(own_uid(), nonce)).await,
            Reply::Refused(Verdict::ProtocolError, ReasonClass::RateLimited)
        );
    }
    QUOTA_NOW_NS.fetch_add(1_000_000_001, Ordering::SeqCst);
    assert_eq!(ask_on(&mut stream, &request(own_uid(), 100)).await, NEUTRAL);
}

/// PTN6: with a failing clock the record is never served: the daemon answers a refusal or
/// closes the connection.
#[tokio::test]
async fn test_ptn6_clock_failure_never_serves_the_record() {
    let board = TapNoticeBoard::new();
    board.record(own_uid(), &DeviceId::from_bytes(PHONE_ID), T0);
    let on = daemon(Some(board), Some(crate::common::failing_clock));
    let mut stream = UnixStream::connect(&on.sock).await.unwrap();
    stream
        .write_all(&encode_request(&request(own_uid(), 1)).unwrap())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut len = [0u8; 4];
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut len))
        .await
        .expect("the daemon answers or closes within the bound");
    if read.is_err() {
        return; // closed without an answer
    }
    let mut frame = len.to_vec();
    frame.resize(4 + u32::from_be_bytes(len) as usize, 0);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    assert!(
        decode::<TapUnlockNoticeResponse>(&frame).is_err(),
        "no record without a clock"
    );
    let refusal = decode::<Response>(&frame).expect("a refusal");
    assert_ne!(refusal.verdict, Verdict::Allow);
}

// ---------------------------------------------------------------------------------------
// Driver side
// ---------------------------------------------------------------------------------------

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn public(key: &SigningKey) -> DevicePublicKey {
    let point = key.verifying_key().to_sec1_point(false);
    DevicePublicKey::from_sec1_uncompressed(point.as_bytes()).unwrap()
}

fn device(key: &SigningKey) -> PairedDevice {
    PairedDevice::new(
        DeviceId::from_bytes(PHONE_ID),
        IdentityAddress::parse("C0:11:22:33:44:55").unwrap(),
        public(key),
    )
}

fn sign(key: &SigningKey, challenge: &ProximityChallenge) -> Vec<u8> {
    let signature: Signature = key.sign(&challenge.signing_input());
    TapResponse::new(
        *challenge,
        public(key),
        ChallengeSignature::from_slice(&signature.to_bytes()).unwrap(),
    )
    .encode()
    .to_vec()
}

/// The phone: records written challenges, serves the scripted answer.
#[derive(Clone, Default)]
struct PhoneGatt {
    written: Arc<Mutex<Vec<[u8; CHALLENGE_LEN]>>>,
    answer: Arc<Mutex<Vec<u8>>>,
}

impl TapTransport for PhoneGatt {
    async fn write_challenge(
        &self,
        _address: &IdentityAddress,
        challenge: &[u8; CHALLENGE_LEN],
    ) -> Result<(), BluezError> {
        self.written.lock().unwrap().push(*challenge);
        Ok(())
    }

    async fn read_answer(&self, _address: &IdentityAddress) -> Result<Vec<u8>, BluezError> {
        Ok(self.answer.lock().unwrap().clone())
    }
}

impl PhoneGatt {
    fn last_challenge(&self) -> ProximityChallenge {
        ProximityChallenge::decode(self.written.lock().unwrap().last().unwrap()).unwrap()
    }

    fn set_answer(&self, bytes: Vec<u8>) {
        *self.answer.lock().unwrap() = bytes;
    }
}

/// logind: the owner's locked session, a scripted `UnlockSession` result, a scripted re-read,
/// and what the notice board showed at the moment `UnlockSession` was called.
#[derive(Clone)]
struct Seat {
    uid: u32,
    unlock_result: Arc<Mutex<Result<(), LockFailure>>>,
    reread: Arc<Mutex<Option<Option<LogindSessionState>>>>,
    unlocked: Arc<Mutex<Vec<String>>>,
    board: Option<TapNoticeBoard>,
    seen_at_unlock: Arc<Mutex<Vec<TapNoticeRecord>>>,
    /// The last yes for each account, whether it held one at the call, and when that was.
    grants: Arc<Mutex<Option<UnlockGrants>>>,
    noted_at_unlock: Arc<AtomicBool>,
    called_at_ns: Arc<AtomicU64>,
}

impl Seat {
    fn new(uid: u32, board: Option<TapNoticeBoard>) -> Self {
        Self {
            uid,
            unlock_result: Arc::new(Mutex::new(Ok(()))),
            reread: Arc::new(Mutex::new(None)),
            unlocked: Arc::new(Mutex::new(Vec::new())),
            board,
            seen_at_unlock: Arc::new(Mutex::new(Vec::new())),
            grants: Arc::default(),
            noted_at_unlock: Arc::default(),
            called_at_ns: Arc::default(),
        }
    }

    fn state(&self) -> LogindSessionState {
        session("c7", self.uid, OWNER, true)
    }
}

impl TapSessions for Seat {
    async fn seat_lock(&self) -> Result<SeatLock, LockFailure> {
        Ok(SeatLock::Locked(self.state()))
    }

    async fn session(&self, _id: &SessionId) -> Result<Option<LogindSessionState>, LockFailure> {
        if let Some(scripted) = self.reread.lock().unwrap().clone() {
            return Ok(scripted);
        }
        Ok(Some(self.state()))
    }

    async fn unlock(&self, id: &SessionId) -> Result<(), LockFailure> {
        if let Some(grants) = self.grants.lock().unwrap().as_ref() {
            let now = soos_daemon::pipeline::current_boot_nanos().unwrap();
            self.called_at_ns.store(now, Ordering::SeqCst);
            let noted = grants.view(self.uid, now).is_some();
            self.noted_at_unlock.store(noted, Ordering::SeqCst);
            // Long enough that a time read after the call differs in milliseconds.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if let Some(board) = self.board.as_ref() {
            self.seen_at_unlock
                .lock()
                .unwrap()
                .push(board.view(self.uid));
        }
        self.unlocked.lock().unwrap().push(id.as_str().to_string());
        *self.unlock_result.lock().unwrap()
    }
}

fn near_gate() -> ProximityGate {
    let gate = ProximityGate::new(GateMode::Off, false, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    gate
}

fn on() -> ProximitySettings {
    ProximitySettings {
        tap_unlock: true,
        tap_unlock_user: Some(user(OWNER)),
        ..ProximitySettings::default()
    }
}

struct Rig {
    driver: TapUnlockDriver<PhoneGatt, Seat>,
    phone: PhoneGatt,
    seat: Seat,
    board: TapNoticeBoard,
    key: SigningKey,
}

fn rig_with(uid: u32, wired: bool, account: AccountState) -> Rig {
    let key = signing_key(3);
    let phone = PhoneGatt::default();
    let board = TapNoticeBoard::new();
    let seat = Seat::new(uid, Some(board.clone()));
    let driver = TapUnlockDriver::from_settings(
        &on(),
        device(&key),
        phone.clone(),
        seat.clone(),
        near_gate(),
        Arc::new(|| false),
        true,
        Arc::new(StaticAccountGuard(account)),
    )
    .expect("tap unlock on builds a driver");
    let driver = if wired {
        driver.with_notice_board(board.clone())
    } else {
        driver
    };
    Rig {
        driver,
        phone,
        seat,
        board,
        key,
    }
}

fn rig() -> Rig {
    rig_with(OWNER_UID, true, AccountState::Usable)
}

/// Issues a challenge at `at_ms` and makes the phone serve the owner's signed answer.
async fn tap(r: &mut Rig, at_ms: u64) {
    assert_eq!(r.driver.step(T0 + at_ms, at_ms).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
}

/// PTN7: an accepted tap that unlocks records exactly one notice of the unlocked account: the
/// count, the PC time of the step and the fingerprint of the paired phone. The same answer
/// served again adds nothing; the next accepted tap adds one.
#[tokio::test]
async fn test_ptn7_unlock_records_one_notice() {
    let mut r = rig();
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());
    tap(&mut r, 0).await;
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
    let first = TapNoticeRecord {
        sequence: 1,
        last_unix_ms: T0 + 1_500,
        phone: PHONE,
    };
    assert_eq!(r.board.view(OWNER_UID), first);
    assert_eq!(r.board.view(OWNER_UID + 1), TapNoticeRecord::default());

    // The phone still serves the same answer: a duplicate, no second unlock, no second notice.
    let later = 1_500 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    let step = r.driver.step(T0 + later, later).await;
    assert!(
        matches!(step, TapStep::Issued | TapStep::Waiting),
        "{step:?}"
    );
    assert_eq!(r.board.view(OWNER_UID), first);
    assert_eq!(r.seat.unlocked.lock().unwrap().len(), 1);

    // A second accepted tap, later.
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
    let second_at = later + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(
        r.driver.step(T0 + second_at, second_at).await,
        TapStep::Unlocked
    );
    assert_eq!(
        r.board.view(OWNER_UID),
        TapNoticeRecord {
            sequence: 2,
            last_unix_ms: T0 + second_at,
            phone: PHONE,
        }
    );
}

/// PTN7: the record is written after the `UnlockSession` call returned, never before it: the
/// notice cannot delay or precede the unlock.
#[tokio::test]
async fn test_ptn7_record_follows_the_unlock_call() {
    let mut r = rig();
    tap(&mut r, 0).await;
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
    assert_eq!(
        *r.seat.seen_at_unlock.lock().unwrap(),
        vec![TapNoticeRecord::default()],
        "nothing was recorded when UnlockSession was called"
    );
    assert_eq!(r.board.view(OWNER_UID).sequence, 1);
}

/// PTN7: an answer that does not lead to `UnlockSession` records nothing: a forged signature,
/// an account the guard refuses, a session that changed before the unlock.
#[tokio::test]
async fn test_ptn7_refusals_record_nothing() {
    // A signature of another key over the right challenge, served with the paired key.
    let mut r = rig();
    assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    let forged: Signature = signing_key(9).sign(&challenge.signing_input());
    let answer = TapResponse::new(
        challenge,
        public(&r.key),
        ChallengeSignature::from_slice(&forged.to_bytes()).unwrap(),
    )
    .encode()
    .to_vec();
    r.phone.set_answer(answer);
    assert_eq!(
        r.driver.step(T0 + 1_500, 1_500).await,
        TapStep::Refused(TapRefusal::BadSignature)
    );
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());
    assert!(r.seat.unlocked.lock().unwrap().is_empty());

    // The account guard refuses after a valid answer.
    let mut r = rig_with(
        OWNER_UID,
        true,
        AccountState::Refused(AccountRefusal::Faillocked),
    );
    tap(&mut r, 0).await;
    assert_eq!(
        r.driver.step(T0 + 1_500, 1_500).await,
        TapStep::Refused(TapRefusal::AccountRefused)
    );
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());

    // The session vanished between the answer and the unlock.
    let mut r = rig();
    tap(&mut r, 0).await;
    *r.seat.reread.lock().unwrap() = Some(None);
    assert_eq!(
        r.driver.step(T0 + 1_500, 1_500).await,
        TapStep::Refused(TapRefusal::SessionChanged)
    );
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());
    assert!(r.seat.unlocked.lock().unwrap().is_empty());
}

/// PTN7: a timed-out `UnlockSession` may still have been executed by logind, so it is recorded
/// (the rule of an unconfirmed remote unlock); a refused or unavailable call is not. The step
/// result is the failure in every case.
#[tokio::test]
async fn test_ptn7_timeout_is_recorded_other_failures_are_not() {
    for (failure, recorded) in [
        (LockFailure::Timeout, true),
        (LockFailure::Refused, false),
        (LockFailure::Unavailable, false),
    ] {
        let mut r = rig();
        *r.seat.unlock_result.lock().unwrap() = Err(failure);
        tap(&mut r, 0).await;
        assert_eq!(
            r.driver.step(T0 + 1_500, 1_500).await,
            TapStep::UnlockFailed(failure)
        );
        assert_eq!(r.seat.unlocked.lock().unwrap().len(), 1, "one call");
        let expected = if recorded {
            TapNoticeRecord {
                sequence: 1,
                last_unix_ms: T0 + 1_500,
                phone: PHONE,
            }
        } else {
            TapNoticeRecord::default()
        };
        assert_eq!(r.board.view(OWNER_UID), expected, "{failure:?}");
    }
}

/// PTN7: without a board (what `from_settings` builds) the driver behaves as before and writes
/// nowhere.
#[tokio::test]
async fn test_ptn7_without_a_board_nothing_is_recorded() {
    let mut r = rig_with(OWNER_UID, false, AccountState::Usable);
    tap(&mut r, 0).await;
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
    assert_eq!(*r.seat.unlocked.lock().unwrap(), vec!["c7".to_string()]);
    assert_eq!(r.board.view(OWNER_UID), TapNoticeRecord::default());
}

/// PTN5 and PTN7 together: the board the driver writes is the board the dispatcher reads; the
/// unlocked account's own peer reads the record over the socket.
#[tokio::test]
async fn test_ptn7_dispatcher_serves_what_the_driver_recorded() {
    let mut r = rig_with(own_uid(), true, AccountState::Usable);
    let on = daemon(Some(r.board.clone()), None);
    assert_eq!(ask(&on, own_uid(), 1).await, NEUTRAL);
    tap(&mut r, 0).await;
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
    assert_eq!(
        ask(&on, own_uid(), 2).await,
        Reply::Notice(TapNoticeRecord {
            sequence: 1,
            last_unix_ms: T0 + 1_500,
            phone: PHONE,
        })
    );
}

/// ACT11 (GitHub #921): a tap that opened the PC, or that may have, is noted for the unlocked
/// account only once `UnlockSession` returned, with a time read before the call. A call that did
/// not reach logind notes nothing.
#[tokio::test]
async fn test_act11_a_tap_is_noted_after_the_unlock_call() {
    for (result, noted) in [
        (Ok(()), true),
        (Err(LockFailure::Timeout), true),
        (Err(LockFailure::Unavailable), false),
    ] {
        let mut r = rig();
        let grants = UnlockGrants::default();
        r.driver = r.driver.with_unlock_grants(grants.clone());
        *r.seat.unlock_result.lock().unwrap() = result;
        *r.seat.grants.lock().unwrap() = Some(grants.clone());
        tap(&mut r, 0).await;
        r.driver.step(T0 + 1_500, 1_500).await;
        assert_eq!(r.seat.unlocked.lock().unwrap().len(), 1);

        let now = soos_daemon::pipeline::current_boot_nanos().unwrap();
        let called_at_ms = r.seat.called_at_ns.load(Ordering::SeqCst) / 1_000_000;
        assert!(!r.seat.noted_at_unlock.load(Ordering::SeqCst), "too early");
        let grant = grants.view(OWNER_UID, now);
        assert_eq!(grant.is_some(), noted, "{result:?}");
        if let Some(grant) = grant {
            assert_eq!(grant.method, UnlockMethod::Tap);
            assert!(grant.boot_ms <= called_at_ms, "read before the call");
        }
        assert_eq!(grants.view(OWNER_UID + 1, now), None);
    }
}
