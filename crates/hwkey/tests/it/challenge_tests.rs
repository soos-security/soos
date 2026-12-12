//! HWK3: single-use, bounded, expiring challenges bound to the user and the purpose.

use crate::support::{nonce, user_name};
use soos_hwkey::{
    ChallengeBook, ChallengeError, Nonce, Purpose, MAX_CHALLENGE_TTL_MS, MAX_OUTSTANDING_CHALLENGES,
};

#[test]
fn test_hwk3_challenge_is_single_use() {
    let mut book = ChallengeBook::new();
    let issued = book
        .issue(
            nonce(1),
            &user_name("alice"),
            Purpose::Unlock,
            1_000,
            30_000,
        )
        .unwrap();
    let challenge = book.consume(&issued.nonce, 2_000).unwrap();
    assert_eq!(challenge.user().as_str(), "alice");
    assert_eq!(challenge.purpose(), Purpose::Unlock);
    assert_eq!(challenge.client_data_hash(), issued.client_data_hash);
    // A replay of the same nonce is unknown: it was consumed.
    assert_eq!(
        book.consume(&issued.nonce, 2_001).unwrap_err(),
        ChallengeError::Unknown
    );
    assert_eq!(book.outstanding(), 0);
}

#[test]
fn test_hwk3_expired_challenge_is_refused_and_consumed() {
    let mut book = ChallengeBook::new();
    let issued = book
        .issue(nonce(2), &user_name("alice"), Purpose::Unlock, 1_000, 5_000)
        .unwrap();
    assert_eq!(
        book.consume(&issued.nonce, 6_001).unwrap_err(),
        ChallengeError::Expired
    );
    assert_eq!(
        book.consume(&issued.nonce, 6_001).unwrap_err(),
        ChallengeError::Unknown
    );
    // A clock step back never extends nor breaks a challenge.
    let issued = book
        .issue(
            nonce(3),
            &user_name("alice"),
            Purpose::Unlock,
            10_000,
            5_000,
        )
        .unwrap();
    assert!(book.consume(&issued.nonce, 9_000).is_ok());
}

#[test]
fn test_hwk3_bounds_and_input_checks() {
    assert_eq!(
        Nonce::from_bytes([0; 32]).unwrap_err(),
        ChallengeError::AllZeroNonce
    );
    let mut book = ChallengeBook::new();
    let alice = user_name("alice");
    for ttl in [0, MAX_CHALLENGE_TTL_MS + 1] {
        assert_eq!(
            book.issue(nonce(1), &alice, Purpose::Unlock, 0, ttl)
                .unwrap_err(),
            ChallengeError::InvalidLifetime
        );
    }
    book.issue(nonce(1), &alice, Purpose::Unlock, 0, 1_000)
        .unwrap();
    assert_eq!(
        book.issue(nonce(1), &alice, Purpose::Unlock, 0, 1_000)
            .unwrap_err(),
        ChallengeError::DuplicateNonce
    );
    for i in 2..=(MAX_OUTSTANDING_CHALLENGES as u8 + 3) {
        book.issue(nonce(i), &alice, Purpose::Unlock, u64::from(i), 1_000)
            .unwrap();
    }
    assert_eq!(book.outstanding(), MAX_OUTSTANDING_CHALLENGES);
    // The oldest were evicted, the newest kept.
    assert_eq!(
        book.consume(&nonce(1), 10).unwrap_err(),
        ChallengeError::Unknown
    );
    let newest = MAX_OUTSTANDING_CHALLENGES as u8 + 3;
    assert!(book.consume(&nonce(newest), 10).is_ok());
}

#[test]
fn test_hwk3_client_data_hash_binds_user_purpose_and_nonce() {
    let mut book = ChallengeBook::new();
    let base = book
        .issue(nonce(1), &user_name("alice"), Purpose::Unlock, 0, 1_000)
        .unwrap();
    let other_user = book
        .issue(nonce(2), &user_name("bob"), Purpose::Unlock, 0, 1_000)
        .unwrap();
    let other_purpose = book
        .issue(nonce(3), &user_name("alice"), Purpose::Presence, 0, 1_000)
        .unwrap();
    let mut book2 = ChallengeBook::new();
    let same_nonce_bob = book2
        .issue(nonce(1), &user_name("bob"), Purpose::Unlock, 0, 1_000)
        .unwrap();
    let same_nonce_presence = book2
        .issue(nonce(1), &user_name("alice"), Purpose::Presence, 1, 1_000)
        .unwrap_err();
    assert_eq!(same_nonce_presence, ChallengeError::DuplicateNonce);
    let hashes = [
        base.client_data_hash,
        other_user.client_data_hash,
        other_purpose.client_data_hash,
        same_nonce_bob.client_data_hash,
    ];
    for (i, a) in hashes.iter().enumerate() {
        for b in &hashes[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn test_hwk3_nonce_debug_is_redacted() {
    let debug = format!("{:?}", nonce(0x5c));
    assert!(!debug.contains("5c") && !debug.contains("92"), "{debug}");
}
