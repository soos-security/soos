//! HWS1–HWS2: the plain stick bound to its filesystem UUID, and the committed stick factor
//! (GitHub #817 PR 4; ADR 2026-12-18 "Physical Security Key Plain-Stick I/O").

use crate::support::{key_id, user_name};
use soos_hwkey::{
    decide, CredentialRecord, CredentialStore, FaceOutcome, IdError, KeyMode, KeyPolicy, Label,
    PadError, PadSecret, RefuseReason, StoreError, Verdict, VolumeId, MAX_VOLUME_ID_LEN,
};

fn secret(byte: u8) -> PadSecret {
    PadSecret::from_bytes([byte; 32]).unwrap()
}

fn volume(text: &str) -> VolumeId {
    VolumeId::parse(text).unwrap()
}

fn bound_store() -> (CredentialStore, soos_hwkey::StickPad) {
    let (record, pad) = CredentialRecord::plain_stick_on(
        key_id(7),
        user_name("alice"),
        Label::parse("usb").unwrap(),
        volume("ABCD-1234"),
        &secret(1),
    );
    let mut store = CredentialStore::new();
    store.enroll(record).unwrap();
    (store, pad)
}

#[test]
fn test_hws1_volume_id_is_a_bounded_filesystem_uuid() {
    for good in [
        "ABCD-1234",
        "0f3c2b9e-6a1d-4f27-9a52-3c7d8e1f2a4b",
        "1A2B3C4D5E6F7A8B",
        "a",
    ] {
        assert_eq!(volume(good).as_str(), good);
    }
    let long = "a".repeat(MAX_VOLUME_ID_LEN + 1);
    for bad in [
        "",
        "-ABCD",
        "../sda1",
        "AB/CD",
        "AB CD",
        "AB.CD",
        "ABCD\n",
        long.as_str(),
    ] {
        assert_eq!(VolumeId::parse(bad), Err(IdError::Volume), "{bad:?}");
    }
    assert!(VolumeId::parse(&"a".repeat(MAX_VOLUME_ID_LEN)).is_ok());
}

#[test]
fn test_hws1_bound_stick_roundtrips_and_is_listed_for_its_user() {
    let (mut store, _pad) = bound_store();
    let record = store.get(&key_id(7)).unwrap();
    assert_eq!(record.volume(), Some(&volume("ABCD-1234")));
    let text = store.encode();
    assert!(text.contains(" ABCD-1234 0 "), "{text}");
    let decoded = CredentialStore::decode(text.as_bytes()).unwrap();
    assert_eq!(decoded.encode(), text);
    assert_eq!(
        decoded.sticks(&user_name("alice")),
        vec![(key_id(7), volume("ABCD-1234"))]
    );
    assert!(decoded.sticks(&user_name("bob")).is_empty());
    // An unbound stick (the pure rules' constructor) is never offered to the daemon.
    let (unbound, _) = CredentialRecord::plain_stick(
        key_id(8),
        user_name("alice"),
        Label::parse("old").unwrap(),
        &secret(3),
    );
    assert_eq!(unbound.volume(), None);
    store.enroll(unbound).unwrap();
    assert!(store.encode().contains(" - 0 "));
    assert_eq!(store.sticks(&user_name("alice")).len(), 1);
    // Revoked sticks are not offered.
    store.revoke(&key_id(7)).unwrap();
    assert!(store.sticks(&user_name("alice")).is_empty());
}

#[test]
fn test_hws1_two_active_sticks_never_share_a_volume() {
    let (mut store, _pad) = bound_store();
    let (twin, _) = CredentialRecord::plain_stick_on(
        key_id(9),
        user_name("bob"),
        Label::parse("usb").unwrap(),
        volume("ABCD-1234"),
        &secret(2),
    );
    let usb2 = Label::parse("usb2").unwrap();
    assert_eq!(
        store.can_enroll_stick(&user_name("bob"), &usb2, &volume("ABCD-1234")),
        Err(StoreError::DuplicateCredential)
    );
    assert_eq!(
        store.can_enroll_stick(
            &user_name("alice"),
            &Label::parse("usb").unwrap(),
            &volume("FFFF-0000")
        ),
        Err(StoreError::DuplicateLabel)
    );
    assert!(store
        .can_enroll_stick(&user_name("bob"), &usb2, &volume("FFFF-0000"))
        .is_ok());
    assert_eq!(
        store.enroll(twin.clone()),
        Err(StoreError::DuplicateCredential)
    );
    store.revoke(&key_id(7)).unwrap();
    store.enroll(twin).unwrap();
}

