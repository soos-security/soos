//! GitHub #547 (GUI-01): the guided enrollment binds the face to the account typed in the
//! Username field. The UID is resolved from that name (never typed), root is never an
//! implicit target, and replacing a listed template needs an explicit confirmation.
//!
//! GitHub #551 (GUI-06): `--dev-store` can never be, contain, or sit inside the system store.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::path::Path;

use soos_gui::enrollment_target::{
    default_enrollment_username, replacement_needs_confirmation, require_primary_name,
    resolve_enrollment_target, EnrollmentTarget, EnrollmentTargetError,
};
use soos_gui::store_mode::{resolve_gui_store, GuiStoreError};
use tempfile::tempdir;

fn lookup(name: &str) -> Result<Option<u32>, String> {
    match name {
        "alice" => Ok(Some(1000)),
        "bob" => Ok(Some(1001)),
        "root" => Ok(Some(0)),
        "broken" => Err("nss backend unavailable".to_string()),
        _ => Ok(None),
    }
}

fn name_of(uid: u32) -> Option<String> {
    match uid {
        0 => Some("root".to_string()),
        1000 => Some("alice".to_string()),
        1001 => Some("bob".to_string()),
        _ => None,
    }
}

#[test]
fn test_gui01_target_uid_comes_from_the_typed_username() {
    assert_eq!(
        resolve_enrollment_target("bob", &lookup).unwrap(),
        EnrollmentTarget {
            uid: 1001,
            username: "bob".to_string(),
        }
    );
    assert_eq!(
        resolve_enrollment_target("  alice \t", &lookup).unwrap(),
        EnrollmentTarget {
            uid: 1000,
            username: "alice".to_string(),
        },
        "surrounding whitespace is ignored"
    );
}

#[test]
fn test_gui01_unknown_empty_or_unresolvable_username_is_refused() {
    assert_eq!(
        resolve_enrollment_target("", &lookup),
        Err(EnrollmentTargetError::EmptyUsername)
    );
    assert_eq!(
        resolve_enrollment_target("   ", &lookup),
        Err(EnrollmentTargetError::EmptyUsername)
    );
    assert_eq!(
        resolve_enrollment_target("mallory", &lookup),
        Err(EnrollmentTargetError::UnknownAccount("mallory".to_string()))
    );
    assert!(matches!(
        resolve_enrollment_target("broken", &lookup),
        Err(EnrollmentTargetError::Lookup(_))
    ));
}

#[test]
fn test_gui01_explicit_root_is_allowed_only_when_typed() {
    assert_eq!(
        resolve_enrollment_target("root", &lookup).unwrap().uid,
        0,
        "typing root is an explicit choice, like soos-enroll --username root"
    );
}

#[test]
fn test_gui01_default_username_never_targets_root_implicitly() {
    // Root session without an invoking user: no default, the operator must type a name.
    assert_eq!(default_enrollment_username(0, None, None, &name_of), "");
    // Root session started through sudo or pkexec: the invoking user.
    assert_eq!(
        default_enrollment_username(0, Some("1001"), None, &name_of),
        "bob"
    );
    assert_eq!(
        default_enrollment_username(0, None, Some("1000"), &name_of),
        "alice"
    );
    // SUDO_UID=0 (sudo from a root shell) is not an invoking user.
    assert_eq!(
        default_enrollment_username(0, Some("0"), None, &name_of),
        ""
    );
    // Malformed variables fail closed: no default.
    assert_eq!(
        default_enrollment_username(0, Some("x"), None, &name_of),
        ""
    );
    // A normal session targets its own user.
    assert_eq!(
        default_enrollment_username(1000, None, None, &name_of),
        "alice"
    );
    // A UID without a name gives no default.
    assert_eq!(default_enrollment_username(4242, None, None, &name_of), "");
}

#[test]
fn test_gui01_replacing_a_listed_template_needs_confirmation() {
    let enrolled = [1000, 1001];
    assert!(replacement_needs_confirmation(1001, &enrolled, None));
    assert!(
        replacement_needs_confirmation(1001, &enrolled, Some(1000)),
        "a confirmation is bound to the UID it names"
    );
    assert!(!replacement_needs_confirmation(1001, &enrolled, Some(1001)));
    assert!(
        !replacement_needs_confirmation(1002, &enrolled, None),
        "a first enrollment needs no confirmation"
    );
}

#[test]
fn test_gui01_card_has_no_free_uid_input() {
    let app = include_str!("../../src/app.rs");
    assert!(
        !app.contains("DragValue::new(&mut self.enrollment.target_uid)"),
        "the target UID is never typed"
    );
    assert!(
        !app.contains("self.enrollment.target_uid"),
        "the template UID comes from the resolved account only"
    );
    let state = include_str!("../../src/state.rs");
    assert!(
        !state.contains("target_uid: current_uid"),
        "the GUI UID is never the implicit target"
    );
}

