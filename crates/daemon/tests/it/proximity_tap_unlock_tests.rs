//! Contract tests of tap to unlock in `soos-daemon` (GitHub #684; ADR 2026-12-19 "Proximity Tap
//! Unlock: Signed Challenge From the Paired Phone"; matrix PTU14–PTU20, PTU25–PTU28).
//!
//! Nothing here talks to the system bus: the phone is the scripted [`PhoneGatt`] double, which
//! signs with a real P-256 key, and logind is the counting [`Seat`] double
//! (`AI/MOCK_STRATEGY.md` "Proximity Token Doubles").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use soos_daemon::config::{DaemonConfig, ProximitySettings};
use soos_daemon::presence::logind::{LogindSessionState, SessionId};
use soos_daemon::proximity::{
    random_nonce, random_pc_id, select_tap_session, BluezError, LockFailure, P256Verifier,
    ProximityGate, SeatLock, TapSessions, TapStep, TapTransport, TapUnlockDriver,
    TAP_ISSUE_INTERVAL_MS,
};
use soos_proximity::{
    AdapterHealth, ChallengeSignature, DeviceId, DevicePublicKey, GateMode, IdentityAddress,
    PairedDevice, PairingState, ProximityChallenge, ProximityState, SignatureVerifier, TapRefusal,
    TapResponse, CHALLENGE_LEN, MIN_TAP_ATTEMPT_INTERVAL_MS,
};

use crate::common::{bound_record, session, sid, user, StaticAccountGuard};
use soos_daemon::presence::account::{AccountRefusal, AccountState};

const T0: u64 = 1_800_000_000_000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn public(key: &SigningKey) -> DevicePublicKey {
    let point = key.verifying_key().to_sec1_point(false);
    DevicePublicKey::from_sec1_uncompressed(point.as_bytes()).unwrap()
}

