//! Contract test of the `IntruderDisarm` challenge pools of `soos-remote` (GitHub #743, architect
//! spec `AI/architect_spec_intruder_alarm.md` §1c.3; test contract §1c.8 test 36; matrix ITA22).
//!
//! The disarm purpose has its own pools with the bounds and bindings of `Ring`: a caller-bound
//! tailnet pool, an unbound tailnet pool and a per-session Funnel pool capped at
//! `MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`. Full pools of the other purposes never block it and
//! a full disarm pool never blocks them. A disarm challenge never validates as another purpose
//! and no other purpose validates as a disarm.
//!
//! Pure: every time is a `tokio::time::Instant` offset from one origin.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use tokio::time::Instant;

use soos_remote::challenge::{
    ChallengeBinding, ChallengeError, ChallengePurpose, ChallengeStore, Taken,
};
use soos_remote::config::TailscaleLogin;
use soos_remote::identity::{PathClass, TailnetCaller};
use soos_remote::{
    CHALLENGE_BYTES, MAX_ALLOWED_LOGINS, MAX_PENDING_CHALLENGES,
    MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES, MAX_PENDING_FUNNEL_RING_CHALLENGES,
    MAX_PENDING_TAILNET_CHALLENGES, MAX_WEB_SESSIONS,
};

use ChallengePurpose::{CameraView, IntruderDisarm, Login, LostMode, Ring, Unlock};
use PathClass::{Funnel, Tailnet};

fn bytes(n: u32) -> [u8; CHALLENGE_BYTES] {
    let mut out = [0u8; CHALLENGE_BYTES];
    out[..4].copy_from_slice(&n.to_be_bytes());
    out[31] = 0x7c;
    out
}

fn session(n: u8) -> ChallengeBinding {
    ChallengeBinding::WebSession([n; 32])
}

/// The allowed logins `user0@example.com` … and their tailnet callers.
fn callers() -> Vec<TailnetCaller> {
    let allowed: Vec<TailscaleLogin> = (0..MAX_ALLOWED_LOGINS)
        .map(|i| TailscaleLogin::parse(&format!("user{i}@example.com")).unwrap())
        .collect();
    allowed
        .iter()
        .map(|l| TailnetCaller::of(l, &allowed).expect("allowed login"))
        .collect()
}

fn caller(c: &[TailnetCaller], i: usize) -> ChallengeBinding {
    ChallengeBinding::Tailnet(c[i])
}

/// The observable profile of one purpose's pools: the result of every issue of a fixed script
/// (fill each pool past its bound, other bindings, wrong bindings) and the pending counts.
fn profile(purpose: ChallengePurpose) -> Vec<String> {
    let t0 = Instant::now();
    let c = callers();
    let mut store = ChallengeStore::new();
    let mut out = Vec::new();
    let mut n = 0u32;
    let mut issue = |store: &mut ChallengeStore, class, binding: ChallengeBinding| {
        n += 1;
        format!(
            "{:?}",
            store.issue(t0, class, purpose, binding, None, bytes(n))
        )
    };
    // Unbound tailnet pool.
    for _ in 0..=MAX_PENDING_CHALLENGES {
        out.push(issue(&mut store, Tailnet, ChallengeBinding::None));
    }
    // Caller-bound tailnet pool: each caller's share, then the whole pool.
    for i in 0..MAX_ALLOWED_LOGINS {
        for _ in 0..=MAX_PENDING_CHALLENGES {
            out.push(issue(&mut store, Tailnet, caller(&c, i)));
        }
    }
    // Per-session Funnel pool: each session's share, then the total cap.
    for s in 1..=(MAX_WEB_SESSIONS as u8 + 1) {
        for _ in 0..=MAX_PENDING_CHALLENGES {
            out.push(issue(&mut store, Funnel, session(s)));
        }
    }
    // Wrong bindings.
    for (class, binding) in [
        (Tailnet, session(1)),
        (Tailnet, ChallengeBinding::EnrollCode([3; 32])),
        (Funnel, ChallengeBinding::None),
        (Funnel, ChallengeBinding::EnrollCode([3; 32])),
        (Funnel, caller(&c, 0)),
    ] {
        out.push(issue(&mut store, class, binding));
    }
    out.push(format!(
        "pending tailnet={} funnel={}",
        store.pending(Tailnet, purpose),
        store.pending(Funnel, purpose)
    ));
    out
}

