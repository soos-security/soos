//! HWK6: the mode decision — each mode, the plain stick never alone, off identical to today.

use crate::support::{issue, key_id, store_with, user_name, SoftKey};
use soos_hwkey::{
    decide, face_only_verdict, verify_unlock, ChallengeBook, CommittedStick, CommittedUnlock,
    CredentialRecord, CredentialStore, FaceOutcome, KeyFactor, KeyMode, KeyPolicy, Label,
    PadSecret, PolicyError, Purpose, RefuseReason, Verdict,
};

const FACES: [FaceOutcome; 3] = [
    FaceOutcome::Matched,
    FaceOutcome::NotMatched,
    FaceOutcome::CameraUnavailable,
];

/// A verified unlock committed to the store: the only FIDO2 proof `decide` takes (MINOR-4).
fn fido_proof() -> CommittedUnlock {
    let mut soft = SoftKey::new(0x41, b"credential-alice");
    let mut store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let issued = issue(&mut book, 1, Purpose::Unlock, 0);
    let assertion = soft.assert_verified(&issued.client_data_hash);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    let proof = verify_unlock(&store, &challenge, &assertion.response()).unwrap();
    store.commit_unlock(&proof).unwrap()
}

/// A stick rotation confirmed on the stick: the only stick proof `decide` takes (#817 PR 4).
fn stick_proof() -> CommittedStick {
    let (record, pad) = CredentialRecord::plain_stick(
        key_id(2),
        user_name("alice"),
        Label::parse("usb").unwrap(),
        &PadSecret::from_bytes([1; 32]).unwrap(),
    );
    let mut store = CredentialStore::new();
    store.enroll(record).unwrap();
    let proof = store
        .verify_stick(
            &user_name("alice"),
            &pad,
            PadSecret::from_bytes([2; 32]).unwrap(),
        )
        .unwrap()
        .0;
    store.commit_stick(&proof).unwrap()
}

fn policy(mode: KeyMode, plain_stick: bool) -> KeyPolicy {
    KeyPolicy::new(mode, plain_stick, false).unwrap()
}

#[test]
fn test_hwk6_default_is_off_and_off_is_the_face_verdict() {
    let off = KeyPolicy::default();
    assert_eq!(off.mode(), KeyMode::Off);
    assert!(!off.plain_stick() && !off.lock_on_removal());
    let alice = user_name("alice");
    let fido = fido_proof();
    let stick = stick_proof();
    for face in FACES {
        for factor in [KeyFactor::absent(), fido.factor(), stick.factor()] {
            assert_eq!(decide(&off, &alice, factor, face), face_only_verdict(face));
        }
    }
    assert_eq!(face_only_verdict(FaceOutcome::Matched), Verdict::Allow);
    assert_eq!(
        face_only_verdict(FaceOutcome::NotMatched),
        Verdict::Refuse(RefuseReason::FaceNotMatched)
    );
    assert_eq!(
        face_only_verdict(FaceOutcome::CameraUnavailable),
        Verdict::Refuse(RefuseReason::CameraUnavailable)
    );
}

#[test]
fn test_hwk6_key_only_mode() {
    let p = policy(KeyMode::KeyOnly, false);
    let alice = user_name("alice");
    let fido = fido_proof();
    for face in FACES {
        assert_eq!(decide(&p, &alice, fido.factor(), face), Verdict::Allow);
        // The face alone is not used in this mode.
        assert_eq!(
            decide(&p, &alice, KeyFactor::absent(), face),
            Verdict::Refuse(RefuseReason::KeyMissing)
        );
    }
}

#[test]
fn test_hwk6_key_and_face_mode() {
    let p = policy(KeyMode::KeyAndFace, true);
    let alice = user_name("alice");
    let fido = fido_proof();
    let stick = stick_proof();
    assert_eq!(
        decide(&p, &alice, fido.factor(), FaceOutcome::Matched),
        Verdict::Allow
    );
    assert_eq!(
        decide(&p, &alice, stick.factor(), FaceOutcome::Matched),
        Verdict::Allow
    );
    assert_eq!(
        decide(&p, &alice, KeyFactor::absent(), FaceOutcome::Matched),
        Verdict::Refuse(RefuseReason::KeyMissing)
    );
    assert_eq!(
        decide(&p, &alice, fido.factor(), FaceOutcome::NotMatched),
        Verdict::Refuse(RefuseReason::FaceNotMatched)
    );
    assert_eq!(
        decide(&p, &alice, fido.factor(), FaceOutcome::CameraUnavailable),
        Verdict::Refuse(RefuseReason::CameraUnavailable)
    );
    // Without the plain-stick opt-in a stick counts for nothing.
    let no_stick = policy(KeyMode::KeyAndFace, false);
    assert_eq!(
        decide(&no_stick, &alice, stick.factor(), FaceOutcome::Matched),
        Verdict::Refuse(RefuseReason::KeyMissing)
    );
}

