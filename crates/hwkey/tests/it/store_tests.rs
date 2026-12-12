//! HWK2: store rules (bounds, duplicates, revocation) and the strict canonical codec.

use crate::support::{key_id, user_name, SoftKey};
use soos_hwkey::{
    CredentialRecord, CredentialStore, KeyKind, KeyStatus, Label, PadSecret, StoreError,
    MAX_KEYS_PER_USER, MAX_RECORDS, MAX_STORE_BYTES, STORE_HEADER,
};

fn fido(seed: u8, kid: u8, user: &str, label: &str) -> CredentialRecord {
    SoftKey::new(seed, &[seed; 24]).record(key_id(kid), user, label)
}

#[test]
fn test_hwk2_enroll_list_and_revoke() {
    let mut store = CredentialStore::new();
    store.enroll(fido(1, 1, "alice", "main")).unwrap();
    store.enroll(fido(2, 2, "alice", "backup")).unwrap();
    assert_eq!(store.len(), 2);
    assert_eq!(store.allow_list(&user_name("alice")).len(), 2);
    store.revoke(&key_id(1)).unwrap();
    assert_eq!(store.revoke(&key_id(1)), Err(StoreError::AlreadyRevoked));
    assert_eq!(store.revoke(&key_id(9)), Err(StoreError::NotFound));
    // A revoked key stays listed (audit) but is never offered again.
    assert_eq!(store.allow_list(&user_name("alice")), vec![&[2u8; 24][..]]);
    let listing = store.listing();
    assert_eq!(listing.len(), 2);
    assert_eq!(listing[0].status, KeyStatus::Revoked);
    assert_eq!(listing[0].kind, KeyKind::Fido2);
    assert_eq!(listing[0].label.as_str(), "main");
    assert_eq!(listing[1].status, KeyStatus::Active);
    assert!(!listing[1].compromised);
}

#[test]
fn test_hwk2_duplicates_are_refused() {
    let mut store = CredentialStore::new();
    store.enroll(fido(1, 1, "alice", "main")).unwrap();
    assert_eq!(
        store.enroll(fido(2, 1, "alice", "other")),
        Err(StoreError::DuplicateKeyId)
    );
    assert_eq!(
        store.enroll(fido(2, 2, "alice", "main")),
        Err(StoreError::DuplicateLabel)
    );
    // The same physical credential enrolled twice (even for another user) is refused.
    assert_eq!(
        store.enroll(fido(1, 3, "bob", "main")),
        Err(StoreError::DuplicateCredential)
    );
    // The same label for another user is fine.
    store.enroll(fido(4, 4, "bob", "main")).unwrap();
}

#[test]
fn test_hwk2_store_is_bounded() {
    let mut store = CredentialStore::new();
    for i in 0..MAX_KEYS_PER_USER as u8 {
        store
            .enroll(fido(i + 1, i + 1, "alice", &format!("k{i}")))
            .unwrap();
    }
    let extra = MAX_KEYS_PER_USER as u8 + 1;
    assert_eq!(
        store.enroll(fido(extra, extra, "alice", "extra")),
        Err(StoreError::TooManyForUser)
    );
    let mut full = CredentialStore::new();
    for i in 0..MAX_RECORDS {
        let n = (i + 1) as u8;
        full.enroll(fido(n, n, &format!("u{i}"), "k")).unwrap();
    }
    assert_eq!(
        full.enroll(fido(0x70, 0x70, "late", "k")),
        Err(StoreError::Full)
    );
}

