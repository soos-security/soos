//! Contract test of the `Ring` challenge pools of `soos-remote` (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` section 14 revision 3 D, matrix RNG7, invariant RNG-S8).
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

use soos_companion_credentials::MAX_WEB_SESSIONS;
use soos_companion_identity::challenge::{
    ChallengeBinding, ChallengeError, ChallengePurpose, ChallengeStore, Taken,
};
use soos_companion_identity::identity::PathClass;
use soos_companion_identity::{
    MAX_PENDING_CHALLENGES, MAX_PENDING_FUNNEL_RING_CHALLENGES,
    MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES,
};
use soos_web_crypto::CHALLENGE_BYTES;

use ChallengePurpose::{CameraView, Ring, Unlock};
use PathClass::{Funnel, Tailnet};

fn bytes(n: u32) -> [u8; CHALLENGE_BYTES] {
    let mut out = [0u8; CHALLENGE_BYTES];
    out[..4].copy_from_slice(&n.to_be_bytes());
    out[31] = 0x5a;
    out
}

fn session(n: u8) -> ChallengeBinding {
    ChallengeBinding::WebSession([n; 32])
}

#[test]
fn test_rng_ring_pool_constant() {
    assert_eq!(
        MAX_PENDING_FUNNEL_RING_CHALLENGES,
        MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS
    );
    assert_eq!(MAX_PENDING_FUNNEL_RING_CHALLENGES, 16);
    assert_eq!(
        MAX_PENDING_FUNNEL_RING_CHALLENGES, MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES,
        "same size as the unlock pool, own pool"
    );
}

/// RNG7 / RNG-S8: the tailnet ring pool holds `MAX_PENDING_CHALLENGES` and refuses the next;
/// the Funnel ring pool is per web session (a session cannot fill another's share) with the
/// total cap `MAX_PENDING_FUNNEL_RING_CHALLENGES`; neither shares a slot with the unlock or
/// camera pools; a Ring challenge never validates as Unlock or CameraView and vice versa.
#[test]
fn test_rng_ring_pools_are_separate() {
    let t0 = Instant::now();
    let mut store = ChallengeStore::new();

    // Tailnet ring pool.
    for i in 0..4 {
        assert_eq!(
            store.issue(t0, Tailnet, Ring, ChallengeBinding::None, None, bytes(i)),
            Ok(0),
            "tailnet ring {i}"
        );
    }
    assert_eq!(
        store.issue(t0, Tailnet, Ring, ChallengeBinding::None, None, bytes(4)),
        Err(ChallengeError::PoolFull)
    );
    assert_eq!(store.pending(Tailnet, Ring), 4);

    // Funnel ring pool: per session.
    for i in 10..14 {
        assert_eq!(
            store.issue(t0, Funnel, Ring, session(1), None, bytes(i)),
            Ok(0),
            "funnel ring session 1 #{i}"
        );
    }
    assert_eq!(
        store.issue(t0, Funnel, Ring, session(1), None, bytes(14)),
        Err(ChallengeError::PoolFull),
        "a session's share is MAX_PENDING_CHALLENGES"
    );
    for i in 20..24 {
        assert_eq!(
            store.issue(t0, Funnel, Ring, session(2), None, bytes(i)),
            Ok(0),
            "another session is not blocked by a full session: {i}"
        );
    }
    // The total cap across sessions.
    for s in 3..=MAX_WEB_SESSIONS as u8 {
        for i in 0..4 {
            store
                .issue(
                    t0,
                    Funnel,
                    Ring,
                    session(s),
                    None,
                    bytes(100 * u32::from(s) + i),
                )
                .unwrap();
        }
    }
    assert_eq!(
        store.pending(Funnel, Ring),
        MAX_PENDING_FUNNEL_RING_CHALLENGES
    );
    assert_eq!(
        store.issue(t0, Funnel, Ring, session(99), None, bytes(999)),
        Err(ChallengeError::PoolFull),
        "the pool never evicts"
    );

    // The unlock and camera pools are separate and still have room.
    for i in 200..204 {
        store
            .issue(t0, Tailnet, Unlock, ChallengeBinding::None, None, bytes(i))
            .expect("tailnet unlock pool is not shared with the ring pool");
        store
            .issue(
                t0,
                Tailnet,
                CameraView,
                ChallengeBinding::None,
                None,
                bytes(i + 10),
            )
            .expect("tailnet camera pool is not shared with the ring pool");
        store
            .issue(t0, Funnel, Unlock, session(1), None, bytes(i + 20))
            .expect("funnel unlock pool is not shared with the ring pool");
    }

    // Wrong binding variants for the ring purpose.
    let mut fresh = ChallengeStore::new();
    for (class, binding) in [
        (Tailnet, session(1)),
        (Tailnet, ChallengeBinding::EnrollCode([3; 32])),
        (Funnel, ChallengeBinding::None),
        (Funnel, ChallengeBinding::EnrollCode([3; 32])),
    ] {
        assert_eq!(
            fresh.issue(t0, class, Ring, binding.clone(), None, bytes(300)),
            Err(ChallengeError::Mismatch),
            "{class:?} {binding:?}"
        );
    }
    assert_eq!(
        fresh.pending(Tailnet, Ring) + fresh.pending(Funnel, Ring),
        0
    );

    // Purpose confusion, both ways: Mismatch and the entry is consumed.
    assert_eq!(
        store.take(t0, Tailnet, Unlock, &ChallengeBinding::None, &bytes(0)),
        Err(ChallengeError::Mismatch),
        "a Ring challenge never validates as Unlock"
    );
    assert_eq!(
        store.take(t0, Tailnet, CameraView, &ChallengeBinding::None, &bytes(1)),
        Err(ChallengeError::Mismatch),
        "a Ring challenge never validates as CameraView"
    );
    assert_eq!(
        store.pending(Tailnet, Ring),
        2,
        "the confused entries were consumed"
    );
    assert_eq!(
        store.take(t0, Tailnet, Ring, &ChallengeBinding::None, &bytes(200)),
        Err(ChallengeError::Mismatch),
        "an Unlock challenge never validates as Ring"
    );
    assert_eq!(
        store.take(t0, Tailnet, Ring, &ChallengeBinding::None, &bytes(210)),
        Err(ChallengeError::Mismatch),
        "a CameraView challenge never validates as Ring"
    );

    // Nominal takes, single use, session binding.
    assert_eq!(
        store.take(t0, Tailnet, Ring, &ChallengeBinding::None, &bytes(2)),
        Ok(Taken::Plain)
    );
    assert_eq!(
        store.take(t0, Tailnet, Ring, &ChallengeBinding::None, &bytes(2)),
        Err(ChallengeError::Unknown),
        "single use"
    );
    assert_eq!(
        store.take(t0, Funnel, Ring, &session(2), &bytes(10)),
        Err(ChallengeError::Mismatch),
        "another session's hash"
    );
    assert_eq!(
        store.take(t0, Funnel, Ring, &session(1), &bytes(11)),
        Ok(Taken::Plain)
    );
    // Class confusion.
    assert_eq!(
        store.take(t0, Tailnet, Ring, &ChallengeBinding::None, &bytes(12)),
        Err(ChallengeError::Mismatch)
    );
}