#[test]
fn test_hwk6_fallback_mode() {
    let p = policy(KeyMode::Fallback, false);
    let alice = user_name("alice");
    let fido = fido_proof();
    for factor in [KeyFactor::absent(), fido.factor()] {
        assert_eq!(
            decide(&p, &alice, factor, FaceOutcome::Matched),
            Verdict::Allow
        );
    }
    assert_eq!(
        decide(&p, &alice, fido.factor(), FaceOutcome::CameraUnavailable),
        Verdict::Allow
    );
    // The key replaces the face only when the camera is unavailable, never after a mismatch.
    assert_eq!(
        decide(&p, &alice, fido.factor(), FaceOutcome::NotMatched),
        Verdict::Refuse(RefuseReason::FaceNotMatched)
    );
    assert_eq!(
        decide(
            &p,
            &alice,
            KeyFactor::absent(),
            FaceOutcome::CameraUnavailable
        ),
        Verdict::Refuse(RefuseReason::CameraUnavailable)
    );
}

#[test]
fn test_hwk6_plain_stick_alone_is_always_refused() {
    let alice = user_name("alice");
    let stick = stick_proof();
    // The stick is accepted only by the key-and-face mode…
    for mode in [KeyMode::Off, KeyMode::KeyOnly, KeyMode::Fallback] {
        assert_eq!(
            KeyPolicy::new(mode, true, false),
            Err(PolicyError::PlainStickNeedsFace)
        );
    }
    // …and even a mode that does not opt in never lets it stand alone.
    for mode in [KeyMode::KeyOnly, KeyMode::Fallback] {
        let p = policy(mode, false);
        for face in [FaceOutcome::NotMatched, FaceOutcome::CameraUnavailable] {
            assert!(matches!(
                decide(&p, &alice, stick.factor(), face),
                Verdict::Refuse(_)
            ));
        }
    }
    let p = policy(KeyMode::KeyOnly, false);
    assert_eq!(
        decide(&p, &alice, stick.factor(), FaceOutcome::Matched),
        Verdict::Refuse(RefuseReason::PlainStickAlone)
    );
    let p = policy(KeyMode::Fallback, false);
    assert_eq!(
        decide(&p, &alice, stick.factor(), FaceOutcome::CameraUnavailable),
        Verdict::Refuse(RefuseReason::PlainStickAlone)
    );
    let p = policy(KeyMode::KeyAndFace, true);
    for face in [FaceOutcome::NotMatched, FaceOutcome::CameraUnavailable] {
        assert!(matches!(
            decide(&p, &alice, stick.factor(), face),
            Verdict::Refuse(_)
        ));
    }
}

#[test]
fn test_hwk6_a_proof_for_another_user_counts_for_nothing() {
    let bob = user_name("bob");
    let fido = fido_proof();
    let p = policy(KeyMode::KeyOnly, false);
    assert_eq!(
        decide(&p, &bob, fido.factor(), FaceOutcome::Matched),
        Verdict::Refuse(RefuseReason::KeyMissing)
    );
    let p = policy(KeyMode::Fallback, false);
    assert_eq!(
        decide(&p, &bob, fido.factor(), FaceOutcome::CameraUnavailable),
        Verdict::Refuse(RefuseReason::CameraUnavailable)
    );
}

#[test]
fn test_hwk6_mode_names_roundtrip() {
    for mode in [
        KeyMode::Off,
        KeyMode::KeyOnly,
        KeyMode::KeyAndFace,
        KeyMode::Fallback,
    ] {
        assert_eq!(KeyMode::parse(mode.as_str()), Some(mode));
    }
    assert_eq!(KeyMode::parse("key-only"), None);
    assert_eq!(KeyMode::Off.as_str(), "off");
    assert!(PolicyError::PlainStickNeedsFace.to_string().is_ascii());
}

/// HWK38 (review of PR #864): presence auto-unlock, which verifies the face only, is allowed in
/// `off` and `fallback` and never in the modes that require the key.
#[test]
fn test_hwk38_key_modes_forbid_presence_unlock() {
    use soos_hwkey::KeyMode;
    for (mode, allowed) in [
        (KeyMode::Off, true),
        (KeyMode::Fallback, true),
        (KeyMode::KeyOnly, false),
        (KeyMode::KeyAndFace, false),
    ] {
        assert_eq!(mode.allows_presence_unlock(), allowed, "{mode:?}");
    }
    assert_eq!(KeyMode::ALL.len(), 4, "every mode is covered above");
}

/// HWK41 (owner decision of 2026-12-19 on #817): the companion's remote unlock, which never
/// sees the key, is allowed in `off` and `fallback` and never in the modes that require the key
/// ("key required" means required everywhere).
#[test]
fn test_hwk41_key_modes_forbid_remote_unlock() {
    use soos_hwkey::KeyMode;
    for (mode, allowed) in [
        (KeyMode::Off, true),
        (KeyMode::Fallback, true),
        (KeyMode::KeyOnly, false),
        (KeyMode::KeyAndFace, false),
    ] {
        assert_eq!(mode.allows_remote_unlock(), allowed, "{mode:?}");
    }
    assert_eq!(KeyMode::ALL.len(), 4, "every mode is covered above");
}
