//! Contract tests of the per-user presence opt-in in `soos-enroll` (security review 2026-11-10,
//! DPRS-02 / GitHub #516; matrix DPRS-02n..DPRS-02q).
//!
//! A *new* enrollment (capture or import) defaults to presence off; replacing a template never
//! changes the user's earlier choice; `presence on|off|status` is the only way to change it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::path::PathBuf;
use std::sync::Arc;

use soos_biometric_store::{BiometricStore, MasterKey};
use soos_enrollment_cli::args::{ImportArgs, PresenceTargetArgs};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::{
    EnrollmentService, EMBEDDING_MODEL_VERSION, MODEL_ID_EMBEDDING,
};
use tempfile::{tempdir, TempDir};

const UID: u32 = 1000;

fn service() -> (TempDir, Arc<BiometricStore>, EnrollmentService) {
    let tmp = tempdir().unwrap();
    let key = MasterKey::load_or_create(tmp.path().join("master.key")).unwrap();
    let store = Arc::new(BiometricStore::new(tmp.path().join("biometrics"), key).unwrap());
    let service = EnrollmentService::new_store_only(Arc::clone(&store), false);
    (tmp, store, service)
}

fn import_args(tmp: &TempDir, uid: u32) -> ImportArgs {
    let file: PathBuf = tmp.path().join(format!("embedding-{uid}.json"));
    std::fs::write(&file, serde_json::to_string(&vec![0.042f32; 128]).unwrap()).unwrap();
    ImportArgs {
        uid: Some(uid),
        username: None,
        file,
        model_id: MODEL_ID_EMBEDDING.to_string(),
        model_version: EMBEDDING_MODEL_VERSION.to_string(),
    }
}

fn target(uid: u32) -> PresenceTargetArgs {
    PresenceTargetArgs {
        uid: Some(uid),
        username: None,
    }
}

/// DPRS-02n: a first import defaults to presence off.
#[test]
fn test_dprs02n_a_new_import_defaults_to_presence_off() {
    let (tmp, store, service) = service();
    service.import(&import_args(&tmp, UID)).unwrap();
    assert!(store.exists(UID).unwrap());
    assert!(!store.presence_enabled(UID));
    assert_eq!(service.presence_status(&target(UID)).unwrap(), (UID, false));
}

/// DPRS-02o: `presence on` opts in, `presence off` opts out, both idempotent.
#[test]
fn test_dprs02o_on_and_off_toggle_the_choice() {
    let (tmp, store, service) = service();
    service.import(&import_args(&tmp, UID)).unwrap();
    assert_eq!(service.set_presence(&target(UID), true).unwrap(), UID);
    service.set_presence(&target(UID), true).unwrap();
    assert!(store.presence_enabled(UID));
    service.set_presence(&target(UID), false).unwrap();
    assert!(!store.presence_enabled(UID));
}

/// DPRS-02p: replacing an opted-in user's template keeps the opt-in.
#[test]
fn test_dprs02p_replacing_a_template_keeps_the_choice() {
    let (tmp, store, service) = service();
    service.import(&import_args(&tmp, UID)).unwrap();
    service.set_presence(&target(UID), true).unwrap();
    service
        .import_with_overwrite(&import_args(&tmp, UID), true)
        .unwrap();
    assert!(
        store.presence_enabled(UID),
        "re-enrollment never flips the choice"
    );
}

/// DPRS-02q: a user with no template cannot be opted in or out, and the choice of another
/// user is untouched.
#[test]
fn test_dprs02q_a_user_without_a_template_is_refused() {
    let (tmp, store, service) = service();
    service.import(&import_args(&tmp, UID)).unwrap();
    for enabled in [true, false] {
        let err = service.set_presence(&target(UID + 1), enabled).unwrap_err();
        assert!(matches!(err, EnrollmentCliError::NotEnrolled(u) if u == UID + 1));
    }
    assert!(matches!(
        service.presence_status(&target(UID + 1)).unwrap_err(),
        EnrollmentCliError::NotEnrolled(_)
    ));
    assert!(!store.presence_enabled(UID));
}
