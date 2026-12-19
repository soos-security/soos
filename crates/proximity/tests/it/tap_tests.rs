//! Tap to unlock (GitHub #684; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the
//! Paired Phone"; matrix PTU1–PTU12). The signature check is a scripted [`SignatureVerifier`]
//! here; the real ECDSA P-256 check is covered in `soos-daemon` (PTU14).

use std::cell::RefCell;

use soos_proximity::{
    ChallengeSignature, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, PcId,
    ProximityChallenge, ProximityState, SignatureVerifier, TapContext, TapRefusal, TapResponse,
    TapUnlock, CHALLENGE_LEN, MAX_CONSUMED_NONCES, MAX_OUTSTANDING_CHALLENGES,
    MAX_WITHDRAWN_CHALLENGES, MIN_TAP_ATTEMPT_INTERVAL_MS, PUBLIC_KEY_LEN, RESPONSE_LEN,
    RESPONSE_MAGIC, SIGNATURE_LEN, SIGNING_DOMAIN, TAP_CHALLENGE_LIFETIME_MS,
    TAP_LOCKOUT_AFTER_FAILURES, TAP_LOCKOUT_MS,
};

const T0: u64 = 1_800_000_000_000;
const PC: [u8; 16] = [7; 16];

/// Accepts when `valid`, and records every message it was asked about.
struct Scripted {
    valid: bool,
    messages: RefCell<Vec<Vec<u8>>>,
}

impl Scripted {
    fn new(valid: bool) -> Self {
        Self {
            valid,
            messages: RefCell::new(Vec::new()),
        }
    }
}

impl SignatureVerifier for Scripted {
    fn verify(
        &self,
        _key: &DevicePublicKey,
        message: &[u8],
        _signature: &ChallengeSignature,
    ) -> bool {
        self.messages.borrow_mut().push(message.to_vec());
        self.valid
    }
}

fn key(tag: u8) -> DevicePublicKey {
    let mut bytes = [tag; PUBLIC_KEY_LEN];
    bytes[0] = 0x04;
    DevicePublicKey::from_sec1_uncompressed(&bytes).unwrap()
}

