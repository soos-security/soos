//! GitHub #499 (BSTO-01): a template records the account name it was enrolled for, inside the
//! AEAD-authenticated payload, so that an account that later reuses the UID does not inherit
//! the face of the deleted account.
//!
//! Templates written before the binding carry no account name and stay readable (`Unbound`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and slicing"
)]

use soos_biometric_store::{
    classify_account_binding, validate_account_name, AccountBinding, BiometricStore,
    BiometricStoreError, BiometricTemplate, MasterKey, TemplateAccount, TemplateMetadata,
    MAX_ACCOUNT_NAME_LEN,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

fn template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        "sface_2021dec".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.25f32; 128]),
    )
    .unwrap()
}

fn store(temp: &TempDir) -> BiometricStore {
    BiometricStore::new(temp.path().join("bio"), MasterKey::generate().unwrap()).unwrap()
}

#[test]
fn test_bsto01_new_template_is_unbound() {
    assert_eq!(template(1001).account, None);
}

#[test]
fn test_bsto01_with_account_records_the_name() {
    let bound = template(1001).with_account("alice").unwrap();
    assert_eq!(bound.account.as_deref(), Some("alice"));
    assert_eq!(bound.uid, 1001);
}

#[test]
fn test_bsto01_account_name_validation() {
    for good in ["alice", "a", "user.name-1_2", "svc$"] {
        assert!(
            validate_account_name(good).is_ok(),
            "{good:?} must be accepted"
        );
    }
    let too_long = "a".repeat(MAX_ACCOUNT_NAME_LEN + 1);
    let max = "a".repeat(MAX_ACCOUNT_NAME_LEN);
    assert!(validate_account_name(&max).is_ok());
    for bad in [
        "",
        too_long.as_str(),
        "ali\nce",
        "ali\0ce",
        "al:ice",
        "al/ice",
        "\u{7f}x",
    ] {
        assert!(
            matches!(
                validate_account_name(bad),
                Err(BiometricStoreError::InvalidMetadata(_))
            ),
            "{bad:?} must be refused"
        );
        assert!(
            template(1).with_account(bad).is_err(),
            "{bad:?} must be refused by with_account"
        );
    }
}

#[test]
fn test_bsto01_account_survives_the_cbor_round_trip() {
    let bound = template(1002).with_account("alice").unwrap();
    let back = BiometricTemplate::from_cbor(&bound.to_cbor().unwrap()).unwrap();
    assert_eq!(back.account.as_deref(), Some("alice"));
    assert_eq!(back, bound);
}

#[test]
fn test_bsto01_unbound_template_bytes_are_unchanged_and_metadata_still_reads() {
    let unbound = template(1003);
    let bound = template(1003).with_account("alice").unwrap();
    let unbound_cbor = unbound.to_cbor().unwrap();
    let bound_cbor = bound.to_cbor().unwrap();
    assert!(
        bound_cbor.len() > unbound_cbor.len(),
        "the account name is serialized only when present"
    );
    let back = BiometricTemplate::from_cbor(&unbound_cbor).unwrap();
    assert_eq!(back.account, None);
    // The metadata view ignores the account field.
    let meta = TemplateMetadata::from_cbor(&bound_cbor).unwrap();
    assert_eq!(meta.uid, 1003);
    assert_eq!(meta.embedding_dim, 128);
}

#[test]
fn test_bsto01_store_round_trip_and_get_template_account() {
    let temp = TempDir::new().unwrap();
    let s = store(&temp);
    s.enroll(&template(1004).with_account("alice").unwrap())
        .unwrap();
    s.enroll(&template(1005)).unwrap();

    assert_eq!(
        s.get(1004).unwrap().unwrap().account.as_deref(),
        Some("alice")
    );
    assert_eq!(
        s.get_template_account(1004).unwrap(),
        Some(TemplateAccount {
            uid: 1004,
            account: Some("alice".to_string()),
        })
    );
    assert_eq!(
        s.get_template_account(1005).unwrap(),
        Some(TemplateAccount {
            uid: 1005,
            account: None,
        })
    );
    assert_eq!(s.get_template_account(4242).unwrap(), None);
}

#[test]
fn test_bsto01_get_template_account_refuses_uid_mismatch() {
    let temp = TempDir::new().unwrap();
    let s = store(&temp);
    s.enroll(&template(1006).with_account("alice").unwrap())
        .unwrap();
    std::fs::rename(
        s.template_path(1006).unwrap(),
        s.template_path(1007).unwrap(),
    )
    .unwrap();
    assert!(s.get_template_account(1007).is_err());
}

#[test]
fn test_bsto01_classify_account_binding() {
    assert_eq!(
        classify_account_binding(Some("alice"), Some("alice")),
        AccountBinding::Bound
    );
    assert_eq!(
        classify_account_binding(Some("alice"), Some("bob")),
        AccountBinding::Mismatch
    );
    assert_eq!(
        classify_account_binding(Some("alice"), Some("Alice")),
        AccountBinding::Mismatch,
        "the comparison is exact"
    );
    assert_eq!(
        classify_account_binding(Some("alice"), Some("alice ")),
        AccountBinding::Mismatch
    );
    assert_eq!(
        classify_account_binding(Some("alice"), None),
        AccountBinding::NoAccount
    );
    assert_eq!(
        classify_account_binding(None, Some("bob")),
        AccountBinding::Unbound
    );
    assert_eq!(
        classify_account_binding(None, None),
        AccountBinding::Unbound
    );

    assert!(AccountBinding::Bound.is_usable());
    assert!(AccountBinding::Unbound.is_usable());
    assert!(!AccountBinding::Mismatch.is_usable());
    assert!(!AccountBinding::NoAccount.is_usable());
}

#[test]
fn test_bsto01_debug_shows_account_but_never_embedding() {
    let bound = template(1008).with_account("alice").unwrap();
    let text = format!("{bound:?}");
    assert!(text.contains("alice"));
    assert!(!text.contains("0.25"));
}
