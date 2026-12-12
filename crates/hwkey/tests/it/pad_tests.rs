//! HWK5: the plain-stick rotating pad — rotation at every use, interrupted writes, clone
//! detection after a rotation, and the strict on-stick codec.

use crate::support::{key_id, user_name};
use soos_hwkey::{
    decode_stick_pad, encode_stick_pad, CredentialRecord, CredentialStore, Label, PadError,
    PadSecret, StickPad, MAX_PAD_FILE_LEN, PAD_HISTORY,
};

fn secret(byte: u8) -> PadSecret {
    PadSecret::from_bytes([byte; 32]).unwrap()
}

/// A store with one plain stick for `alice`; returns the pad written on the stick at enrolment.
fn enrolled() -> (CredentialStore, StickPad) {
    let (record, pad) = CredentialRecord::plain_stick(
        key_id(7),
        user_name("alice"),
        Label::parse("usb-stick").unwrap(),
        &secret(1),
    );
    let mut store = CredentialStore::new();
    store.enroll(record).unwrap();
    (store, pad)
}

/// One use of the real stick: verify, write the next pad, confirm.
fn use_stick(store: &mut CredentialStore, on_stick: &StickPad, next: u8) -> StickPad {
    let (proof, written) = store
        .verify_stick(&user_name("alice"), on_stick, secret(next))
        .unwrap();
    assert_eq!(proof.key_id(), key_id(7));
    store.confirm_stick_written(&key_id(7)).unwrap();
    written
}

#[test]
fn test_hwk5_pad_rotates_at_every_use() {
    let (mut store, pad0) = enrolled();
    assert_eq!(pad0.generation(), 0);
    let pad1 = use_stick(&mut store, &pad0, 2);
    assert_eq!(pad1.generation(), 1);
    let pad2 = use_stick(&mut store, &pad1, 3);
    assert_eq!(pad2.generation(), 2);
    assert_eq!(
        store.confirm_stick_written(&key_id(7)),
        Err(PadError::NoPendingRotation)
    );
}

#[test]
fn test_hwk5_clone_used_after_rotation_is_detected() {
    let (mut store, pad0) = enrolled();
    let pad1 = use_stick(&mut store, &pad0, 2);
    // The attacker copied the stick (dd) while it held pad1; the owner then uses it again.
    let clone = pad1.clone();
    let _pad2 = use_stick(&mut store, &pad1, 3);
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &clone, secret(4))
            .unwrap_err(),
        PadError::CloneDetected
    );
    // The key is now compromised: even the genuine stick is refused until re-enrolment.
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &_pad2, secret(5))
            .unwrap_err(),
        PadError::Compromised
    );
    assert!(store.listing()[0].compromised);
}

#[test]
fn test_hwk5_clone_used_first_is_detected_when_the_owner_returns() {
    let (mut store, pad0) = enrolled();
    let clone = pad0.clone();
    let _attacker_pad = use_stick(&mut store, &clone, 2);
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &pad0, secret(3))
            .unwrap_err(),
        PadError::CloneDetected
    );
}

#[test]
fn test_hwk5_interrupted_rotation_is_recovered() {
    let (mut store, pad0) = enrolled();
    // The PC recorded the pending pad but the stick write failed: the old pad still works and
    // the abandoned pending pad is retired.
    let (_, lost) = store
        .verify_stick(&user_name("alice"), &pad0, secret(2))
        .unwrap();
    let (_, written) = store
        .verify_stick(&user_name("alice"), &pad0, secret(3))
        .unwrap();
    // The stick write succeeded but the confirmation was lost: the pending pad is accepted
    // and promoted.
    let (_, next) = store
        .verify_stick(&user_name("alice"), &written, secret(4))
        .unwrap();
    store.confirm_stick_written(&key_id(7)).unwrap();
    assert_eq!(next.generation(), 2);
    // The abandoned pad can only come from a copy.
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &lost, secret(5))
            .unwrap_err(),
        PadError::CloneDetected
    );
}

#[test]
fn test_hwk5_unknown_pads_never_compromise_the_key() {
    let (mut store, pad0) = enrolled();
    let forged = StickPad::new(key_id(7), 0, secret(0x66));
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &forged, secret(2))
            .unwrap_err(),
        PadError::Mismatch
    );
    let future = StickPad::new(key_id(7), 9, secret(1));
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &future, secret(2))
            .unwrap_err(),
        PadError::Mismatch
    );
    let other_key = StickPad::new(key_id(8), 0, secret(1));
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &other_key, secret(2))
            .unwrap_err(),
        PadError::UnknownKey
    );
    assert_eq!(
        store
            .verify_stick(&user_name("bob"), &pad0, secret(2))
            .unwrap_err(),
        PadError::UnknownKey
    );
    // The genuine stick still works.
    use_stick(&mut store, &pad0, 2);
}

#[test]
fn test_hwk5_revoked_stick_is_refused() {
    let (mut store, pad0) = enrolled();
    store.revoke(&key_id(7)).unwrap();
    assert_eq!(
        store
            .verify_stick(&user_name("alice"), &pad0, secret(2))
            .unwrap_err(),
        PadError::Revoked
    );
}

#[test]
fn test_hwk5_history_is_bounded_and_survives_the_codec() {
    let (mut store, mut pad) = enrolled();
    let first = pad.clone();
    for i in 0..(PAD_HISTORY as u8 + 4) {
        pad = use_stick(&mut store, &pad, i + 2);
    }
    let decoded = CredentialStore::decode(store.encode().as_bytes()).unwrap();
    assert_eq!(decoded.encode(), store.encode());
    let mut decoded = decoded;
    // Beyond the history window an old pad is only a mismatch, never a silent success.
    assert_eq!(
        decoded
            .verify_stick(&user_name("alice"), &first, secret(0x70))
            .unwrap_err(),
        PadError::Mismatch
    );
    use_stick(&mut decoded, &pad, 0x71);
}

#[test]
fn test_hwk5_stick_pad_codec_is_strict() {
    let pad = StickPad::new(key_id(7), 42, secret(9));
    let text = encode_stick_pad(&pad);
    assert!(text.len() <= MAX_PAD_FILE_LEN);
    assert_eq!(decode_stick_pad(text.as_bytes()).unwrap(), pad);
    for bad in [
        String::new(),
        text.replace("v1", "v2"),
        text.replace("\n42\n", "\n042\n"),
        text.trim_end().to_string(),
        format!("{text}x"),
        text.to_uppercase(),
    ] {
        assert_eq!(
            decode_stick_pad(bad.as_bytes()).unwrap_err(),
            PadError::Malformed,
            "{bad:?}"
        );
    }
    assert_eq!(
        decode_stick_pad(&vec![b'a'; MAX_PAD_FILE_LEN + 1]).unwrap_err(),
        PadError::Malformed
    );
    assert!(PadSecret::from_bytes([0; 32]).is_err());
    let debug = format!("{pad:?} {:?}", secret(0x5d));
    assert!(
        !debug.contains("5d5d") && !debug.contains("93, 93"),
        "{debug}"
    );
}