/// Test 36: the disarm pool constant (§1c.1).
#[test]
fn test_ita22_intruder_pool_constant() {
    assert_eq!(
        MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES,
        MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS
    );
    assert_eq!(MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES, 16);
    assert_eq!(
        MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES, MAX_PENDING_FUNNEL_RING_CHALLENGES,
        "same size as the ring pool, own pool"
    );
}

/// Test 36: the bounds and bindings of `IntruderDisarm` are identical to `Ring` over the three
/// `pool_of` arms (caller-bound tailnet, unbound tailnet, per-session Funnel), and they are the
/// explicit expected values (so a change of `Ring` cannot hide a wrong disarm pool).
#[test]
fn test_ita22_intruder_pools_mirror_ring() {
    let disarm = profile(IntruderDisarm);
    assert_eq!(disarm, profile(Ring), "IntruderDisarm pools mirror Ring");

    let ok = "Ok(0)".to_string();
    let full = "Err(PoolFull)".to_string();
    let mismatch = "Err(Mismatch)".to_string();
    let mut expected = Vec::new();
    // Unbound tailnet: MAX_PENDING_CHALLENGES, then full.
    expected.extend(std::iter::repeat_n(ok.clone(), MAX_PENDING_CHALLENGES));
    expected.push(full.clone());
    // Caller-bound tailnet: the unbound entries count in the same (class, purpose) pool, so
    // the pool total MAX_PENDING_TAILNET_CHALLENGES is reached after the per-caller shares.
    let mut in_pool = MAX_PENDING_CHALLENGES;
    for _ in 0..MAX_ALLOWED_LOGINS {
        for k in 0..=MAX_PENDING_CHALLENGES {
            if k < MAX_PENDING_CHALLENGES && in_pool < MAX_PENDING_TAILNET_CHALLENGES {
                expected.push(ok.clone());
                in_pool += 1;
            } else {
                expected.push(full.clone());
            }
        }
    }
    // Per session: MAX_PENDING_CHALLENGES each, then the total cap.
    let mut total = 0usize;
    for _ in 1..=(MAX_WEB_SESSIONS + 1) {
        for k in 0..=MAX_PENDING_CHALLENGES {
            if k < MAX_PENDING_CHALLENGES && total < MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES {
                expected.push(ok.clone());
                total += 1;
            } else {
                expected.push(full.clone());
            }
        }
    }
    expected.extend(std::iter::repeat_n(mismatch, 5));
    expected.push(format!(
        "pending tailnet={MAX_PENDING_TAILNET_CHALLENGES} funnel={MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES}"
    ));
    assert_eq!(disarm, expected, "IntruderDisarm pool bounds");
}

/// Fills the `(class, purpose)` pool of `binding` until it refuses.
fn fill(
    store: &mut ChallengeStore,
    t0: Instant,
    class: PathClass,
    purpose: ChallengePurpose,
    binding: &ChallengeBinding,
    base: u32,
) {
    for i in 0..64 {
        match store.issue(t0, class, purpose, binding.clone(), None, bytes(base + i)) {
            Ok(_) => {}
            Err(ChallengeError::PoolFull) => return,
            Err(err) => panic!("{purpose:?} {class:?}: {err:?}"),
        }
    }
    panic!("{purpose:?} {class:?} never filled");
}

