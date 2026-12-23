//! The rate limit shared by the tap unlock and the remote unlock, daemon side (GitHub #684,
//! owner decision of 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed
//! Challenge From the Paired Phone" item (16); matrix PTS5–PTS7).
//!
//! `soos-remote` asks with `RequestKind::RemoteUnlockGate` right before `UnlockSession`, where
//! it asked with `RemoteUnlockPermit`. The daemon answers from `[hwkey] mode` first, then, only
//! with `[proximity] tap_unlock` on, from the shared `UnlockArbiterBoard` that the tap driver
//! mirrors its limiter into:
//!
//! - PTS5: tap unlock off (no board): exactly the answers of `RemoteUnlockPermit`, no interval;
//!   the key mode comes first; the `SO_PEERCRED` rule holds.
//! - PTS6: with the board: an interval between two permits of the same account, the tap lockout
//!   of that account answers `Unavailable`/`RateLimited`, another account is untouched.
//! - PTS7: the driver: a remote permit refuses the owner's tap answer within the interval; a tap
//!   attempt, a tap unlock in flight and a tap lockout reach the board.
//! - The permit kind `RemoteUnlockPermit` carries the same limit when the board exists, so a
//!   companion that asks with it cannot pass a tap lockout.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::{DispatcherConfig, ProximitySettings};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::current_monotonic_nanos;
use soos_daemon::presence::logind::{LogindSessionState, SessionId};
use soos_daemon::proximity::{
    BluezError, LockFailure, ProximityGate, SeatLock, TapSessions, TapStep, TapTransport,
    TapUnlockDriver, UnlockArbiterBoard,
};
use soos_hwkey::KeyMode;
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION, REQUEST_ID_LEN,
};
use soos_proximity::{
    AdapterHealth, ChallengeSignature, DeviceId, DevicePublicKey, GateMode, IdentityAddress,
    PairedDevice, PairingState, ProximityChallenge, ProximityState, RemoteGate, TapRefusal,
    TapResponse, CHALLENGE_LEN, MIN_TAP_ATTEMPT_INTERVAL_MS, TAP_LOCKOUT_AFTER_FAILURES,
    TAP_LOCKOUT_MS,
};

use crate::common::{session, user, StaticAccountGuard};
use soos_daemon::presence::account::AccountState;

// ---------------------------------------------------------------------------------------------
// Dispatcher
// ---------------------------------------------------------------------------------------------

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn now_ms() -> u64 {
    current_monotonic_nanos().unwrap() / 1_000_000
}

