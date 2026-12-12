//! HWK4: FIDO2 ES256 assertion verification — touch (UP) and PIN (UV) required, revoked keys and
//! replays refused, the counter only moves forward.

use crate::support::{issue, key_id, store_with, user_name, SoftKey};
use soos_hwkey::{
    verify_presence, verify_unlock, AssertionError, ChallengeBook, Purpose, StoreError, FLAG_AT,
    FLAG_ED, FLAG_UP, FLAG_UV,
};

#[test]
fn test_hwk4_verified_assertion_unlocks_and_commits_the_counter() {
    let mut soft = SoftKey::new(0x31, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let issued = issue(&mut book, 1, Purpose::Unlock, 0);
    let assertion = soft.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 100).unwrap();
    let proof = verify_unlock(&store, &challenge, &assertion.response()).unwrap();
    assert_eq!(proof.key_id(), key_id(1));
    assert_eq!(proof.user().as_str(), "alice");
    assert_eq!(proof.sign_count(), 1);
    store.commit_unlock(&proof).unwrap();
    assert_eq!(store.get(&key_id(1)).unwrap().sign_count(), Some(1));
}

#[test]
fn test_hwk4_no_touch_or_no_pin_is_refused() {
    let mut soft = SoftKey::new(0x32, b"credential-alice");
    let store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    for (flags, expected) in [
        (FLAG_UV, AssertionError::UserPresenceMissing),
        (FLAG_UP, AssertionError::UserVerificationMissing),
        (0, AssertionError::UserPresenceMissing),
    ] {
        let issued = issue(&mut book, 2, Purpose::Unlock, 0);
        let assertion = soft.assert(&issued.client_data_hash, flags);
        let challenge = book.consume(&issued.nonce, 1).unwrap();
        assert_eq!(
            verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
            expected
        );
    }
}

#[test]
fn test_hwk4_revoked_or_unknown_key_is_refused() {
    let mut soft = SoftKey::new(0x33, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    store.revoke(&key_id(1)).unwrap();
    let mut book = ChallengeBook::new();
    let issued = issue(&mut book, 3, Purpose::Unlock, 0);
    let assertion = soft.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
        AssertionError::Revoked
    );
    // Another key signing with the same credential id is not this credential.
    let mut stranger = SoftKey::new(0x34, b"credential-other");
    let issued = issue(&mut book, 4, Purpose::Unlock, 0);
    let assertion = stranger.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
        AssertionError::UnknownCredential
    );
}

#[test]
fn test_hwk4_key_of_another_user_is_unknown() {
    let mut soft = SoftKey::new(0x35, b"credential-alice");
    let store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let issued = book
        .issue(
            crate::support::nonce(5),
            &user_name("bob"),
            Purpose::Unlock,
            0,
            1_000,
        )
        .unwrap();
    let assertion = soft.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
        AssertionError::UnknownCredential
    );
}

#[test]
fn test_hwk4_replayed_assertion_is_refused() {
    let mut soft = SoftKey::new(0x36, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let first = issue(&mut book, 6, Purpose::Unlock, 0);
    let recorded = soft.assert_verified(&first.client_data_hash);
    let challenge = book.consume(&first.nonce, 1).unwrap();
    let proof = verify_unlock(&store, &challenge, &recorded.response()).unwrap();
    store.commit_unlock(&proof).unwrap();
    // Replay 1: the same nonce again — the challenge is gone.
    assert!(book.consume(&first.nonce, 2).is_err());
    // Replay 2: the recorded answer against a fresh nonce — the signature does not cover it.
    let second = issue(&mut book, 7, Purpose::Unlock, 10);
    let challenge = book.consume(&second.nonce, 11).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &recorded.response()).unwrap_err(),
        AssertionError::SignatureInvalid
    );
    // Replay 3: a cloned key re-signing with an old counter value.
    let third = issue(&mut book, 8, Purpose::Unlock, 20);
    soft.counter = 0;
    let stale = soft.assert_verified(&third.client_data_hash);
    let challenge = book.consume(&third.nonce, 21).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &stale.response()).unwrap_err(),
        AssertionError::CounterRegression
    );
}