fn device(key: &SigningKey) -> PairedDevice {
    PairedDevice::new(
        DeviceId::from_bytes([0xab; 16]),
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
    calls: Arc<AtomicUsize>,
}

impl TapTransport for PhoneGatt {
    async fn write_challenge(
        &self,
        _address: &IdentityAddress,
        challenge: &[u8; CHALLENGE_LEN],
    ) -> Result<(), BluezError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.written.lock().unwrap().push(*challenge);
        Ok(())
    }

    async fn read_answer(&self, _address: &IdentityAddress) -> Result<Vec<u8>, BluezError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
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

/// logind: a scripted seat lock, a scripted fresh re-read (defaults to the seat lock's
/// session) and a counter of `UnlockSession` calls.
#[derive(Clone)]
struct Seat {
    lock: Arc<Mutex<SeatLock>>,
    reread: Arc<Mutex<Option<Option<LogindSessionState>>>>,
    listed: Arc<AtomicUsize>,
    unlocked: Arc<Mutex<Vec<String>>>,
}

const OWNER: &str = "owner";
const OWNER_UID: u32 = 1000;

fn owner_session(locked: bool) -> LogindSessionState {
    session("c7", OWNER_UID, OWNER, locked)
}

impl Seat {
    fn locked() -> Self {
        Self::with(SeatLock::Locked(owner_session(true)))
    }

    fn with(lock: SeatLock) -> Self {
        Self {
            lock: Arc::new(Mutex::new(lock)),
            reread: Arc::new(Mutex::new(None)),
            listed: Arc::new(AtomicUsize::new(0)),
            unlocked: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl TapSessions for Seat {
    async fn seat_lock(&self) -> Result<SeatLock, LockFailure> {
        self.listed.fetch_add(1, Ordering::SeqCst);
        Ok(self.lock.lock().unwrap().clone())
    }

    async fn session(&self, _id: &SessionId) -> Result<Option<LogindSessionState>, LockFailure> {
        if let Some(scripted) = self.reread.lock().unwrap().clone() {
            return Ok(scripted);
        }
        Ok(match self.lock.lock().unwrap().clone() {
            SeatLock::Locked(state) => Some(state),
            _ => None,
        })
    }

    async fn unlock(&self, id: &SessionId) -> Result<(), LockFailure> {
        self.unlocked.lock().unwrap().push(id.as_str().to_string());
        Ok(())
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

fn usable() -> Arc<StaticAccountGuard> {
    Arc::new(StaticAccountGuard(AccountState::Usable))
}

struct Rig {
    driver: TapUnlockDriver<PhoneGatt, Seat>,
    phone: PhoneGatt,
    seat: Seat,
    gate: ProximityGate,
    lost: Arc<AtomicBool>,
    key: SigningKey,
}

fn rig(remote_unlock_allowed: bool) -> Rig {
    rig_with(remote_unlock_allowed, &on(), Seat::locked(), usable())
}

fn rig_with(
    remote_unlock_allowed: bool,
    settings: &ProximitySettings,
    seat: Seat,
    guard: Arc<StaticAccountGuard>,
) -> Rig {
    let key = signing_key(3);
    let phone = PhoneGatt::default();
    let gate = near_gate();
    let lost = Arc::new(AtomicBool::new(false));
    let probe = Arc::clone(&lost);
    let driver = TapUnlockDriver::from_settings(
        settings,
        device(&key),
        phone.clone(),
        seat.clone(),
        gate.clone(),
        Arc::new(move || probe.load(Ordering::SeqCst)),
        remote_unlock_allowed,
        guard,
    )
    .expect("tap unlock on builds a driver");
    Rig {
        driver,
        phone,
        seat,
        gate,
        lost,
        key,
    }
}

/// PTU14: the production verifier checks ECDSA P-256 / SHA-256 over the raw `r || s` with the
/// paired key: a valid signature passes; another message, another key or garbage fails.
#[test]
fn test_ptu14_p256_verifier() {
    let key = signing_key(1);
    let other = signing_key(2);
    let challenge = ProximityChallenge::new(
        [5; 32],
        soos_proximity::PcId::from_bytes([1; 16]),
        T0,
        T0 + 1_000,
    )
    .unwrap();
    let message = challenge.signing_input();
    let signature: Signature = key.sign(&message);
    let raw = ChallengeSignature::from_slice(&signature.to_bytes()).unwrap();
    let verifier = P256Verifier;
    assert!(verifier.verify(&public(&key), &message, &raw));
    assert!(!verifier.verify(&public(&other), &message, &raw));
    let mut altered = message.clone();
    altered[40] ^= 1;
    assert!(!verifier.verify(&public(&key), &altered, &raw));
    assert!(!verifier.verify(
        &public(&key),
        &message,
        &ChallengeSignature::from_slice(&[0; 64]).unwrap()
    ));
    assert!(!verifier.verify(
        &public(&key),
        &message,
        &ChallengeSignature::from_slice(&[0xff; 64]).unwrap()
    ));
}

/// PTU15: off by default; with `tap_unlock` off no driver exists, so no challenge can be written
/// and no unlock path is reachable; the key parses, and a typo is refused.
#[test]
fn test_ptu15_off_by_default_nothing_reachable() {
    assert!(!ProximitySettings::default().tap_unlock);
    assert!(!ProximitySettings::default().enabled());
    let key = signing_key(3);
    let phone = PhoneGatt::default();
    let seat = Seat::locked();
    let driver = TapUnlockDriver::from_settings(
        &ProximitySettings::default(),
        device(&key),
        phone.clone(),
        seat.clone(),
        near_gate(),
        Arc::new(|| false),
        true,
        usable(),
    );
    assert!(driver.is_none(), "tap_unlock off builds nothing");
    assert_eq!(phone.calls.load(Ordering::SeqCst), 0);
    assert_eq!(seat.listed.load(Ordering::SeqCst), 0);

    let config = DaemonConfig::from_toml_str("[proximity]\ntap_unlock = true\n").unwrap();
    assert!(config.proximity.tap_unlock);
    assert!(config.proximity.enabled());
    let config = DaemonConfig::from_toml_str("[proximity]\n").unwrap();
    assert!(!config.proximity.tap_unlock);
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlok = true\n").is_err());
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlock = \"yes\"\n").is_err());
    assert_eq!(ProximitySettings::default().tap_unlock_user, None);
    let config = DaemonConfig::from_toml_str(
        "[proximity]\ntap_unlock = true\ntap_unlock_user = \"owner\"\n",
    )
    .unwrap();
    assert_eq!(config.proximity.tap_unlock_user, Some(user("owner")));
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlock_user = \"bad name\"\n").is_err());
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlock_user = 7\n").is_err());
}

/// PTU16: end to end with doubles: locked and near, a challenge is written; the owner's signed
/// answer unlocks exactly the candidate session once; the same answer read again unlocks
/// nothing more.
#[tokio::test]
async fn test_ptu16_tap_unlocks_once() {
    let mut r = rig(true);
    assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
    let challenge = r.phone.last_challenge();
    assert_eq!(challenge.expires_at_ms() - challenge.issued_at_ms(), 5_000);
    assert_ne!(challenge.nonce(), &[0; 32]);
    assert_eq!(r.driver.step(T0 + 1_000, 1_000).await, TapStep::Waiting);

    r.phone.set_answer(sign(&r.key, &challenge));
    assert_eq!(r.driver.step(T0 + 1_500, 1_500).await, TapStep::Unlocked);
    assert_eq!(*r.seat.unlocked.lock().unwrap(), vec!["c7".to_string()]);

    // The phone still serves the same answer: a duplicate, never a second unlock.
    let later = 1_500 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    let step = r.driver.step(T0 + later, later).await;
    assert!(
        matches!(step, TapStep::Issued | TapStep::Waiting),
        "{step:?}"
    );
    assert_eq!(r.seat.unlocked.lock().unwrap().len(), 1);
}

/// PTU17: away or uncertain, lost mode, a key mode requiring the key: no BlueZ or logind call
/// at all and nothing unlocked; a session not locked or ambiguous: no BlueZ call.
#[tokio::test]
async fn test_ptu17_context_refusals_make_no_call() {
    for state in [ProximityState::Away, ProximityState::Uncertain] {
        let mut r = rig(true);
        r.gate.update(state, AdapterHealth::Working);
        assert_eq!(
            r.driver.step(T0, 0).await,
            TapStep::Idle(TapRefusal::NotNear(state))
        );
        assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);
        assert_eq!(r.seat.listed.load(Ordering::SeqCst), 0);
    }
    let mut r = rig(true);
    r.lost.store(true, Ordering::SeqCst);
    assert_eq!(
        r.driver.step(T0, 0).await,
        TapStep::Idle(TapRefusal::LostMode)
    );
    assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);

    let mut r = rig(false);
    assert_eq!(
        r.driver.step(T0, 0).await,
        TapStep::Idle(TapRefusal::KeyRequired)
    );
    assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);
    assert_eq!(r.seat.listed.load(Ordering::SeqCst), 0);

    for lock in [SeatLock::NotLocked, SeatLock::Ambiguous] {
        let mut r = rig(true);
        *r.seat.lock.lock().unwrap() = lock;
        assert_eq!(
            r.driver.step(T0, 0).await,
            TapStep::Idle(TapRefusal::SessionNotLocked)
        );
        assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);
    }
}

