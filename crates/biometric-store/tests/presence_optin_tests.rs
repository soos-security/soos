//! Contract tests of the per-user presence opt-in (security review 2026-11-10, DPRS-02 /
//! GitHub #516; matrix DPRS-02a..e).
//!
//! Owner ruling: presence becomes a per-user opt-in that defaults to **off for new enrollments
//! only**. A template that exists without a marker (every enrollment made before this feature)
//! keeps presence; the marker `<uid>.presence-off` is the only thing that turns it off, and it
//! fails closed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};

use soos_biometric_store::{
    BiometricStore, BiometricStoreError, BiometricTemplate, MasterKey, PRESENCE_OFF_SUFFIX,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

const UID: u32 = 1000;

fn store() -> (TempDir, BiometricStore) {
    let tmp = TempDir::new().unwrap();
    let store = BiometricStore::new(
        tmp.path().join("biometrics"),
        MasterKey::generate().unwrap(),
    )
    .unwrap();
    (tmp, store)
}

fn template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        "sface_2021dec".to_string(),
        "2.0.0".to_string(),
        1,
        Zeroizing::new(vec![0.1_f32; 128]),
    )
    .unwrap()
}

fn marker(tmp: &TempDir, uid: u32) -> std::path::PathBuf {
    tmp.path()
        .join("biometrics")
        .join(format!("{uid}{PRESENCE_OFF_SUFFIX}"))
}

#[test]
fn test_dprs02a_a_template_enrolled_by_the_plain_api_keeps_presence() {
    // The upgrade case: an enrollment made before this feature has no marker.
    let (tmp, store) = store();
    store.enroll(&template(UID)).unwrap();
    assert!(store.presence_enabled(UID));
    assert!(!marker(&tmp, UID).exists());
}

#[test]
fn test_dprs02b_a_new_enrollment_defaults_to_presence_off() {
    let (tmp, store) = store();
    store.enroll_with_presence_default(&template(UID)).unwrap();
    assert!(store.exists(UID).unwrap());
    assert!(!store.presence_enabled(UID));
    let meta = fs::symlink_metadata(marker(&tmp, UID)).unwrap();
    assert!(meta.is_file());
    assert_eq!(meta.len(), 0, "the marker carries no data");
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
}

#[test]
fn test_dprs02b_enroll_if_absent_defaults_to_presence_off_and_refuses_an_existing_user() {
    let (_tmp, store) = store();
    store
        .enroll_if_absent_with_presence_default(&template(UID))
        .unwrap();
    assert!(!store.presence_enabled(UID));
    let err = store
        .enroll_if_absent_with_presence_default(&template(UID))
        .unwrap_err();
    assert!(matches!(err, BiometricStoreError::AlreadyEnrolled(UID)));
}

#[test]
fn test_dprs02c_replacing_a_legacy_template_never_flips_presence_off() {
    // A user enrolled before the feature (no marker) re-enrolls: still opted in.
    let (_tmp, store) = store();
    store.enroll(&template(UID)).unwrap();
    store.enroll_with_presence_default(&template(UID)).unwrap();
    assert!(store.presence_enabled(UID));
}

#[test]
fn test_dprs02c_replacing_a_new_template_keeps_the_users_choice() {
    let (_tmp, store) = store();
    store.enroll_with_presence_default(&template(UID)).unwrap();
    store.set_presence_enabled(UID, true).unwrap();
    store.enroll_with_presence_default(&template(UID)).unwrap();
    assert!(
        store.presence_enabled(UID),
        "an opted-in user stays opted in"
    );
}

#[test]
fn test_dprs02d_opt_in_and_out_are_idempotent_and_per_user() {
    let (_tmp, store) = store();
    store.enroll_with_presence_default(&template(UID)).unwrap();
    store
        .enroll_with_presence_default(&template(UID + 1))
        .unwrap();
    store.set_presence_enabled(UID, true).unwrap();
    store.set_presence_enabled(UID, true).unwrap();
    assert!(store.presence_enabled(UID));
    assert!(
        !store.presence_enabled(UID + 1),
        "another user is unaffected"
    );
    store.set_presence_enabled(UID, false).unwrap();
    store.set_presence_enabled(UID, false).unwrap();
    assert!(!store.presence_enabled(UID));
}

#[test]
fn test_dprs02e_any_entry_at_the_marker_path_reads_as_off() {
    let (tmp, store) = store();
    store.enroll(&template(UID)).unwrap();
    // A dangling symlink, a directory: any entry type fails closed.
    symlink(tmp.path().join("nowhere"), marker(&tmp, UID)).unwrap();
    assert!(!store.presence_enabled(UID));
    fs::remove_file(marker(&tmp, UID)).unwrap();
    fs::create_dir(marker(&tmp, UID)).unwrap();
    assert!(!store.presence_enabled(UID));
}

#[test]
fn test_dprs02_marker_is_not_a_template() {
    // The marker must never be mistaken for, or counted as, an enrollment.
    let (_tmp, store) = store();
    store.set_presence_enabled(UID, false).unwrap();
    assert!(!store.has_enrolled_template().unwrap());
    assert!(store.list_enrolled().unwrap().is_empty());
}