#[test]
fn test_hwk4_commit_refuses_a_stale_proof() {
    let mut soft = SoftKey::new(0x37, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let a = issue(&mut book, 9, Purpose::Unlock, 0);
    let b = issue(&mut book, 10, Purpose::Unlock, 0);
    let first = soft.assert_verified(&a.client_data_hash);
    let second = soft.assert_verified(&b.client_data_hash);
    let proof_b = verify_unlock(
        &store,
        &book.consume(&b.nonce, 1).unwrap(),
        &second.response(),
    )
    .unwrap();
    let proof_a = verify_unlock(
        &store,
        &book.consume(&a.nonce, 1).unwrap(),
        &first.response(),
    )
    .unwrap();
    store.commit_unlock(&proof_b).unwrap();
    assert_eq!(
        store.commit_unlock(&proof_a),
        Err(StoreError::CounterRegression)
    );
    store.revoke(&key_id(1)).unwrap();
    assert_eq!(store.commit_unlock(&proof_b), Err(StoreError::NotActive));
}

#[test]
fn test_hwk4_malformed_inputs_are_refused() {
    let mut soft = SoftKey::new(0x38, b"credential-alice");
    let store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let check = |book: &mut ChallengeBook,
                 byte: u8,
                 edit: &dyn Fn(&mut crate::support::Assertion),
                 expected: AssertionError,
                 soft: &mut SoftKey| {
        let issued = issue(book, byte, Purpose::Unlock, 0);
        let mut assertion = soft.assert_verified(&issued.client_data_hash);
        edit(&mut assertion);
        let challenge = book.consume(&issued.nonce, 1).unwrap();
        assert_eq!(
            verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
            expected
        );
    };
    check(
        &mut book,
        11,
        &|a| a.auth_data.push(0),
        AssertionError::AuthDataMalformed,
        &mut soft,
    );
    check(
        &mut book,
        12,
        &|a| a.auth_data[0] ^= 1,
        AssertionError::RpIdMismatch,
        &mut soft,
    );
    check(
        &mut book,
        13,
        &|a| a.signature.clear(),
        AssertionError::SignatureMalformed,
        &mut soft,
    );
    check(
        &mut book,
        14,
        &|a| a.signature = vec![0x30; 73],
        AssertionError::SignatureMalformed,
        &mut soft,
    );
    check(
        &mut book,
        15,
        &|a| {
            let n = a.signature.len() - 1;
            a.signature[n] ^= 1;
        },
        AssertionError::SignatureInvalid,
        &mut soft,
    );
    // Flags the platform never asked for: attested data and extensions.
    for (byte, flag, expected) in [
        (16, FLAG_AT, AssertionError::AuthDataMalformed),
        (17, FLAG_ED, AssertionError::UnexpectedExtensions),
    ] {
        let issued = issue(&mut book, byte, Purpose::Unlock, 0);
        let assertion = soft.assert(&issued.client_data_hash, FLAG_UP | FLAG_UV | flag);
        let challenge = book.consume(&issued.nonce, 1).unwrap();
        assert_eq!(
            verify_unlock(&store, &challenge, &assertion.response()).unwrap_err(),
            expected
        );
    }
}

#[test]
fn test_hwk4_presence_and_unlock_never_mix() {
    let mut soft = SoftKey::new(0x39, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    // A silent (no touch, no PIN) presence check proves the key is plugged in…
    let presence = issue(&mut book, 18, Purpose::Presence, 0);
    let silent = soft.assert(&presence.client_data_hash, 0);
    let challenge = book.consume(&presence.nonce, 1).unwrap();
    let proof = verify_presence(&store, &challenge, &silent.response()).unwrap();
    store.commit_presence(&proof).unwrap();
    // …but a presence challenge never yields an unlock, and the other way round.
    let presence = issue(&mut book, 19, Purpose::Presence, 0);
    let touched = soft.assert_verified(&presence.client_data_hash);
    let challenge = book.consume(&presence.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &touched.response()).unwrap_err(),
        AssertionError::WrongPurpose
    );
    let unlock = issue(&mut book, 20, Purpose::Unlock, 0);
    let touched = soft.assert_verified(&unlock.client_data_hash);
    let challenge = book.consume(&unlock.nonce, 1).unwrap();
    assert_eq!(
        verify_presence(&store, &challenge, &touched.response()).unwrap_err(),
        AssertionError::WrongPurpose
    );
}

#[test]
fn test_hwk4_errors_are_english() {
    for error in [
        AssertionError::WrongPurpose,
        AssertionError::UnknownCredential,
        AssertionError::Revoked,
        AssertionError::AuthDataMalformed,
        AssertionError::RpIdMismatch,
        AssertionError::UserPresenceMissing,
        AssertionError::UserVerificationMissing,
        AssertionError::UnexpectedExtensions,
        AssertionError::SignatureMalformed,
        AssertionError::SignatureInvalid,
        AssertionError::CounterRegression,
    ] {
        assert!(error.to_string().is_ascii());
    }
}

/// A verified, PIN-checked assertion carrying `counter` (no increment: a key whose counter
/// stays at 0, or a clone replaying 0).
fn assert_with_counter(
    soft: &SoftKey,
    client_data_hash: &[u8; 32],
    counter: u32,
) -> crate::support::Assertion {
    let auth_data = SoftKey::auth_data(FLAG_UP | FLAG_UV, counter);
    let signature = soft.sign(&auth_data, client_data_hash);
    crate::support::Assertion {
        credential_id: soft.credential_id.clone(),
        auth_data,
        signature,
    }
}

/// Review MINOR-1 of #817: a key whose signature counter stays at 0 (stored 0, received 0) is
/// accepted every time — the counter rule gives no clone detection for it — while a key that
/// once reported a counter can never fall back to 0.
#[test]
fn test_hwk4_zero_counter_cases() {
    let soft = SoftKey::new(0x38, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    for round in 0..3u8 {
        let issued = issue(&mut book, 20 + round, Purpose::Unlock, 0);
        let zero = assert_with_counter(&soft, &issued.client_data_hash, 0);
        let challenge = book.consume(&issued.nonce, 1).unwrap();
        let proof = verify_unlock(&store, &challenge, &zero.response()).unwrap();
        assert_eq!(proof.sign_count(), 0);
        store.commit_unlock(&proof).unwrap();
        assert_eq!(store.get(&key_id(1)).unwrap().sign_count(), Some(0));
    }
    // The key reports 5 once: from then on a 0 is a regression (a clone or a reset key).
    let issued = issue(&mut book, 30, Purpose::Unlock, 0);
    let five = assert_with_counter(&soft, &issued.client_data_hash, 5);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    let proof = verify_unlock(&store, &challenge, &five.response()).unwrap();
    store.commit_unlock(&proof).unwrap();
    let issued = issue(&mut book, 31, Purpose::Unlock, 0);
    let back_to_zero = assert_with_counter(&soft, &issued.client_data_hash, 0);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&store, &challenge, &back_to_zero.response()).unwrap_err(),
        AssertionError::CounterRegression
    );
}

/// Review MINOR-4 of #817: the committed proof names the key and the user of the unlock, and a
/// proof whose commit fails yields nothing `decide` could take.
#[test]
fn test_hwk4_only_a_committed_unlock_reaches_the_decision() {
    let mut soft = SoftKey::new(0x39, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let issued = issue(&mut book, 40, Purpose::Unlock, 0);
    let assertion = soft.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    let proof = verify_unlock(&store, &challenge, &assertion.response()).unwrap();
    let committed = store.commit_unlock(&proof).unwrap();
    assert_eq!(committed.key_id(), key_id(1));
    assert_eq!(committed.user().as_str(), "alice");
    // The same proof cannot be committed twice (its counter is no longer ahead).
    assert_eq!(
        store.commit_unlock(&proof).unwrap_err(),
        StoreError::CounterRegression
    );
}