/// PTU18: a valid answer is refused when the phone went away, lost mode was armed, or the
/// signer is not the paired key; nothing is unlocked and the refusal is typed.
#[tokio::test]
async fn test_ptu18_refused_answers_never_unlock() {
    // Away between the challenge and the answer.
    let mut r = rig(true);
    r.driver.step(T0, 0).await;
    let answer = sign(&r.key, &r.phone.last_challenge());
    r.phone.set_answer(answer);
    r.gate.update(ProximityState::Away, AdapterHealth::Working);
    assert_eq!(
        r.driver.step(T0 + 500, 500).await,
        TapStep::Idle(TapRefusal::NotNear(ProximityState::Away))
    );
    assert!(r.seat.unlocked.lock().unwrap().is_empty());

    // Signed by another key.
    let mut r = rig(true);
    r.driver.step(T0, 0).await;
    let stranger = signing_key(9);
    r.phone
        .set_answer(sign(&stranger, &r.phone.last_challenge()));
    assert_eq!(
        r.driver.step(T0 + 500, 500).await,
        TapStep::Refused(TapRefusal::UnpairedKey)
    );

    // Replay of an answer of an earlier challenge after it was used.
    let mut r = rig(true);
    r.driver.step(T0, 0).await;
    let old = sign(&r.key, &r.phone.last_challenge());
    r.phone.set_answer(old.clone());
    assert_eq!(r.driver.step(T0 + 500, 500).await, TapStep::Unlocked);
    r.phone.set_answer(Vec::new());
    let t = 500 + TAP_ISSUE_INTERVAL_MS;
    assert_eq!(r.driver.step(T0 + t, t).await, TapStep::Issued);
    let fresh = sign(&r.key, &r.phone.last_challenge());
    r.phone.set_answer(fresh);
    let t = t + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(r.driver.step(T0 + t, t).await, TapStep::Unlocked);
    r.phone.set_answer(old);
    let t = t + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(
        r.driver.step(T0 + t, t).await,
        TapStep::Refused(TapRefusal::Replay)
    );
    assert_eq!(r.seat.unlocked.lock().unwrap().len(), 2);

    // Expired.
    let mut r = rig(true);
    r.driver.step(T0, 0).await;
    r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
    assert_eq!(
        r.driver.step(T0 + 5_000, 5_000).await,
        TapStep::Refused(TapRefusal::Expired)
    );
    assert!(r.seat.unlocked.lock().unwrap().is_empty());
}

