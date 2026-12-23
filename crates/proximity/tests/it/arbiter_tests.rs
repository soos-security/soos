//! The rate limit shared by the tap unlock and the remote unlock (GitHub #684, owner decision of
//! 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired
//! Phone" item (16); matrix PTS2–PTS4).
//!
//! - PTS2: the pure arbiter: the 2 s interval is shared both ways, the tap lockout refuses the
//!   remote unlock of the same account until it ends, other accounts are untouched, a time from
//!   the future is refused, the table is bounded, and remote permits never lock anything out.
//! - PTS3: `TapUnlock::note_external_attempt` makes `verify` answer `RateLimited` within the
//!   interval without consuming the answer, which passes once the interval is over.
//! - PTS4: the tap limiter accessors the daemon mirrors into the arbiter.

use std::cell::RefCell;

use soos_proximity::{
    ChallengeSignature, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, PcId,
    ProximityChallenge, ProximityState, RemoteGate, SignatureVerifier, TapContext, TapRefusal,
    TapResponse, TapUnlock, UnlockArbiter, MAX_ARBITER_UIDS, MAX_TAP_UNLOCK_IN_FLIGHT_MS,
    MIN_TAP_ATTEMPT_INTERVAL_MS, PUBLIC_KEY_LEN, SIGNATURE_LEN, TAP_LOCKOUT_AFTER_FAILURES,
    TAP_LOCKOUT_MS,
};

const T0: u64 = 1_800_000_000_000;
const OWNER: u32 = 1000;
const OTHER: u32 = 1001;
const M0: u64 = 50_000;

struct Scripted {
    valid: bool,
    calls: RefCell<usize>,
}

impl Scripted {
    fn new(valid: bool) -> Self {
        Self {
            valid,
            calls: RefCell::new(0),
        }
    }
}

impl SignatureVerifier for Scripted {
    fn verify(
        &self,
        _key: &DevicePublicKey,
        _message: &[u8],
        _signature: &ChallengeSignature,
    ) -> bool {
        *self.calls.borrow_mut() += 1;
        self.valid
    }
}

fn key(tag: u8) -> DevicePublicKey {
    let mut bytes = [tag; PUBLIC_KEY_LEN];
    bytes[0] = 0x04;
    DevicePublicKey::from_sec1_uncompressed(&bytes).unwrap()
}

fn tap() -> TapUnlock {
    TapUnlock::new(
        PcId::from_bytes([7; 16]),
        PairedDevice::new(
            DeviceId::from_bytes([9; 16]),
            IdentityAddress::parse("C0:11:22:33:44:55").unwrap(),
            key(1),
        ),
    )
}

fn open() -> TapContext {
    TapContext {
        enabled: true,
        owner_set: true,
        lost_mode: false,
        remote_unlock_allowed: true,
        session_locked: true,
        state: ProximityState::Near,
    }
}

fn answer(challenge: &ProximityChallenge) -> Vec<u8> {
    TapResponse::new(
        *challenge,
        key(1),
        ChallengeSignature::from_slice(&[0x5a; SIGNATURE_LEN]).unwrap(),
    )
    .encode()
    .to_vec()
}

/// PTS2: a fresh arbiter is open; a remote permit is recorded and refuses the next one of the
/// same account for 2 s; another account is independent.
#[test]
fn test_pts2_remote_permits_share_the_interval() {
    let mut arbiter = UnlockArbiter::new();
    assert_eq!(arbiter.last_remote_permit(OWNER), None);
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::Open);
    assert_eq!(arbiter.last_remote_permit(OWNER), Some(M0));
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MIN_TAP_ATTEMPT_INTERVAL_MS - 1),
        RemoteGate::RateLimited
    );
    // A refusal records nothing.
    assert_eq!(arbiter.last_remote_permit(OWNER), Some(M0));
    assert_eq!(arbiter.remote_permit(OTHER, M0 + 1), RemoteGate::Open);
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MIN_TAP_ATTEMPT_INTERVAL_MS),
        RemoteGate::Open
    );
    assert_eq!(
        arbiter.last_remote_permit(OWNER),
        Some(M0 + MIN_TAP_ATTEMPT_INTERVAL_MS)
    );
}

/// PTS2: a tap attempt of the owner refuses the owner's remote unlock for 2 s, not another
/// account's.
#[test]
fn test_pts2_tap_attempt_rate_limits_the_remote_unlock() {
    let mut arbiter = UnlockArbiter::new();
    arbiter.note_tap(OWNER, Some(M0), None);
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::RateLimited);
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MIN_TAP_ATTEMPT_INTERVAL_MS - 1),
        RemoteGate::RateLimited
    );
    assert_eq!(arbiter.remote_permit(OTHER, M0 + 10), RemoteGate::Open);
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MIN_TAP_ATTEMPT_INTERVAL_MS),
        RemoteGate::Open
    );
}