#[test]
fn test_hwk2_codec_roundtrip_is_canonical() {
    let mut store = CredentialStore::new();
    store.enroll(fido(1, 1, "alice", "main")).unwrap();
    let (stick, _pad) = CredentialRecord::plain_stick(
        key_id(2),
        user_name("alice"),
        Label::parse("usb").unwrap(),
        &PadSecret::from_bytes([9; 32]).unwrap(),
    );
    store.enroll(stick).unwrap();
    store.revoke(&key_id(1)).unwrap();
    let text = store.encode();
    assert!(text.starts_with(STORE_HEADER));
    let decoded = CredentialStore::decode(text.as_bytes()).unwrap();
    assert_eq!(decoded.encode(), text);
    assert_eq!(decoded.listing(), store.listing());
    assert_eq!(
        CredentialStore::decode(format!("{STORE_HEADER}\n").as_bytes())
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn test_hwk2_codec_refuses_anything_non_canonical() {
    let mut store = CredentialStore::new();
    store.enroll(fido(1, 1, "alice", "main")).unwrap();
    let text = store.encode();
    let mutations = [
        String::new(),
        text.replacen(STORE_HEADER, "soos-hwkey-store v2", 1),
        text.trim_end().to_string(),
        format!("{text}\n"),
        text.replace(" active ", " Active "),
        text.replace(" 0\n", " 00\n"),
        text.replace(" main ", " main  "),
        format!("{text}junk\n"),
        text.replacen("fido2", "fido3", 1),
    ];
    for bad in mutations {
        assert_eq!(
            CredentialStore::decode(bad.as_bytes()),
            Err(StoreError::Malformed),
            "{bad:?}"
        );
    }
    let huge = vec![b'a'; MAX_STORE_BYTES + 1];
    assert_eq!(CredentialStore::decode(&huge), Err(StoreError::TooLarge));
    // Two records breaking a store rule are refused as a whole.
    let line = text.lines().nth(1).unwrap();
    let doubled = format!("{STORE_HEADER}\n{line}\n{line}\n");
    assert!(CredentialStore::decode(doubled.as_bytes()).is_err());
}

#[test]
fn test_hwk2_store_errors_are_english() {
    for error in [
        StoreError::Full,
        StoreError::TooManyForUser,
        StoreError::DuplicateKeyId,
        StoreError::DuplicateLabel,
        StoreError::DuplicateCredential,
        StoreError::NotFound,
        StoreError::AlreadyRevoked,
        StoreError::NotActive,
        StoreError::CounterRegression,
        StoreError::TooLarge,
        StoreError::Malformed,
    ] {
        assert!(error.to_string().is_ascii());
    }
}

proptest::proptest! {
    /// Arbitrary bytes never panic the decoders, and whatever decodes is canonical.
    #[test]
    fn test_hwk2_decoders_never_panic(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..512)) {
        if let Ok(store) = CredentialStore::decode(&bytes) {
            let encoded = store.encode();
            proptest::prop_assert_eq!(encoded.as_bytes(), bytes.as_slice());
        }
        let _ = soos_hwkey::decode_stick_pad(&bytes);
    }
}

/// Review MINOR-5 of #817: revoked records can be purged, so they never fill the store for
/// good; active records stay, in order, and a full store accepts a new key after a purge.
#[test]
fn test_hwk2_purge_revoked_frees_the_store() {
    let mut full = CredentialStore::new();
    for i in 0..MAX_RECORDS {
        let n = (i + 1) as u8;
        full.enroll(fido(n, n, &format!("u{i}"), "k")).unwrap();
    }
    assert_eq!(full.purge_revoked(), 0);
    assert_eq!(full.len(), MAX_RECORDS);
    full.revoke(&key_id(3)).unwrap();
    full.revoke(&key_id(5)).unwrap();
    assert_eq!(
        full.enroll(fido(0x70, 0x70, "late", "k")),
        Err(StoreError::Full)
    );
    assert_eq!(full.purge_revoked(), 2);
    assert_eq!(full.len(), MAX_RECORDS - 2);
    assert!(full.get(&key_id(3)).is_none() && full.get(&key_id(5)).is_none());
    assert!(full.listing().iter().all(|l| l.status == KeyStatus::Active));
    let order: Vec<_> = full.listing().iter().map(|l| l.key_id).collect();
    assert_eq!(order[..3], [key_id(1), key_id(2), key_id(4)]);
    full.enroll(fido(0x70, 0x70, "late", "k")).unwrap();
    // The purged store still round-trips through the canonical codec.
    assert_eq!(
        CredentialStore::decode(full.encode().as_bytes()).unwrap(),
        full
    );
}