/// PTU19: the candidate session is exactly one local `user` seat session; several users, a
/// greeter only, a remote session only or none is ambiguous.
#[test]
fn test_ptu19_candidate_session() {
    let make = |id: &str, class: &str, remote: bool, locked: bool| LogindSessionState {
        id: sid(id),
        record: soos_daemon::session_policy::SessionRecord {
            class: Some(class.into()),
            remote: Some(remote),
            ..bound_record(1000)
        },
        locked,
        user_name: Some(user("owner")),
    };
    assert_eq!(
        select_tap_session(&[make("1", "user", false, true)]),
        SeatLock::Locked(make("1", "user", false, true))
    );
    assert_eq!(
        select_tap_session(&[
            make("1", "user", false, false),
            make("g", "greeter", false, true)
        ]),
        SeatLock::NotLocked
    );
    assert_eq!(select_tap_session(&[]), SeatLock::Ambiguous);
    assert_eq!(
        select_tap_session(&[make("g", "greeter", false, true)]),
        SeatLock::Ambiguous
    );
    assert_eq!(
        select_tap_session(&[make("r", "user", true, true)]),
        SeatLock::Ambiguous
    );
    assert_eq!(
        select_tap_session(&[
            make("1", "user", false, true),
            make("2", "user", false, true)
        ]),
        SeatLock::Ambiguous
    );
}

/// PTU20: nonces and the PC id come from the OS CSPRNG and are never all-zero.
#[test]
fn test_ptu20_random_sources() {
    let a = random_nonce().unwrap();
    let b = random_nonce().unwrap();
    assert_ne!(a, [0; 32]);
    assert_ne!(a, b);
    assert_ne!(random_pc_id().unwrap().as_bytes(), &[0; 16]);
}