/// PTS2: a tap lockout of the owner refuses the owner's remote unlock until it ends, before the
/// interval; another account is untouched; the end of the lockout opens it again.
#[test]
fn test_pts2_tap_lockout_refuses_the_remote_unlock() {
    let mut arbiter = UnlockArbiter::new();
    let until = M0 + TAP_LOCKOUT_MS;
    arbiter.note_tap(OWNER, Some(M0), Some(until));
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::LockedOut);
    assert_eq!(
        arbiter.remote_permit(OWNER, until - 1),
        RemoteGate::LockedOut
    );
    assert_eq!(arbiter.remote_permit(OTHER, M0 + 5), RemoteGate::Open);
    assert_eq!(
        arbiter.last_remote_permit(OWNER),
        None,
        "no permit recorded"
    );
    assert_eq!(arbiter.remote_permit(OWNER, until), RemoteGate::Open);
}

/// PTS2: a time before the newest attempt (the dispatcher read its clock before the driver) is
/// refused, never wrapped into a permit.
#[test]
fn test_pts2_time_from_the_future_is_refused() {
    let mut arbiter = UnlockArbiter::new();
    arbiter.note_tap(OWNER, Some(M0 + 500), None);
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::RateLimited);
    let mut arbiter = UnlockArbiter::new();
    assert_eq!(arbiter.remote_permit(OWNER, M0 + 500), RemoteGate::Open);
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::RateLimited);
}

/// PTS2: the remote permit table keeps at most `MAX_ARBITER_UIDS` fresh accounts: a new account
/// beyond it is refused (never another account's fresh entry evicted); stale entries go first.
#[test]
fn test_pts2_table_is_bounded() {
    let mut arbiter = UnlockArbiter::new();
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::Open);
    for i in 1..u32::try_from(MAX_ARBITER_UIDS).unwrap() {
        assert_eq!(arbiter.remote_permit(2000 + i, M0 + 1), RemoteGate::Open);
    }
    assert_eq!(arbiter.remote_permit(3000, M0 + 2), RemoteGate::RateLimited);
    assert_eq!(
        arbiter.last_remote_permit(OWNER),
        Some(M0),
        "the owner's entry stays"
    );
    assert_eq!(arbiter.last_remote_permit(3000), None);
    let later = M0 + 1 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(arbiter.remote_permit(3000, later), RemoteGate::Open);
    assert_eq!(
        arbiter.last_remote_permit(OWNER),
        None,
        "stale entries went"
    );
    assert_eq!(arbiter.last_remote_permit(3000), Some(later));
}

/// PTS2: any number of remote permits never locks the tap path or the remote unlock out (a
/// remote caller's failures never reach the arbiter, and its permits are not failures).
#[test]
fn test_pts2_remote_permits_never_lock_out() {
    let mut arbiter = UnlockArbiter::new();
    for i in 0..100_u64 {
        let now = M0 + i * MIN_TAP_ATTEMPT_INTERVAL_MS;
        assert_eq!(arbiter.remote_permit(OWNER, now), RemoteGate::Open);
    }
    let mut t = tap();
    let mut now = M0 + 1_000_000;
    // The tap path stays usable: one external attempt only delays it.
    t.note_external_attempt(now);
    now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert!(!t.locked_out_at(now));
    let challenge = t.issue([3; 32], &open(), T0, now).unwrap();
    assert!(t
        .verify(&answer(&challenge), &open(), T0, now, &Scripted::new(true))
        .is_ok());
}

/// PTS3: an external attempt makes `verify` answer `RateLimited` for 2 s without consuming the
/// answer or calling the verifier; the same answer passes once the interval is over.
#[test]
fn test_pts3_external_attempt_delays_the_tap() {
    let mut t = tap();
    let challenge = t.issue([1; 32], &open(), T0, M0).unwrap();
    let bytes = answer(&challenge);
    t.note_external_attempt(M0 + 100);
    let verifier = Scripted::new(true);
    assert_eq!(
        t.verify(&bytes, &open(), T0 + 200, M0 + 200, &verifier),
        Err(TapRefusal::RateLimited)
    );
    assert_eq!(*verifier.calls.borrow(), 0, "nothing checked");
    assert_eq!(t.outstanding(), 1, "the challenge is still open");
    assert_eq!(t.consumed(), 0, "the answer is not consumed");
    assert_eq!(t.last_attempt_at(), Some(M0 + 100));
    let later = M0 + 100 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert!(t
        .verify(&bytes, &open(), T0 + 2_100, later, &verifier)
        .is_ok());
    assert_eq!(t.last_attempt_at(), Some(later));
}

/// PTS3: an external attempt never moves the last attempt backwards and never counts towards
/// the lockout.
#[test]
fn test_pts3_external_attempt_keeps_the_later_time() {
    let mut t = tap();
    t.note_external_attempt(M0 + 5_000);
    t.note_external_attempt(M0);
    assert_eq!(t.last_attempt_at(), Some(M0 + 5_000));
    assert_eq!(t.locked_until(), None);
    assert!(!t.locked_out_at(M0 + 5_000));
}