fn device() -> PairedDevice {
    PairedDevice::new(
        DeviceId::from_bytes([9; 16]),
        IdentityAddress::parse("C0:11:22:33:44:55").unwrap(),
        key(1),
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

fn tap() -> TapUnlock {
    TapUnlock::new(PcId::from_bytes(PC), device())
}

fn nonce(tag: u8) -> [u8; 32] {
    [tag; 32]
}

fn answer(challenge: &ProximityChallenge, signer: DevicePublicKey) -> Vec<u8> {
    TapResponse::new(
        *challenge,
        signer,
        ChallengeSignature::from_slice(&[0x5a; SIGNATURE_LEN]).unwrap(),
    )
    .encode()
    .to_vec()
}

/// PTU1: the response wire format round-trips; every malformed shape is `Malformed`; `Debug`
/// shows no key or signature.
#[test]
fn test_ptu1_response_format() {
    let mut t = tap();
    let challenge = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let bytes = answer(&challenge, key(1));
    assert_eq!(bytes.len(), RESPONSE_LEN);
    assert_eq!(
        RESPONSE_LEN,
        6 + 1 + CHALLENGE_LEN + PUBLIC_KEY_LEN + SIGNATURE_LEN
    );
    assert_eq!(&bytes[..6], &RESPONSE_MAGIC);
    let decoded = TapResponse::decode(&bytes).unwrap();
    assert_eq!(decoded.challenge(), &challenge);
    assert_eq!(decoded.public_key(), &key(1));
    assert_eq!(decoded.encode().to_vec(), bytes);

    let mut cases: Vec<Vec<u8>> = vec![Vec::new(), bytes[..RESPONSE_LEN - 1].to_vec()];
    let mut long = bytes.clone();
    long.push(0);
    cases.push(long);
    let mut magic = bytes.clone();
    magic[0] ^= 1;
    cases.push(magic);
    let mut version = bytes.clone();
    version[6] = 2;
    cases.push(version);
    let mut inner = bytes.clone();
    inner[7] ^= 1; // challenge magic
    cases.push(inner);
    let mut point = bytes.clone();
    point[7 + CHALLENGE_LEN] = 0x02; // compressed prefix
    cases.push(point);
    for case in cases {
        assert_eq!(TapResponse::decode(&case), Err(TapRefusal::Malformed));
    }

    let debug = format!("{decoded:?} {t:?}");
    assert!(!debug.contains("90, 90"), "no signature bytes: {debug}");
    assert!(!debug.contains("nonce"), "no nonce: {debug}");
}

/// PTU2: the context refuses in a fixed order (feature off, lost mode, key mode, session, `Near`);
/// a refused context issues nothing and forgets the open challenges.
#[test]
fn test_ptu2_context_refusals() {
    let cases = [
        (
            TapContext {
                enabled: false,
                ..open()
            },
            TapRefusal::FeatureOff,
        ),
        (
            TapContext {
                lost_mode: true,
                ..open()
            },
            TapRefusal::LostMode,
        ),
        (
            TapContext {
                remote_unlock_allowed: false,
                ..open()
            },
            TapRefusal::KeyRequired,
        ),
        (
            TapContext {
                session_locked: false,
                ..open()
            },
            TapRefusal::SessionNotLocked,
        ),
        (
            TapContext {
                state: ProximityState::Away,
                ..open()
            },
            TapRefusal::NotNear(ProximityState::Away),
        ),
        (
            TapContext {
                state: ProximityState::Uncertain,
                ..open()
            },
            TapRefusal::NotNear(ProximityState::Uncertain),
        ),
    ];
    for (context, refusal) in cases {
        assert_eq!(context.refusal(), Some(refusal));
        let mut t = tap();
        t.issue(nonce(1), &open(), T0, 0).unwrap();
        assert_eq!(t.outstanding(), 1);
        assert_eq!(t.issue(nonce(2), &context, T0, 0), Err(refusal));
        assert_eq!(
            t.outstanding(),
            0,
            "a refused context forgets open challenges"
        );
    }
    // Feature off wins over everything else.
    let all = TapContext {
        enabled: false,
        owner_set: false,
        lost_mode: true,
        remote_unlock_allowed: false,
        session_locked: false,
        state: ProximityState::Away,
    };
    assert_eq!(all.refusal(), Some(TapRefusal::FeatureOff));
    assert_eq!(
        TapContext {
            owner_set: false,
            lost_mode: true,
            ..open()
        }
        .refusal(),
        Some(TapRefusal::OwnerUnset),
        "no owner account refuses right after the feature switch"
    );
    assert_eq!(open().refusal(), None);
    assert_eq!(TapRefusal::FeatureOff.as_str(), "feature_off");
}

/// PTU3: a fresh signed answer of the paired key, `Near`, session locked: a grant naming the
/// device; the signed message is `SIGNING_DOMAIN || challenge`.
#[test]
fn test_ptu3_valid_tap_grants() {
    let mut t = tap();
    let challenge = t.issue(nonce(1), &open(), T0, 100).unwrap();
    assert_eq!(challenge.pc_id(), &PcId::from_bytes(PC));
    assert_eq!(
        challenge.expires_at_ms() - challenge.issued_at_ms(),
        TAP_CHALLENGE_LIFETIME_MS
    );
    let verifier = Scripted::new(true);
    let grant = t
        .verify(
            &answer(&challenge, key(1)),
            &open(),
            T0 + 1_000,
            1_100,
            &verifier,
        )
        .unwrap();
    assert_eq!(grant.device(), &DeviceId::from_bytes([9; 16]));
    let messages = verifier.messages.borrow();
    assert_eq!(messages.len(), 1);
    let mut expected = SIGNING_DOMAIN.to_vec();
    expected.extend_from_slice(&challenge.encode());
    assert_eq!(messages[0], expected);
    assert_eq!(t.outstanding(), 0);
    assert_eq!(t.consumed(), 1);
}

/// PTU4: replay of an answered challenge is refused, even after a grant and a new challenge.
#[test]
fn test_ptu4_replay_refused() {
    let mut t = tap();
    let first = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let old = answer(&first, key(1));
    let ok = Scripted::new(true);
    t.verify(&old, &open(), T0 + 10, 10, &ok).unwrap();
    let second = t.issue(nonce(2), &open(), T0 + 20, 20).unwrap();
    // A different answer in between, so the old one is not a mere duplicate read.
    assert_eq!(
        t.verify(&answer(&second, key(1)), &open(), T0 + 2_100, 2_100, &ok),
        Ok(t_grant())
    );
    assert_eq!(
        t.verify(&old, &open(), T0 + 4_200, 4_200, &ok),
        Err(TapRefusal::Replay)
    );
}

fn t_grant() -> soos_proximity::TapGrant {
    let mut t = tap();
    let c = t.issue(nonce(99), &open(), T0, 0).unwrap();
    t.verify(&answer(&c, key(1)), &open(), T0, 0, &Scripted::new(true))
        .unwrap()
}

/// PTU5: an answer signed by another key than the paired one is refused before the signature is
/// even checked.
#[test]
fn test_ptu5_unpaired_key_refused() {
    let mut t = tap();
    let challenge = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let verifier = Scripted::new(true);
    assert_eq!(
        t.verify(&answer(&challenge, key(2)), &open(), T0 + 10, 10, &verifier),
        Err(TapRefusal::UnpairedKey)
    );
    assert!(verifier.messages.borrow().is_empty());
}

/// PTU6: a signature that does not verify against the paired key is refused.
#[test]
fn test_ptu6_bad_signature_refused() {
    let mut t = tap();
    let challenge = t.issue(nonce(1), &open(), T0, 0).unwrap();
    assert_eq!(
        t.verify(
            &answer(&challenge, key(1)),
            &open(),
            T0 + 10,
            10,
            &Scripted::new(false)
        ),
        Err(TapRefusal::BadSignature)
    );
}

/// PTU7: a challenge expires on the PC wall clock and on the monotonic clock, whichever first.
#[test]
fn test_ptu7_expired_refused() {
    let ok = Scripted::new(true);
    // Wall clock past expiry.
    let mut t = tap();
    let c = t.issue(nonce(1), &open(), T0, 0).unwrap();
    assert_eq!(
        t.verify(
            &answer(&c, key(1)),
            &open(),
            T0 + TAP_CHALLENGE_LIFETIME_MS,
            10,
            &ok
        ),
        Err(TapRefusal::Expired)
    );
    // Wall clock stepped back (still "live" there) but the monotonic lifetime is over.
    let mut t = tap();
    let c = t.issue(nonce(1), &open(), T0, 0).unwrap();
    assert_eq!(
        t.verify(
            &answer(&c, key(1)),
            &open(),
            T0 + 1,
            TAP_CHALLENGE_LIFETIME_MS,
            &ok
        ),
        Err(TapRefusal::Expired)
    );
    // Wall clock before the issue time.
    let mut t = tap();
    let c = t.issue(nonce(1), &open(), T0, 0).unwrap();
    assert_eq!(
        t.verify(&answer(&c, key(1)), &open(), T0 - 1, 10, &ok),
        Err(TapRefusal::Expired)
    );
}

/// PTU8: a challenge naming another PC id is refused.
#[test]
fn test_ptu8_wrong_pc_id_refused() {
    let mut t = tap();
    let mine = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let foreign = ProximityChallenge::new(
        *mine.nonce(),
        PcId::from_bytes([8; 16]),
        mine.issued_at_ms(),
        mine.expires_at_ms(),
    )
    .unwrap();
    assert_eq!(
        t.verify(
            &answer(&foreign, key(1)),
            &open(),
            T0 + 10,
            10,
            &Scripted::new(true)
        ),
        Err(TapRefusal::WrongPcId)
    );
}

/// PTU9: a challenge never issued here, or an issued nonce with altered times, is refused; the
/// altered one burns the nonce.
#[test]
fn test_ptu9_unknown_challenge_refused() {
    let ok = Scripted::new(true);
    let mut t = tap();
    let mine = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let invented = ProximityChallenge::new(nonce(3), PcId::from_bytes(PC), T0, T0 + 1_000).unwrap();
    assert_eq!(
        t.verify(&answer(&invented, key(1)), &open(), T0 + 10, 10, &ok),
        Err(TapRefusal::UnknownChallenge)
    );
    let stretched = ProximityChallenge::new(
        *mine.nonce(),
        PcId::from_bytes(PC),
        mine.issued_at_ms() + 1,
        mine.expires_at_ms(),
    )
    .unwrap();
    assert_eq!(
        t.verify(&answer(&stretched, key(1)), &open(), T0 + 2_100, 2_100, &ok),
        Err(TapRefusal::UnknownChallenge)
    );
    assert_eq!(
        t.verify(&answer(&mine, key(1)), &open(), T0 + 4_200, 4_200, &ok),
        Err(TapRefusal::Replay),
        "the nonce was consumed by the altered attempt"
    );
}

/// PTU10: attempts closer than `MIN_TAP_ATTEMPT_INTERVAL_MS` are rate-limited; the same answer
/// read again is a `Duplicate`, never an attempt.
#[test]
fn test_ptu10_rate_limit_and_duplicate() {
    let ok = Scripted::new(true);
    let mut t = tap();
    let a = t.issue(nonce(1), &open(), T0, 0).unwrap();
    let b = t.issue(nonce(2), &open(), T0, 0).unwrap();
    let first = answer(&a, key(1));
    assert_eq!(
        t.verify(&first, &open(), T0 + 10, 10, &Scripted::new(false)),
        Err(TapRefusal::BadSignature)
    );
    assert_eq!(
        t.verify(&first, &open(), T0 + 20, 20, &ok),
        Err(TapRefusal::Duplicate)
    );
    assert_eq!(
        t.verify(
            &answer(&b, key(1)),
            &open(),
            T0 + 10 + MIN_TAP_ATTEMPT_INTERVAL_MS - 1,
            10 + MIN_TAP_ATTEMPT_INTERVAL_MS - 1,
            &ok
        ),
        Err(TapRefusal::RateLimited)
    );
    assert!(t
        .verify(
            &answer(&b, key(1)),
            &open(),
            T0 + 10 + MIN_TAP_ATTEMPT_INTERVAL_MS,
            10 + MIN_TAP_ATTEMPT_INTERVAL_MS,
            &ok
        )
        .is_ok());
}

/// PTU11: `TAP_LOCKOUT_AFTER_FAILURES` suspicious refusals lock the path out for
/// `TAP_LOCKOUT_MS` (issue and verify); an expired honest tap does not count; a grant resets.
#[test]
fn test_ptu11_lockout() {
    let bad = Scripted::new(false);
    let ok = Scripted::new(true);
    let mut t = tap();
    let mut now = 0_u64;
    for i in 0..TAP_LOCKOUT_AFTER_FAILURES {
        let c = t
            .issue(nonce(10 + i as u8), &open(), T0 + now, now)
            .unwrap();
        assert_eq!(
            t.verify(&answer(&c, key(1)), &open(), T0 + now, now, &bad),
            Err(TapRefusal::BadSignature)
        );
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert!(t.locked_out_at(now));
    assert_eq!(t.outstanding(), 0);
    assert_eq!(
        t.issue(nonce(50), &open(), T0 + now, now),
        Err(TapRefusal::LockedOut)
    );
    let until = now - MIN_TAP_ATTEMPT_INTERVAL_MS + TAP_LOCKOUT_MS;
    assert!(t.locked_out_at(until - 1));
    assert!(!t.locked_out_at(until));
    let c = t.issue(nonce(51), &open(), T0 + until, until).unwrap();
    assert!(t
        .verify(&answer(&c, key(1)), &open(), T0 + until, until, &ok)
        .is_ok());

    // Expired answers never lock out.
    let mut t = tap();
    let mut now = 0_u64;
    for i in 0..(TAP_LOCKOUT_AFTER_FAILURES * 2) {
        let c = t
            .issue(nonce(10 + i as u8), &open(), T0 + now, now)
            .unwrap();
        let late = now + TAP_CHALLENGE_LIFETIME_MS;
        assert_eq!(
            t.verify(&answer(&c, key(1)), &open(), T0 + late, late, &ok),
            Err(TapRefusal::Expired)
        );
        now = late + MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert!(!t.locked_out_at(now));
    assert!(TapRefusal::BadSignature.is_suspicious());
    assert!(!TapRefusal::Expired.is_suspicious());
    assert!(!TapRefusal::Duplicate.is_suspicious());
}

/// PTU12: bounded memory (open challenges, answered nonces); an all-zero nonce is never issued.
#[test]
fn test_ptu12_bounds_and_zero_nonce() {
    let mut t = tap();
    assert_eq!(t.issue([0; 32], &open(), T0, 0), Err(TapRefusal::ZeroNonce));
    let first = t.issue(nonce(1), &open(), T0, 0).unwrap();
    for i in 2..=(MAX_OUTSTANDING_CHALLENGES as u8 + 3) {
        t.issue(nonce(i), &open(), T0, 0).unwrap();
    }
    assert_eq!(t.outstanding(), MAX_OUTSTANDING_CHALLENGES);
    assert_eq!(
        t.verify(
            &answer(&first, key(1)),
            &open(),
            T0 + 1,
            1,
            &Scripted::new(true)
        ),
        Err(TapRefusal::Withdrawn),
        "the oldest open challenge was withdrawn by the PC itself"
    );

    let ok = Scripted::new(true);
    let mut t = tap();
    let mut now = 0_u64;
    for i in 0..(MAX_CONSUMED_NONCES + 10) {
        let mut n = [0_u8; 32];
        n[..8].copy_from_slice(&(i as u64 + 1).to_be_bytes());
        let c = t.issue(n, &open(), T0 + now, now).unwrap();
        t.verify(&answer(&c, key(1)), &open(), T0 + now, now, &ok)
            .unwrap();
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert_eq!(t.consumed(), MAX_CONSUMED_NONCES);
}

/// PTU13 (acceptance criterion of #684): a valid signature while the phone is `Away` or
/// `Uncertain`, while lost mode is armed, while the key mode requires the key, or while the
/// session is not locked never grants.
#[test]
fn test_ptu13_valid_signature_refused_by_context() {
    let ok = Scripted::new(true);
    for (context, refusal) in [
        (
            TapContext {
                state: ProximityState::Away,
                ..open()
            },
            TapRefusal::NotNear(ProximityState::Away),
        ),
        (
            TapContext {
                state: ProximityState::Uncertain,
                ..open()
            },
            TapRefusal::NotNear(ProximityState::Uncertain),
        ),
        (
            TapContext {
                lost_mode: true,
                ..open()
            },
            TapRefusal::LostMode,
        ),
        (
            TapContext {
                remote_unlock_allowed: false,
                ..open()
            },
            TapRefusal::KeyRequired,
        ),
        (
            TapContext {
                session_locked: false,
                ..open()
            },
            TapRefusal::SessionNotLocked,
        ),
        (
            TapContext {
                enabled: false,
                ..open()
            },
            TapRefusal::FeatureOff,
        ),
    ] {
        let mut t = tap();
        let c = t.issue(nonce(1), &open(), T0, 0).unwrap();
        assert_eq!(
            t.verify(&answer(&c, key(1)), &context, T0 + 10, 10, &ok),
            Err(refusal)
        );
        assert!(ok.messages.borrow().is_empty(), "no signature was checked");
        assert_eq!(t.outstanding(), 0);
    }
}

/// PTU24 (review of #684): five honest answers to challenges this PC withdrew itself (a logind
/// failure or a one-tick `Uncertain` reset) never lock the owner out, while five answers to
/// challenges never issued (forged) still do; the withdrawn memory is bounded.
#[test]
fn test_ptu24_withdrawn_challenges_do_not_lock_out() {
    let ok = Scripted::new(true);
    let mut t = tap();
    let mut now = 0_u64;
    for i in 0..(TAP_LOCKOUT_AFTER_FAILURES * 2) {
        let c = t
            .issue(nonce(10 + i as u8), &open(), T0 + now, now)
            .unwrap();
        t.clear_outstanding(); // our own reset between the challenge and the tap
        assert_eq!(
            t.verify(&answer(&c, key(1)), &open(), T0 + now + 10, now + 10, &ok),
            Err(TapRefusal::Withdrawn)
        );
        // Answered once: the same withdrawn challenge again is a replay.
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert!(!t.locked_out_at(now), "flickers never lock the owner out");
    assert!(!TapRefusal::Withdrawn.is_suspicious());
    let c = t.issue(nonce(99), &open(), T0 + now, now).unwrap();
    assert!(t
        .verify(&answer(&c, key(1)), &open(), T0 + now + 10, now + 10, &ok)
        .is_ok());

    let mut t = tap();
    let mut now = 0_u64;
    for i in 0..TAP_LOCKOUT_AFTER_FAILURES {
        let forged = ProximityChallenge::new(
            nonce(40 + i as u8),
            PcId::from_bytes(PC),
            T0 + now,
            T0 + now + 1_000,
        )
        .unwrap();
        assert_eq!(
            t.verify(&answer(&forged, key(1)), &open(), T0 + now, now, &ok),
            Err(TapRefusal::UnknownChallenge)
        );
        now += MIN_TAP_ATTEMPT_INTERVAL_MS;
    }
    assert!(t.locked_out_at(now), "forged answers still lock out");

    // A withdrawn nonce with altered times is not honest: unknown, suspicious.
    let mut t = tap();
    let c = t.issue(nonce(1), &open(), T0, 0).unwrap();
    t.clear_outstanding();
    let altered =
        ProximityChallenge::new(*c.nonce(), PcId::from_bytes(PC), T0 + 1, T0 + 1_000).unwrap();
    assert_eq!(
        t.verify(&answer(&altered, key(1)), &open(), T0 + 10, 10, &ok),
        Err(TapRefusal::UnknownChallenge)
    );

    let mut t = tap();
    for i in 0..(MAX_WITHDRAWN_CHALLENGES + 8) {
        t.issue(nonce(1 + i as u8), &open(), T0, 0).unwrap();
        t.clear_outstanding();
    }
    assert_eq!(t.withdrawn(), MAX_WITHDRAWN_CHALLENGES);
}
