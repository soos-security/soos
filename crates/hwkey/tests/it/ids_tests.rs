//! HWK1: bounded identifiers; secrets and credential material never appear in `Debug`.

use crate::support::SoftKey;
use soos_hwkey::{
    CredentialId, IdError, KeyId, Label, PublicKey, UserName, MAX_CREDENTIAL_ID_BYTES,
};

#[test]
fn test_hwk1_key_id_hex_roundtrip_and_bounds() {
    let id = KeyId::from_bytes([0xab; 16]).unwrap();
    let hex = id.to_hex();
    assert_eq!(hex, "ab".repeat(16));
    assert_eq!(KeyId::parse(&hex).unwrap(), id);
    assert_eq!(KeyId::from_bytes([0; 16]), Err(IdError::AllZero));
    assert_eq!(KeyId::parse(&"AB".repeat(16)), Err(IdError::Hex));
    assert_eq!(KeyId::parse("abcd"), Err(IdError::Hex));
    assert_eq!(KeyId::parse(&"0".repeat(32)), Err(IdError::AllZero));
}

#[test]
fn test_hwk1_user_name_and_label_are_strict() {
    for good in ["alice", "a", "bob_2", "x.y-z", "_svc"] {
        assert_eq!(UserName::parse(good).unwrap().as_str(), good);
    }
    for bad in [
        "",
        "-dash",
        "has space",
        "émile",
        "a/b",
        &"a".repeat(33),
        "a\n",
    ] {
        assert_eq!(UserName::parse(bad), Err(IdError::UserName), "{bad:?}");
    }
    for good in ["yubikey", "backup-key", "Pico_2.fido"] {
        assert_eq!(Label::parse(good).unwrap().as_str(), good);
    }
    for bad in ["", "two words", "tab\t", &"k".repeat(33), "naïve"] {
        assert_eq!(Label::parse(bad), Err(IdError::Label), "{bad:?}");
    }
}

#[test]
fn test_hwk1_credential_id_and_public_key_bounds() {
    assert!(CredentialId::new(&[1]).is_ok());
    assert!(CredentialId::new(&vec![7; MAX_CREDENTIAL_ID_BYTES]).is_ok());
    assert_eq!(CredentialId::new(&[]), Err(IdError::CredentialIdLength));
    assert_eq!(
        CredentialId::new(&vec![7; MAX_CREDENTIAL_ID_BYTES + 1]),
        Err(IdError::CredentialIdLength)
    );
    let soft = SoftKey::new(0x21, b"cred");
    let key = soft.public_key();
    assert_eq!(PublicKey::from_sec1(key.as_bytes()).unwrap(), key);
    let mut off_curve = *key.as_bytes();
    off_curve[64] ^= 1;
    assert_eq!(PublicKey::from_sec1(&off_curve), Err(IdError::PublicKey));
    assert_eq!(
        PublicKey::from_sec1(&key.as_bytes()[..33]),
        Err(IdError::PublicKey)
    );
}

#[test]
fn test_hwk1_debug_never_shows_credential_material() {
    let soft = SoftKey::new(0x22, &[0x5a; 40]);
    let record = soft.record(KeyId::from_bytes([3; 16]).unwrap(), "alice", "yubikey");
    let debug = format!(
        "{record:?} {:?} {:?}",
        soft.public_key(),
        CredentialId::new(&[0x5a; 40]).unwrap()
    );
    assert!(
        !debug.contains(&"5a".repeat(4)),
        "credential id leaked: {debug}"
    );
    assert!(!debug.contains("90, 90"), "credential id leaked: {debug}");
    let point_hex: String = soft.public_key().as_bytes()[1..9]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(!debug.contains(&point_hex), "public key leaked: {debug}");
    assert!(debug.contains("redacted"));
}

#[test]
fn test_hwk1_errors_are_english_and_carry_no_value() {
    for error in [
        IdError::AllZero,
        IdError::Hex,
        IdError::UserName,
        IdError::Label,
        IdError::CredentialIdLength,
        IdError::PublicKey,
    ] {
        let text = error.to_string();
        assert!(!text.is_empty() && text.is_ascii(), "{text}");
    }
}
