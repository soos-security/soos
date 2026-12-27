//! Contract tests of the "enrolled with a colour camera" mark of a template (matrix CCO15): it is
//! authenticated with the payload, optional, and unknown for templates written before it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey};
use zeroize::Zeroizing;

fn template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        "sface_2021dec".to_string(),
        "1.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.5; 128]),
    )
    .unwrap()
}

/// CCO15: the mark round-trips; without it the bytes carry no new key, so an older template (and
/// an older reader) sees exactly the former format.
#[test]
fn test_cco15_mark_round_trips_and_is_absent_by_default() {
    let plain = template(1000);
    assert!(!plain.colour_camera);
    let bytes = plain.to_cbor().unwrap();
    assert!(!bytes.windows(13).any(|w| w == b"colour_camera"));
    assert!(!BiometricTemplate::from_cbor(&bytes).unwrap().colour_camera);

    let marked = template(1000).with_colour_camera(true);
    let bytes = marked.to_cbor().unwrap();
    assert!(bytes.windows(13).any(|w| w == b"colour_camera"));
    assert_eq!(BiometricTemplate::from_cbor(&bytes).unwrap(), marked);
}

/// CCO15: the store lists the templates without the mark, sorted, and still returns them.
#[test]
fn test_cco15_store_reports_the_mark_and_still_accepts_old_templates() {
    let dir = tempfile::tempdir().unwrap();
    let store = BiometricStore::new(
        dir.path().join("biometrics"),
        MasterKey::generate().unwrap(),
    )
    .unwrap();
    store.enroll(&template(1002)).unwrap();
    store
        .enroll(&template(1001).with_colour_camera(true))
        .unwrap();
    store.enroll(&template(1000)).unwrap();
    assert_eq!(
        store.uids_without_colour_camera().unwrap(),
        vec![1000, 1002]
    );
    assert!(store.get(1000).unwrap().is_some());
}