struct Daemon {
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn spawn_daemon(mode: Option<KeyMode>, board: Option<UnlockArbiterBoard>) -> Daemon {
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
    if let Some(mode) = mode {
        dispatcher = dispatcher.with_key_mode(mode);
    }
    if let Some(board) = board {
        dispatcher = dispatcher.with_unlock_arbiter(board);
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

async fn ask(daemon: &Daemon, kind: RequestKind, uid_hint: u32) -> (Verdict, ReasonClass) {
    let request = Request {
        version: CURRENT_VERSION,
        kind,
        request_id: [0x47; REQUEST_ID_LEN],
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

async fn gate(daemon: &Daemon, uid_hint: u32) -> (Verdict, ReasonClass) {
    ask(daemon, RequestKind::RemoteUnlockGate, uid_hint).await
}

const PERMITTED: (Verdict, ReasonClass) = (Verdict::Allow, ReasonClass::PolicyRefused);
const KEY_REQUIRED: (Verdict, ReasonClass) = (Verdict::Deny, ReasonClass::PolicyRefused);
const RATE_LIMITED: (Verdict, ReasonClass) = (Verdict::Deny, ReasonClass::RateLimited);
const LOCKED_OUT: (Verdict, ReasonClass) = (Verdict::Unavailable, ReasonClass::RateLimited);

/// PTS5: tap unlock off (no board): the answers of `RemoteUnlockPermit`, request after request
/// (no interval, exactly today's remote unlock); the key mode refuses.
#[tokio::test]
async fn test_pts5_tap_off_answers_like_the_permit() {
    for mode in [None, Some(KeyMode::Off), Some(KeyMode::Fallback)] {
        let daemon = spawn_daemon(mode, None);
        for _ in 0..3 {
            assert_eq!(gate(&daemon, own_uid()).await, PERMITTED, "{mode:?}");
            assert_eq!(
                ask(&daemon, RequestKind::RemoteUnlockPermit, own_uid()).await,
                PERMITTED
            );
        }
    }
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace] {
        let daemon = spawn_daemon(Some(mode), None);
        assert_eq!(gate(&daemon, own_uid()).await, KEY_REQUIRED, "{mode:?}");
    }
}

/// PTS5: the key mode is decided first, before the board: a locked-out tap path still answers
/// "key required" in a key mode, and the board records nothing.
#[tokio::test]
async fn test_pts5_key_mode_first() {
    let board = UnlockArbiterBoard::new();
    let now = now_ms();
    board.note_tap(own_uid(), Some(now), Some(now + TAP_LOCKOUT_MS));
    let daemon = spawn_daemon(Some(KeyMode::KeyOnly), Some(board.clone()));
    assert_eq!(gate(&daemon, own_uid()).await, KEY_REQUIRED);
    assert_eq!(board.last_remote_permit(own_uid()), Some(None));
}

/// PTS5: an unprivileged peer may ask only for its own UID.
#[tokio::test]
async fn test_pts5_gate_for_another_uid_is_refused() {
    let uid = own_uid();
    if uid == 0 {
        return;
    }
    for board in [None, Some(UnlockArbiterBoard::new())] {
        let (verdict, reason) = gate(&spawn_daemon(None, board), uid.wrapping_add(1)).await;
        assert_eq!(verdict, Verdict::ProtocolError);
        assert_eq!(reason, ReasonClass::UidMismatch);
    }
}

/// PTS6: with the board, a permit is recorded and the next one of the same account within the
/// interval is refused, whichever permit kind asks.
#[tokio::test]
async fn test_pts6_interval_between_permits() {
    let board = UnlockArbiterBoard::new();
    let daemon = spawn_daemon(None, Some(board.clone()));
    assert_eq!(gate(&daemon, own_uid()).await, PERMITTED);
    assert!(board.last_remote_permit(own_uid()).unwrap().is_some());
    assert_eq!(gate(&daemon, own_uid()).await, RATE_LIMITED);
    assert_eq!(
        ask(&daemon, RequestKind::RemoteUnlockPermit, own_uid()).await,
        RATE_LIMITED
    );

    let board = UnlockArbiterBoard::new();
    let daemon = spawn_daemon(None, Some(board.clone()));
    assert_eq!(
        ask(&daemon, RequestKind::RemoteUnlockPermit, own_uid()).await,
        PERMITTED
    );
    assert_eq!(gate(&daemon, own_uid()).await, RATE_LIMITED);
}

/// PTS6: the permit kind carries the tap lockout too (an older companion, or the fallback of a
/// closed connection, cannot pass it); the key mode still comes first.
#[tokio::test]
async fn test_pts6_permit_kind_carries_the_lockout() {
    let uid = own_uid();
    let board = UnlockArbiterBoard::new();
    let now = now_ms();
    board.note_tap(uid, Some(now), Some(now + TAP_LOCKOUT_MS));
    let daemon = spawn_daemon(Some(KeyMode::Fallback), Some(board.clone()));
    assert_eq!(
        ask(&daemon, RequestKind::RemoteUnlockPermit, uid).await,
        LOCKED_OUT
    );
    let daemon = spawn_daemon(Some(KeyMode::KeyAndFace), Some(board));
    assert_eq!(
        ask(&daemon, RequestKind::RemoteUnlockPermit, uid).await,
        KEY_REQUIRED
    );
}

/// PTS6: a tap attempt of the account refuses its remote unlock within the interval; the tap
/// lockout of the account refuses it with the lockout answer; a lockout or attempt of another
/// account does not.
#[tokio::test]
async fn test_pts6_tap_state_reaches_the_gate() {
    let uid = own_uid();
    let board = UnlockArbiterBoard::new();
    let daemon = spawn_daemon(None, Some(board.clone()));
    board.note_tap(uid, Some(now_ms()), None);
    assert_eq!(gate(&daemon, uid).await, RATE_LIMITED);

    let board = UnlockArbiterBoard::new();
    let daemon = spawn_daemon(Some(KeyMode::Off), Some(board.clone()));
    let now = now_ms();
    board.note_tap(uid, Some(now), Some(now + TAP_LOCKOUT_MS));
    assert_eq!(gate(&daemon, uid).await, LOCKED_OUT);
    assert_eq!(gate(&daemon, uid).await, LOCKED_OUT);
    assert_eq!(board.last_remote_permit(uid), Some(None));

    let board = UnlockArbiterBoard::new();
    let daemon = spawn_daemon(None, Some(board.clone()));
    let now = now_ms();
    board.note_tap(uid.wrapping_add(1), Some(now), Some(now + TAP_LOCKOUT_MS));
    assert_eq!(gate(&daemon, uid).await, PERMITTED);
}

/// PTS6: the board itself (the daemon side of the pure arbiter).
#[test]
fn test_pts6_board_wraps_the_arbiter() {
    let board = UnlockArbiterBoard::new();
    assert_eq!(board.remote_permit(1000, 10_000), Some(RemoteGate::Open));
    assert_eq!(board.last_remote_permit(1000), Some(Some(10_000)));
    let clone = board.clone();
    assert_eq!(
        clone.remote_permit(1000, 10_001),
        Some(RemoteGate::RateLimited)
    );
    clone.note_tap(1000, Some(20_000), Some(20_000 + TAP_LOCKOUT_MS));
    assert_eq!(
        board.remote_permit(1000, 30_000),
        Some(RemoteGate::LockedOut)
    );
}

// ---------------------------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------------------------

const T0: u64 = 1_800_000_000_000;
const OWNER: &str = "owner";
const OWNER_UID: u32 = 1000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn public(key: &SigningKey) -> DevicePublicKey {
    let point = key.verifying_key().to_sec1_point(false);
    DevicePublicKey::from_sec1_uncompressed(point.as_bytes()).unwrap()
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

#[derive(Clone)]
struct Seat {
    state: LogindSessionState,
    unlocked: Arc<Mutex<Vec<String>>>,
}

impl TapSessions for Seat {
    async fn seat_lock(&self) -> Result<SeatLock, LockFailure> {
        Ok(SeatLock::Locked(self.state.clone()))
    }

    async fn session(&self, _id: &SessionId) -> Result<Option<LogindSessionState>, LockFailure> {
        Ok(Some(self.state.clone()))
    }

    async fn unlock(&self, id: &SessionId) -> Result<(), LockFailure> {
        self.unlocked.lock().unwrap().push(id.as_str().to_string());
        Ok(())
    }
}

struct Rig {
    driver: TapUnlockDriver<PhoneGatt, Seat>,
    phone: PhoneGatt,
    seat: Seat,
    board: UnlockArbiterBoard,
    key: SigningKey,
}

fn rig() -> Rig {
    let key = signing_key(3);
    let phone = PhoneGatt::default();
    let seat = Seat {
        state: session("c7", OWNER_UID, OWNER, true),
        unlocked: Arc::new(Mutex::new(Vec::new())),
    };
    let gate = ProximityGate::new(GateMode::Off, false, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    let settings = ProximitySettings {
        tap_unlock: true,
        tap_unlock_user: Some(user(OWNER)),
        ..ProximitySettings::default()
    };
    let board = UnlockArbiterBoard::new();
    let driver = TapUnlockDriver::from_settings(
        &settings,
        PairedDevice::new(
            DeviceId::from_bytes([0xab; 16]),
            IdentityAddress::parse("C0:11:22:33:44:55").unwrap(),
            public(&key),
        ),
        phone.clone(),
        seat.clone(),
        gate,
        Arc::new(|| false),
        true,
        Arc::new(StaticAccountGuard(AccountState::Usable)),
    )
    .expect("tap unlock on builds a driver")
    .with_unlock_arbiter(board.clone());
    Rig {
        driver,
        phone,
        seat,
        board,
        key,
    }
}

/// PTS7: a remote permit of the owner refuses the owner's tap answer within the interval; the
/// phone serves an answer once, so the owner taps again, and that tap unlocks after it.
#[tokio::test]
async fn test_pts7_remote_permit_refuses_the_tap() {
    let mut r = rig();
    assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
    assert_eq!(
        r.board.remote_permit(OWNER_UID, 1_000),
        Some(RemoteGate::Open)
    );
    assert_eq!(
        r.driver.step(T0 + 1_500, 1_500).await,
        TapStep::Refused(TapRefusal::RateLimited)
    );
    assert!(r.seat.unlocked.lock().unwrap().is_empty());
    // The phone's answer was read once: the next read is empty and a new challenge goes out.
    r.phone.set_answer(Vec::new());
    assert_eq!(r.driver.step(T0 + 2_000, 2_000).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
    let later = 1_000 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(r.driver.step(T0 + later, later).await, TapStep::Unlocked);
    assert_eq!(r.seat.unlocked.lock().unwrap().len(), 1);
}

/// PTS7: a remote permit of another account does not delay the owner's tap.
#[tokio::test]
async fn test_pts7_other_account_does_not_delay_the_tap() {
    let mut r = rig();
    assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
    assert_eq!(
        r.board.remote_permit(OWNER_UID + 1, 1_000),
        Some(RemoteGate::Open)
    );
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
}

/// PTS7: a verified tap attempt reaches the board: the owner's remote unlock is refused within
/// the interval and permitted after it.
#[tokio::test]
async fn test_pts7_tap_attempt_reaches_the_board() {
    let mut r = rig();
    assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    r.phone.set_answer(sign(&r.key, &challenge));
    assert_eq!(r.driver.step(T0 + 500, 500).await, TapStep::Unlocked);
    assert_eq!(
        r.board
            .remote_permit(OWNER_UID, 500 + MIN_TAP_ATTEMPT_INTERVAL_MS - 1),
        Some(RemoteGate::RateLimited)
    );
    // The interval runs from the end of the `UnlockSession` call (500 plus the step's own
    // duration, well under a second here).
    assert_eq!(
        r.board
            .remote_permit(OWNER_UID, 500 + MIN_TAP_ATTEMPT_INTERVAL_MS + 1_000),
        Some(RemoteGate::Open)
    );
}

/// PTS7: the tap lockout reaches the board: after `TAP_LOCKOUT_AFTER_FAILURES` answers signed by
/// another key, the owner's remote unlock is locked out until the lockout ends; another account
/// is not.
#[tokio::test]
async fn test_pts7_tap_lockout_reaches_the_board() {
    let mut r = rig();
    let intruder = signing_key(9);
    let mut now = 0_u64;
    for _ in 0..TAP_LOCKOUT_AFTER_FAILURES {
        let step = r.driver.step(T0 + now, now).await;
        assert!(matches!(step, TapStep::Issued), "{step:?}");
        let challenge = r.phone.last_challenge();
        r.phone.set_answer(sign(&intruder, &challenge));
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
        assert_eq!(
            r.driver.step(T0 + now, now).await,
            TapStep::Refused(TapRefusal::UnpairedKey)
        );
        r.phone.set_answer(Vec::new());
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    let locked_at = now - MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert!(r.driver.tap().locked_out_at(now));
    assert_eq!(
        r.board.remote_permit(OWNER_UID, now + 60_000),
        Some(RemoteGate::LockedOut)
    );
    assert_eq!(
        r.board.remote_permit(OWNER_UID + 1, now),
        Some(RemoteGate::Open)
    );
    assert_eq!(
        r.board.remote_permit(OWNER_UID, locked_at + TAP_LOCKOUT_MS),
        Some(RemoteGate::Open)
    );
    assert!(r.seat.unlocked.lock().unwrap().is_empty());
}

/// PTS7: a granted tap counts as an unlock in flight until its `UnlockSession` call returned:
/// a remote permit of the owner asked meanwhile is refused, whatever the step clock said.
#[tokio::test]
async fn test_pts7_unlock_in_flight_refuses_the_remote_unlock() {
    struct HoldingSeat {
        inner: Seat,
        board: UnlockArbiterBoard,
        seen: Arc<Mutex<Option<Option<RemoteGate>>>>,
    }
    impl TapSessions for HoldingSeat {
        async fn seat_lock(&self) -> Result<SeatLock, LockFailure> {
            self.inner.seat_lock().await
        }
        async fn session(&self, id: &SessionId) -> Result<Option<LogindSessionState>, LockFailure> {
            self.inner.session(id).await
        }
        async fn unlock(&self, id: &SessionId) -> Result<(), LockFailure> {
            // A remote permit asked while the tap's UnlockSession runs, long after the step clock.
            *self.seen.lock().unwrap() = Some(self.board.remote_permit(OWNER_UID, 9_000));
            self.inner.unlock(id).await
        }
    }
    let key = signing_key(3);
    let phone = PhoneGatt::default();
    let board = UnlockArbiterBoard::new();
    let seen = Arc::new(Mutex::new(None));
    let seat = HoldingSeat {
        inner: Seat {
            state: session("c7", OWNER_UID, OWNER, true),
            unlocked: Arc::new(Mutex::new(Vec::new())),
        },
        board: board.clone(),
        seen: Arc::clone(&seen),
    };
    let gate = ProximityGate::new(GateMode::Off, false, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    let settings = ProximitySettings {
        tap_unlock: true,
        tap_unlock_user: Some(user(OWNER)),
        ..ProximitySettings::default()
    };
    let mut driver = TapUnlockDriver::from_settings(
        &settings,
        PairedDevice::new(
            DeviceId::from_bytes([0xab; 16]),
            IdentityAddress::parse("C0:11:22:33:44:55").unwrap(),
            public(&key),
        ),
        phone.clone(),
        seat,
        gate,
        Arc::new(|| false),
        true,
        Arc::new(StaticAccountGuard(AccountState::Usable)),
    )
    .unwrap()
    .with_unlock_arbiter(board.clone());
    assert_eq!(driver.step(T0, 0).await, TapStep::Issued);
    phone.set_answer(sign(&key, &phone.last_challenge()));
    assert_eq!(driver.step(T0 + 500, 500).await, TapStep::Unlocked);
    assert_eq!(*seen.lock().unwrap(), Some(Some(RemoteGate::RateLimited)));
    // Once the call returned, the interval runs from its end, not from the stale clock.
    assert_eq!(
        board.remote_permit(OWNER_UID, 9_000),
        Some(RemoteGate::Open),
        "the end time is the step clock plus the step's duration, far below 9 s here"
    );
}