/// Test 36 (independence): a full `Ring`, `Unlock` or `LostMode` pool, for a tailnet caller and
/// for a Funnel session, leaves `IntruderDisarm` issuable; a full `IntruderDisarm` pool leaves
/// each of them issuable.
#[test]
fn test_ita22_intruder_pools_are_independent() {
    let t0 = Instant::now();
    let c = callers();
    let me = caller(&c, 0);
    let web = session(1);
    for other in [Ring, Unlock, LostMode] {
        // The other purpose full → the disarm is still issuable.
        let mut store = ChallengeStore::new();
        fill(&mut store, t0, Tailnet, other, &me, 1_000);
        fill(&mut store, t0, Funnel, other, &web, 2_000);
        assert_eq!(
            store.issue(t0, Tailnet, IntruderDisarm, me.clone(), None, bytes(3_000)),
            Ok(0),
            "a full tailnet {other:?} pool leaves IntruderDisarm issuable"
        );
        assert_eq!(
            store.issue(t0, Funnel, IntruderDisarm, web.clone(), None, bytes(3_001)),
            Ok(0),
            "a full Funnel {other:?} pool leaves IntruderDisarm issuable"
        );

        // The disarm full → the other purpose is still issuable.
        let mut store = ChallengeStore::new();
        fill(&mut store, t0, Tailnet, IntruderDisarm, &me, 4_000);
        fill(&mut store, t0, Funnel, IntruderDisarm, &web, 5_000);
        assert!(
            store
                .issue(t0, Tailnet, other, me.clone(), None, bytes(6_000))
                .is_ok(),
            "a full tailnet IntruderDisarm pool leaves {other:?} issuable"
        );
        assert!(
            store
                .issue(t0, Funnel, other, web.clone(), None, bytes(6_001))
                .is_ok(),
            "a full Funnel IntruderDisarm pool leaves {other:?} issuable"
        );
    }
}