#[test]
fn test_gui06_dev_store_equal_to_the_system_store_parent_is_refused() {
    let dir = tempdir().unwrap();
    let system = dir.path().join("var/lib/soos");
    std::fs::create_dir_all(system.join("biometrics")).unwrap();
    let key = system.join("master.key");
    let bio = system.join("biometrics");

    for candidate in [
        system.clone(),
        system.join("."),
        dir.path().join("var/lib/../lib/soos"),
        bio.clone(),
        bio.join("dev"),
        dir.path().join("var"),
    ] {
        let result = resolve_gui_store(&key, &bio, Some(&candidate));
        assert!(
            matches!(result, Err(GuiStoreError::DevStoreOverlapsSystemStore(_))),
            "{} must be refused, got {result:?}",
            candidate.display()
        );
    }
    assert!(
        !key.exists(),
        "no key is created in the system directory by a refused --dev-store"
    );
    assert!(
        !bio.join("dev").exists(),
        "a refused --dev-store creates no directory"
    );
}

#[test]
fn test_gui06_dev_store_through_a_symlink_is_refused() {
    let dir = tempdir().unwrap();
    let system = dir.path().join("system");
    std::fs::create_dir_all(system.join("biometrics")).unwrap();
    let link = dir.path().join("alias");
    std::os::unix::fs::symlink(&system, &link).unwrap();
    let result = resolve_gui_store(
        &system.join("master.key"),
        &system.join("biometrics"),
        Some(&link),
    );
    assert!(
        matches!(result, Err(GuiStoreError::DevStoreOverlapsSystemStore(_))),
        "got {result:?}"
    );
}

#[test]
fn test_gui06_separate_dev_store_is_still_accepted() {
    let dir = tempdir().unwrap();
    let system = dir.path().join("system");
    std::fs::create_dir_all(system.join("biometrics")).unwrap();
    let dev = dir.path().join("dev");
    let store = resolve_gui_store(
        &system.join("master.key"),
        &system.join("biometrics"),
        Some(&dev),
    )
    .unwrap();
    assert!(store.local().is_some());
    assert!(dev.join("master.key").is_file());
    assert!(!Path::new(&system.join("master.key")).exists());
}

#[test]
fn test_gui06_parent_dir_after_a_missing_component_is_refused() {
    let dir = tempdir().unwrap();
    let system = dir.path().join("var/lib/soos");
    std::fs::create_dir_all(system.join("biometrics")).unwrap();
    let key = system.join("master.key");
    let bio = system.join("biometrics");

    for candidate in [
        dir.path().join("missing/../var/lib/soos"),
        dir.path().join("missing/deeper/../../var/lib/soos"),
        dir.path().join("missing/../var/lib/soos/biometrics/dev"),
        dir.path().join("var/lib/soos/missing/.."),
    ] {
        let result = resolve_gui_store(&key, &bio, Some(&candidate));
        assert!(
            matches!(result, Err(GuiStoreError::DevStoreOverlapsSystemStore(_))),
            "{} must be refused, got {result:?}",
            candidate.display()
        );
        assert!(
            !key.exists(),
            "{} must not create a key in the system directory",
            candidate.display()
        );
    }
    assert!(
        !bio.join("dev").exists(),
        "a refused --dev-store creates no directory inside the system store"
    );
}

#[test]
fn test_gui01_alias_of_an_account_is_refused_before_binding() {
    // "bobby" is a second passwd entry for UID 1001, whose primary name is "bob": the
    // daemon compares against getpwuid_r(1001) and would refuse a template bound to "bobby".
    let alias_lookup = |name: &str| match name {
        "bobby" => Ok(Some(1001)),
        other => lookup(other),
    };
    let alias = resolve_enrollment_target("bobby", &alias_lookup).unwrap();
    assert_eq!(
        require_primary_name(&alias, &name_of),
        Err(EnrollmentTargetError::NotPrimaryName {
            typed: "bobby".to_string(),
            primary: "bob".to_string(),
        })
    );
    let primary = resolve_enrollment_target("bob", &lookup).unwrap();
    assert_eq!(require_primary_name(&primary, &name_of), Ok(()));
    let unnamed = EnrollmentTarget {
        uid: 4242,
        username: "ghost".to_string(),
    };
    assert_eq!(
        require_primary_name(&unnamed, &name_of),
        Err(EnrollmentTargetError::UnnamedUid(4242))
    );
    let app = include_str!("../../src/app.rs");
    assert!(
        app.contains("require_primary_name(&target, &system_name_of)"),
        "the GUI save path checks the primary name before binding"
    );
}