/// PTS4: `last_attempt_at` follows each verified attempt, `locked_until` is the end of the
/// lockout after `TAP_LOCKOUT_AFTER_FAILURES` suspicious answers.
#[test]
fn test_pts4_accessors_follow_the_limiter() {
    let mut t = tap();
    assert_eq!(t.last_attempt_at(), None);
    assert_eq!(t.locked_until(), None);
    let bad = Scripted::new(false);
    let mut now = M0;
    for i in 0..TAP_LOCKOUT_AFTER_FAILURES {
        let challenge = t
            .issue([u8::try_from(i).unwrap() + 1; 32], &open(), T0, now)
            .unwrap();
        assert_eq!(
            t.verify(&answer(&challenge), &open(), T0, now, &bad),
            Err(TapRefusal::BadSignature)
        );
        assert_eq!(t.last_attempt_at(), Some(now));
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    let last = now - MIN_TAP_ATTEMPT_INTERVAL_MS;
    assert_eq!(t.locked_until(), Some(last + TAP_LOCKOUT_MS));
    assert!(t.locked_out_at(last + TAP_LOCKOUT_MS - 1));
}

/// PTS4: `verify_tap` is the one step of the shared limit: a remote permit of the account refuses
/// its tap answer within the interval; a grant marks the unlock in flight, which refuses the
/// account's remote unlock until `end_tap_unlock`, whose time starts the interval; a driver that
/// never ends it stops counting after `MAX_TAP_UNLOCK_IN_FLIGHT_MS`.
#[test]
fn test_pts4_verify_tap_and_unlock_in_flight() {
    let mut arbiter = UnlockArbiter::new();
    let mut t = tap();
    let verifier = Scripted::new(true);
    assert_eq!(arbiter.remote_permit(OWNER, M0), RemoteGate::Open);
    let challenge = t.issue([1; 32], &open(), T0, M0).unwrap();
    assert_eq!(
        arbiter.verify_tap(
            &mut t,
            OWNER,
            &answer(&challenge),
            &open(),
            T0,
            M0 + 500,
            &verifier
        ),
        Err(TapRefusal::RateLimited)
    );
    // Another account's permit does not delay the owner's tap.
    let mut other = UnlockArbiter::new();
    assert_eq!(other.remote_permit(OTHER, M0), RemoteGate::Open);
    let mut t2 = tap();
    let c2 = t2.issue([2; 32], &open(), T0, M0).unwrap();
    assert!(other
        .verify_tap(
            &mut t2,
            OWNER,
            &answer(&c2),
            &open(),
            T0,
            M0 + 500,
            &verifier
        )
        .is_ok());

    let now = M0 + MIN_TAP_ATTEMPT_INTERVAL_MS;
    let challenge = t.issue([3; 32], &open(), T0 + 2_000, now).unwrap();
    assert!(arbiter
        .verify_tap(
            &mut t,
            OWNER,
            &answer(&challenge),
            &open(),
            T0 + 2_000,
            now,
            &verifier
        )
        .is_ok());
    // In flight: refused well past the interval of the verification.
    let unlock_returned = now + 6_000;
    assert_eq!(
        arbiter.remote_permit(OWNER, unlock_returned - 1),
        RemoteGate::RateLimited
    );
    assert_eq!(
        arbiter.remote_permit(OTHER, unlock_returned - 1),
        RemoteGate::Open
    );
    arbiter.end_tap_unlock(OWNER, unlock_returned);
    assert_eq!(
        arbiter.remote_permit(OWNER, unlock_returned + MIN_TAP_ATTEMPT_INTERVAL_MS - 1),
        RemoteGate::RateLimited
    );
    assert_eq!(
        arbiter.remote_permit(OWNER, unlock_returned + MIN_TAP_ATTEMPT_INTERVAL_MS),
        RemoteGate::Open
    );

    // A grant never ended stops counting after the bound.
    let mut arbiter = UnlockArbiter::new();
    let mut t = tap();
    let challenge = t.issue([4; 32], &open(), T0, M0).unwrap();
    assert!(arbiter
        .verify_tap(
            &mut t,
            OWNER,
            &answer(&challenge),
            &open(),
            T0,
            M0,
            &verifier
        )
        .is_ok());
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MAX_TAP_UNLOCK_IN_FLIGHT_MS - 1),
        RemoteGate::RateLimited
    );
    assert_eq!(
        arbiter.remote_permit(OWNER, M0 + MAX_TAP_UNLOCK_IN_FLIGHT_MS),
        RemoteGate::Open
    );
}

/// PTS4: `verify_tap` mirrors a lockout and a refused attempt like `note_tap`.
#[test]
fn test_pts4_verify_tap_mirrors_the_lockout() {
    let mut arbiter = UnlockArbiter::new();
    let mut t = tap();
    let bad = Scripted::new(false);
    let mut now = M0;
    for i in 0..TAP_LOCKOUT_AFTER_FAILURES {
        let challenge = t
            .issue([u8::try_from(i).unwrap() + 10; 32], &open(), T0, now)
            .unwrap();
        assert_eq!(
            arbiter.verify_tap(&mut t, OWNER, &answer(&challenge), &open(), T0, now, &bad),
            Err(TapRefusal::BadSignature)
        );
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert_eq!(arbiter.remote_permit(OWNER, now), RemoteGate::LockedOut);
    assert_eq!(arbiter.remote_permit(OTHER, now), RemoteGate::Open);
}