/// Test 35/36: an `IntruderDisarm` challenge never validates as another purpose (it cannot
/// unlock, ring, view the camera, arm lost mode or log in), and no other purpose validates as
/// `IntruderDisarm`; a confused entry is consumed. The nominal take is single use and bound to
/// its caller or session.
#[test]
fn test_ita22_intruder_challenge_purpose_confusion() {
    let t0 = Instant::now();
    let c = callers();
    let me = caller(&c, 0);
    let mut store = ChallengeStore::new();
    for i in 0..4 {
        store
            .issue(t0, Tailnet, IntruderDisarm, me.clone(), None, bytes(i))
            .expect("tailnet disarm challenge");
    }
    for (i, other) in [Unlock, Ring, CameraView, LostMode].into_iter().enumerate() {
        assert_eq!(
            store.take(t0, Tailnet, other, &me, &bytes(i as u32)),
            Err(ChallengeError::Mismatch),
            "an IntruderDisarm challenge never validates as {other:?}"
        );
    }
    assert_eq!(
        store.pending(Tailnet, IntruderDisarm),
        0,
        "the confused entries were consumed"
    );

    for (i, other) in [Unlock, Ring, CameraView, LostMode].into_iter().enumerate() {
        let b = bytes(100 + i as u32);
        store
            .issue(t0, Tailnet, other, me.clone(), None, b)
            .expect("other purpose");
        assert_eq!(
            store.take(t0, Tailnet, IntruderDisarm, &me, &b),
            Err(ChallengeError::Mismatch),
            "a {other:?} challenge never validates as IntruderDisarm"
        );
    }
    // Login (Funnel, anonymous) and Register are no disarm challenges either.
    let hinted = soos_remote::identity::client_hint(&[("x-forwarded-for", &b"203.0.113.9"[..])]);
    let login = bytes(200);
    store
        .issue(
            t0,
            Funnel,
            Login,
            ChallengeBinding::Login(hinted),
            None,
            login,
        )
        .expect("login challenge");
    assert_eq!(
        store.take(t0, Funnel, IntruderDisarm, &session(1), &login),
        Err(ChallengeError::Mismatch),
        "a Login challenge never validates as IntruderDisarm"
    );
    // A disarm challenge with a pending registration is refused (Register only).
    assert_eq!(
        store.issue(
            t0,
            Tailnet,
            IntruderDisarm,
            me.clone(),
            Some(soos_remote::challenge::PendingRegistration {
                user_handle: [1; soos_remote::USER_HANDLE_BYTES]
            }),
            bytes(300)
        ),
        Err(ChallengeError::Mismatch)
    );

    // Nominal: single use, caller and session binding, class confusion.
    let other_caller = caller(&c, 1);
    store
        .issue(t0, Tailnet, IntruderDisarm, me.clone(), None, bytes(400))
        .unwrap();
    assert_eq!(
        store.take(t0, Tailnet, IntruderDisarm, &me, &bytes(400)),
        Ok(Taken::Plain)
    );
    assert_eq!(
        store.take(t0, Tailnet, IntruderDisarm, &me, &bytes(400)),
        Err(ChallengeError::Unknown),
        "single use"
    );
    store
        .issue(t0, Tailnet, IntruderDisarm, me.clone(), None, bytes(401))
        .unwrap();
    assert_eq!(
        store.take(t0, Tailnet, IntruderDisarm, &other_caller, &bytes(401)),
        Err(ChallengeError::Mismatch),
        "another tailnet caller"
    );
    store
        .issue(t0, Funnel, IntruderDisarm, session(1), None, bytes(402))
        .unwrap();
    assert_eq!(
        store.take(t0, Funnel, IntruderDisarm, &session(2), &bytes(402)),
        Err(ChallengeError::Mismatch),
        "another session's hash"
    );
    store
        .issue(t0, Funnel, IntruderDisarm, session(1), None, bytes(403))
        .unwrap();
    assert_eq!(
        store.take(t0, Funnel, IntruderDisarm, &session(1), &bytes(403)),
        Ok(Taken::Plain)
    );
    store
        .issue(t0, Funnel, IntruderDisarm, session(1), None, bytes(404))
        .unwrap();
    assert_eq!(
        store.take(t0, Tailnet, IntruderDisarm, &me, &bytes(404)),
        Err(ChallengeError::Mismatch),
        "class confusion"
    );
}

// ---------------------------------------------------------------------------------------
// GitHub #839 — the `IntruderThreshold` pools (architect spec
// `AI/architect_spec_intruder_threshold_phone.md` D-3, §4, §7.2; test contract §10 test 40;
// matrix ITA69)
// ---------------------------------------------------------------------------------------