#[test]
fn test_hws1_compromised_stick_is_not_offered() {
    let (mut store, pad0) = bound_store();
    let alice = user_name("alice");
    let (proof, pad1) = store.verify_stick(&alice, &pad0, secret(2)).unwrap();
    store.commit_stick(&proof).unwrap();
    let (proof, _pad2) = store.verify_stick(&alice, &pad1, secret(3)).unwrap();
    store.commit_stick(&proof).unwrap();
    assert_eq!(
        store.verify_stick(&alice, &pad1, secret(4)).unwrap_err(),
        PadError::CloneDetected
    );
    assert!(store.sticks(&alice).is_empty());
}

#[test]
fn test_hws2_only_a_confirmed_rotation_gives_a_stick_factor() {
    let (mut store, pad0) = bound_store();
    let alice = user_name("alice");
    let policy = KeyPolicy::new(KeyMode::KeyAndFace, true, false).unwrap();
    let (proof, _pad1) = store.verify_stick(&alice, &pad0, secret(2)).unwrap();
    let committed = store.commit_stick(&proof).unwrap();
    assert_eq!(committed.key_id(), key_id(7));
    assert_eq!(committed.user(), &alice);
    assert_eq!(
        decide(&policy, &alice, committed.factor(), FaceOutcome::Matched),
        Verdict::Allow
    );
    // The face is still required, and the stick never stands alone.
    assert_eq!(
        decide(&policy, &alice, committed.factor(), FaceOutcome::NotMatched),
        Verdict::Refuse(RefuseReason::FaceNotMatched)
    );
    let key_only = KeyPolicy::new(KeyMode::KeyOnly, false, false).unwrap();
    assert_eq!(
        decide(&key_only, &alice, committed.factor(), FaceOutcome::Matched),
        Verdict::Refuse(RefuseReason::PlainStickAlone)
    );
    // A proof commits once: the rotation is no longer pending.
    assert_eq!(store.commit_stick(&proof), Err(PadError::NoPendingRotation));
}

#[test]
fn test_hws2_commit_refuses_a_revoked_or_compromised_stick() {
    let (mut store, pad0) = bound_store();
    let alice = user_name("alice");
    let (proof, _) = store.verify_stick(&alice, &pad0, secret(2)).unwrap();
    store.revoke(&key_id(7)).unwrap();
    assert_eq!(store.commit_stick(&proof), Err(PadError::Revoked));

    let (mut store, pad0) = bound_store();
    let clone = pad0.clone();
    let (proof, pad1) = store.verify_stick(&alice, &pad0, secret(2)).unwrap();
    store.commit_stick(&proof).unwrap();
    // The stale proof of an earlier verification never commits a later rotation of a copy.
    let (late, _) = store.verify_stick(&alice, &pad1, secret(3)).unwrap();
    assert_eq!(
        store.verify_stick(&alice, &clone, secret(4)).unwrap_err(),
        PadError::CloneDetected
    );
    assert_eq!(store.commit_stick(&late), Err(PadError::Compromised));
}

/// Review MAJOR-1 of #817 PR 4: a proof commits only the rotation it started. Attempt A records
/// its pending pad, attempt B (a retry) retires it and commits its own; A's late commit is
/// refused instead of promoting B's (or any other) pending pad.
#[test]
fn test_hws2_a_proof_commits_only_its_own_rotation() {
    let (mut store, pad0) = bound_store();
    let alice = user_name("alice");
    let (proof_a, _pad_a) = store.verify_stick(&alice, &pad0, secret(2)).unwrap();
    let (proof_b, pad_b) = store.verify_stick(&alice, &pad0, secret(3)).unwrap();
    // A cannot confirm B's pending pad.
    assert_eq!(store.commit_stick(&proof_a), Err(PadError::Superseded));
    store.commit_stick(&proof_b).unwrap();
    assert_eq!(
        store.commit_stick(&proof_a),
        Err(PadError::NoPendingRotation)
    );
    // A later rotation started by B is not confirmed by A's stale proof either.
    let (proof_c, _) = store.verify_stick(&alice, &pad_b, secret(4)).unwrap();
    assert_eq!(store.commit_stick(&proof_a), Err(PadError::Superseded));
    store.commit_stick(&proof_c).unwrap();
    let debug = format!("{proof_a:?}");
    assert!(debug.contains("redacted"), "{debug}");
}