/// PTU25 (review MAJOR): only the configured owner's session is ever unlocked. The lone locked
/// session of another user, or no `tap_unlock_user`, makes no BLE call and no `UnlockSession`.
#[tokio::test]
async fn test_ptu25_only_the_owner_session() {
    let stranger = SeatLock::Locked(session("c9", 1001, "guest", true));
    let mut r = rig_with(true, &on(), Seat::with(stranger), usable());
    for t in [0, 2_000, 4_000] {
        assert_eq!(
            r.driver.step(T0 + t, t).await,
            TapStep::Idle(TapRefusal::NotOwner)
        );
    }
    assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);
    assert!(r.seat.unlocked.lock().unwrap().is_empty());

    // A valid answer to an earlier challenge is not enough once the session is another user's.
    let mut r = rig(true);
    r.driver.step(T0, 0).await;
    r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
    *r.seat.lock.lock().unwrap() = SeatLock::Locked(session("c9", 1001, "guest", true));
    assert_eq!(
        r.driver.step(T0 + 500, 500).await,
        TapStep::Idle(TapRefusal::NotOwner)
    );
    assert!(r.seat.unlocked.lock().unwrap().is_empty());

    let unset = ProximitySettings {
        tap_unlock: true,
        ..ProximitySettings::default()
    };
    let mut r = rig_with(true, &unset, Seat::locked(), usable());
    assert_eq!(
        r.driver.step(T0, 0).await,
        TapStep::Idle(TapRefusal::OwnerUnset)
    );
    assert_eq!(r.phone.calls.load(Ordering::SeqCst), 0);
    assert_eq!(r.seat.listed.load(Ordering::SeqCst), 0);
}

/// PTU26 (review MINOR): the account guard of presence unlock applies: a locked, expired or
/// otherwise refused owner account never unlocks, even with a valid tap.
#[tokio::test]
async fn test_ptu26_account_guard() {
    for refusal in [
        AccountRefusal::AccountExpired,
        AccountRefusal::PasswordLocked,
        AccountRefusal::Faillocked,
    ] {
        let guard = Arc::new(StaticAccountGuard(AccountState::Refused(refusal)));
        let mut r = rig_with(true, &on(), Seat::locked(), guard);
        assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
        r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
        assert_eq!(
            r.driver.step(T0 + 500, 500).await,
            TapStep::Refused(TapRefusal::AccountRefused)
        );
        assert!(r.seat.unlocked.lock().unwrap().is_empty());
    }
}

/// PTU27 (review MINOR): logind is read again right before `UnlockSession`; a session that
/// vanished, was unlocked, or now belongs to another user or UID is not unlocked.
#[tokio::test]
async fn test_ptu27_session_reread_before_unlock() {
    for fresh in [
        None,
        Some(owner_session(false)),
        Some(session("c7", OWNER_UID, "guest", true)),
        Some(session("c7", 4242, OWNER, true)),
    ] {
        let mut r = rig(true);
        assert_eq!(r.driver.step(T0, 0).await, TapStep::Issued);
        r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
        *r.seat.reread.lock().unwrap() = Some(fresh.clone());
        assert_eq!(
            r.driver.step(T0 + 500, 500).await,
            TapStep::Refused(TapRefusal::SessionChanged),
            "{fresh:?}"
        );
        assert!(r.seat.unlocked.lock().unwrap().is_empty());
    }
}

/// PTU28 (review MINOR): a challenge withdrawn by our own reset (one-tick `Uncertain`) and then
/// answered is `Withdrawn`, never counted: five such flickers leave tap unlock usable.
#[tokio::test]
async fn test_ptu28_flickers_do_not_lock_out() {
    let mut r = rig(true);
    let mut t = 0_u64;
    for _ in 0..5 {
        assert_eq!(r.driver.step(T0 + t, t).await, TapStep::Issued);
        r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
        r.gate
            .update(ProximityState::Uncertain, AdapterHealth::Working);
        r.driver.step(T0 + t + 100, t + 100).await;
        r.gate.update(ProximityState::Near, AdapterHealth::Working);
        assert_eq!(
            r.driver.step(T0 + t + 200, t + 200).await,
            TapStep::Refused(TapRefusal::Withdrawn)
        );
        r.phone.set_answer(Vec::new());
        t += 2 * MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert!(!r.driver.tap().locked_out_at(t));
    assert_eq!(r.driver.step(T0 + t, t).await, TapStep::Issued);
    r.phone.set_answer(sign(&r.key, &r.phone.last_challenge()));
    let t = t + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(r.driver.step(T0 + t, t).await, TapStep::Unlocked);
}