/// ITA69 (test 40): `IntruderThreshold` has its own pools with the bounds and bindings of
/// `IntruderDisarm` (caller-bound tailnet, unbound tailnet, per-session Funnel capped at
/// `MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`; any other binding is `Mismatch`); full disarm
/// pools never block it and the reverse; a threshold challenge never validates as a disarm or
/// an unlock, and neither validates as a threshold challenge.
#[test]
fn test_ita69_intruder_threshold_pools() {
    use ChallengePurpose::IntruderThreshold;

    let profile_threshold = profile(IntruderThreshold);
    assert_eq!(
        profile_threshold,
        profile(IntruderDisarm),
        "IntruderThreshold pools mirror IntruderDisarm"
    );
    assert_eq!(
        profile_threshold.last().unwrap(),
        &format!(
            "pending tailnet={MAX_PENDING_TAILNET_CHALLENGES} funnel={MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES}"
        )
    );
    assert_eq!(profile_threshold[0], "Ok(0)", "the unbound tailnet pool");

    let t0 = Instant::now();
    let c = callers();
    let me = caller(&c, 0);
    let web = session(1);
    // Explicit pool membership.
    let mut store = ChallengeStore::new();
    assert_eq!(
        store.issue(t0, Tailnet, IntruderThreshold, me.clone(), None, bytes(1)),
        Ok(0),
        "(Tailnet, IntruderThreshold, Tailnet(c)) → caller pool"
    );
    assert_eq!(
        store.issue(
            t0,
            Tailnet,
            IntruderThreshold,
            ChallengeBinding::None,
            None,
            bytes(2)
        ),
        Ok(0),
        "(Tailnet, IntruderThreshold, None) → authenticated pool"
    );
    assert_eq!(
        store.issue(t0, Funnel, IntruderThreshold, web.clone(), None, bytes(3)),
        Ok(0),
        "(Funnel, IntruderThreshold, WebSession) → per-session pool"
    );
    for (class, binding) in [
        (Tailnet, session(1)),
        (Tailnet, ChallengeBinding::EnrollCode([3; 32])),
        (Funnel, ChallengeBinding::None),
        (Funnel, caller(&c, 0)),
    ] {
        assert_eq!(
            store.issue(t0, class, IntruderThreshold, binding, None, bytes(4)),
            Err(ChallengeError::Mismatch),
            "{class:?}: any other binding is a mismatch"
        );
    }

    // Independence from the disarm pools, both ways.
    let mut store = ChallengeStore::new();
    fill(&mut store, t0, Tailnet, IntruderDisarm, &me, 1_000);
    fill(&mut store, t0, Funnel, IntruderDisarm, &web, 2_000);
    assert_eq!(
        store.issue(
            t0,
            Tailnet,
            IntruderThreshold,
            me.clone(),
            None,
            bytes(3_000)
        ),
        Ok(0)
    );
    assert_eq!(
        store.issue(
            t0,
            Funnel,
            IntruderThreshold,
            web.clone(),
            None,
            bytes(3_001)
        ),
        Ok(0)
    );
    let mut store = ChallengeStore::new();
    fill(&mut store, t0, Tailnet, IntruderThreshold, &me, 4_000);
    fill(&mut store, t0, Funnel, IntruderThreshold, &web, 5_000);
    assert_eq!(
        store.pending(Funnel, IntruderThreshold),
        MAX_PENDING_CHALLENGES,
        "one session's share"
    );
    assert!(store
        .issue(t0, Tailnet, IntruderDisarm, me.clone(), None, bytes(6_000))
        .is_ok());
    assert!(store
        .issue(t0, Funnel, IntruderDisarm, web.clone(), None, bytes(6_001))
        .is_ok());

    // Purpose confusion: never a disarm, an unlock or a ring, and the reverse.
    let mut store = ChallengeStore::new();
    for (i, other) in [IntruderDisarm, Unlock, Ring].into_iter().enumerate() {
        let b = bytes(7_000 + i as u32);
        store
            .issue(t0, Tailnet, IntruderThreshold, me.clone(), None, b)
            .unwrap();
        assert_eq!(
            store.take(t0, Tailnet, other, &me, &b),
            Err(ChallengeError::Mismatch),
            "an IntruderThreshold challenge never validates as {other:?}"
        );
        let b = bytes(8_000 + i as u32);
        store
            .issue(t0, Tailnet, other, me.clone(), None, b)
            .unwrap();
        assert_eq!(
            store.take(t0, Tailnet, IntruderThreshold, &me, &b),
            Err(ChallengeError::Mismatch),
            "a {other:?} challenge never validates as IntruderThreshold"
        );
    }
    let b = bytes(9_000);
    store
        .issue(t0, Tailnet, IntruderThreshold, me.clone(), None, b)
        .unwrap();
    assert_eq!(
        store.take(t0, Tailnet, IntruderThreshold, &me, &b),
        Ok(Taken::Plain)
    );
    assert_eq!(
        store.take(t0, Tailnet, IntruderThreshold, &me, &b),
        Err(ChallengeError::Unknown),
        "single use"
    );
}
