//! Contractual tests for the persisted face back-off store (security review 2026-11-10,
//! GitHub #507 / DDEC-01, `AI/architect_spec_face_backoff.md` §2.3, §8, plan-evaluator
//! findings F2/F3/F4).
//!
//! `FaceBackoffStore::open` is infallible (`-> Self`, F3: no new error type) and treats a
//! rejected or uncreatable `state_dir` *exactly* like an unreadable, oversize or malformed
//! state file: logged once, degraded to an in-memory-only `FaceBackoff`, and the daemon must
//! never fail to start or lock the owner out of face authentication because of it
//! (caveat `G202-01`). The directory contract mirrors
//! `crates/biometric-store/src/store.rs`'s `validate_store_dir` / `create_store_dir`: a real
//! directory (not a symlink), owned by root or by `euid`, neither group- nor world-writable,
//! created at mode `0700` when missing.
//!
//! This whole file is expected to fail to *compile* until `crates/daemon/src/backoff_store.rs`
//! exists (TDD Red evidence, spec §8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions, unwrap and indexing"
)]

use crate::common;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use soos_daemon::backoff_store::{
    FaceBackoffStore, DEFAULT_STATE_DIR, FACE_BACKOFF_FILE_NAME, MAX_FACE_BACKOFF_FILE_BYTES,
};
use soos_policy::{BackoffDecision, FaceBackoffConfig};
use tempfile::TempDir;

/// Short-magnitude config so a few `record_veto` calls reliably cool down.
fn config() -> FaceBackoffConfig {
    FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 1_000_000_000,
        max_cooldown_ns: 8_000_000_000,
        decay_ns: 1_000_000_000_000,
        max_tracked_uids: 16,
    }
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o7777
}

/// Lists entries of `dir`, or an empty vec if `dir` does not exist (never panics on NotFound).
fn entries_of(dir: &Path) -> Vec<std::ffi::OsString> {
    match fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.file_name()).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => panic!("unexpected error listing {}: {e}", dir.display()),
    }
}

// ---------------------------------------------------------------------------
// Constants (sanity, §4)
// ---------------------------------------------------------------------------

#[test]
fn test_backoff_store_constants_match_the_spec() {
    assert_eq!(DEFAULT_STATE_DIR, "/var/lib/soos/state");
    assert_eq!(FACE_BACKOFF_FILE_NAME, "face-backoff.state");
    assert_eq!(MAX_FACE_BACKOFF_FILE_BYTES, 65_536);
}

// ---------------------------------------------------------------------------
// Happy path: persistence round-trip on a TempDir (never touches /var/lib/soos)
// ---------------------------------------------------------------------------

#[test]
fn test_happy_path_persists_and_reloads_across_a_restart() {
    let temp = TempDir::new().expect("tempdir");
    let state_dir = temp.path().join("state");

    let store = FaceBackoffStore::open(&state_dir, config(), 0);
    assert_eq!(store.check(1000, 0), BackoffDecision::Allowed);
    let decision = store.record_veto(1000, 0);
    assert!(
        matches!(decision, BackoffDecision::CoolingDown { .. }),
        "with free_vetoes == 0 the first veto must cool down, got {decision:?}"
    );

    let state_file = state_dir.join(FACE_BACKOFF_FILE_NAME);
    assert!(
        state_file.exists(),
        "a successful veto must persist the state file"
    );
    assert_eq!(
        mode_of(&state_file) & 0o777,
        0o600,
        "the persisted state file must be mode 0600"
    );

    // Simulating a daemon restart: a fresh store over the same directory recovers the
    // cool-down instead of starting clean.
    let reopened = FaceBackoffStore::open(&state_dir, config(), 0);
    assert!(
        matches!(reopened.check(1000, 0), BackoffDecision::CoolingDown { .. }),
        "the cool-down must survive a restart (persisted under /var/lib/soos/state, #507)"
    );
}

#[test]
fn test_happy_path_creates_missing_state_dir_at_mode_0700() {
    let temp = TempDir::new().expect("tempdir");
    let state_dir = temp.path().join("nested").join("state");
    assert!(!state_dir.exists(), "the directory must start out missing");

    let store = FaceBackoffStore::open(&state_dir, config(), 0);
    assert!(
        state_dir.is_dir(),
        "a missing state_dir must be created by open()"
    );
    assert_eq!(
        mode_of(&state_dir),
        0o700,
        "a freshly created state_dir must be mode 0700"
    );

    // The directory was accepted (not degraded): a veto must actually persist through it.
    store.record_veto(1000, 0);
    assert!(
        state_dir.join(FACE_BACKOFF_FILE_NAME).exists(),
        "an accepted, freshly created state_dir must receive the persisted state file"
    );
}

// ---------------------------------------------------------------------------
// F4 rejection test 1: state_dir is a symlink to a TempDir
// ---------------------------------------------------------------------------

#[test]
fn test_symlinked_state_dir_degrades_without_panicking_and_never_writes_through_it() {
    let temp = TempDir::new().expect("tempdir");
    let real_target = temp.path().join("real_target");
    fs::create_dir(&real_target).expect("mkdir real_target");
    let link = temp.path().join("state_link");
    std::os::unix::fs::symlink(&real_target, &link).expect("symlink");

    let (log, _guard) = common::capture_logs();
    let store = FaceBackoffStore::open(&link, config(), 0);

    // The in-memory escalation still works even though persistence is degraded.
    let decision = store.record_veto(1000, 0);
    assert!(
        matches!(decision, BackoffDecision::CoolingDown { .. }),
        "the degraded store must still serve the in-memory escalation, got {decision:?}"
    );

    assert!(
        entries_of(&real_target).is_empty(),
        "a symlinked state_dir must never be written through: found {:?}",
        entries_of(&real_target)
    );
    assert!(
        link.join(FACE_BACKOFF_FILE_NAME)
            .symlink_metadata()
            .is_err(),
        "no state file must appear via the rejected symlink either"
    );
    assert!(
        log.contents().to_lowercase().contains("warn"),
        "a degraded directory must log a warning, got: {}",
        log.contents()
    );
}

// ---------------------------------------------------------------------------
// F4 rejection test 2: existing state_dir is world- or group-writable
// ---------------------------------------------------------------------------

#[test]
fn test_world_or_group_writable_state_dir_degrades_without_panicking_and_never_writes_through_it() {
    for bad_mode in [0o777u32, 0o770u32] {
        let temp = TempDir::new().expect("tempdir");
        let state_dir = temp.path().join("insecure_state");
        fs::create_dir(&state_dir).expect("mkdir");
        fs::set_permissions(&state_dir, fs::Permissions::from_mode(bad_mode)).expect("chmod");

        let store = FaceBackoffStore::open(&state_dir, config(), 0);
        let decision = store.record_veto(1000, 0);
        assert!(
            matches!(decision, BackoffDecision::CoolingDown { .. }),
            "mode {bad_mode:o}: the degraded store must still cool down in memory"
        );

        assert!(
            !state_dir.join(FACE_BACKOFF_FILE_NAME).exists(),
            "mode {bad_mode:o}: no state file must be written into a rejected directory"
        );
        assert_eq!(
            mode_of(&state_dir),
            bad_mode,
            "mode {bad_mode:o}: a rejected directory's permissions must never be rewritten"
        );
    }
}

// ---------------------------------------------------------------------------
// F4 rejection test 3: existing state_dir owned by a different UID (root-conditional, mirrors
// crates/biometric-store/tests/directory_validation_tests.rs::test_new_ownership_rule_against_effective_uid)
// ---------------------------------------------------------------------------

#[test]
fn test_foreign_owned_state_dir_degrades_without_panicking_and_never_writes_through_it() {
    let temp = TempDir::new().expect("tempdir");
    let euid = fs::metadata(temp.path()).expect("metadata").uid();

    // Root-conditional, mirrors
    // crates/biometric-store/tests/directory_validation_tests.rs::test_new_ownership_rule_against_effective_uid:
    // the foreign-owner branch below is simply not exercised when not running as root.
    if euid != 0 {
        return;
    }

    let foreign = temp.path().join("foreign_state");
    fs::create_dir(&foreign).expect("mkdir");
    fs::set_permissions(&foreign, fs::Permissions::from_mode(0o700)).expect("chmod");
    std::os::unix::fs::chown(&foreign, Some(65534), None).expect("chown to nobody");

    let store = FaceBackoffStore::open(&foreign, config(), 0);
    let decision = store.record_veto(1000, 0);
    assert!(
        matches!(decision, BackoffDecision::CoolingDown { .. }),
        "the degraded store must still cool down in memory"
    );
    assert!(
        !foreign.join(FACE_BACKOFF_FILE_NAME).exists(),
        "no state file must be written into a foreign-owned directory"
    );
    assert_eq!(
        mode_of(&foreign),
        0o700,
        "a rejected directory's permissions must never be rewritten"
    );
}

// ---------------------------------------------------------------------------
// Degraded store never blocks: open() never panics regardless of the rejection reason
// ---------------------------------------------------------------------------

#[test]
fn test_open_never_panics_on_a_regular_file_in_place_of_a_directory() {
    let temp = TempDir::new().expect("tempdir");
    let not_a_dir = temp.path().join("state_is_a_file");
    fs::write(&not_a_dir, b"not a directory").expect("write file");

    let store = FaceBackoffStore::open(&not_a_dir, config(), 0);
    // Even a nonsensical state_dir must degrade to the in-memory escalation rather than
    // panicking or blocking daemon startup (caveat G202-01).
    let decision = store.record_veto(1000, 0);
    assert!(matches!(decision, BackoffDecision::CoolingDown { .. }));
}

// ---------------------------------------------------------------------------
// check() is wired to the persisted escalation (not a dummy pass-through)
// ---------------------------------------------------------------------------

#[test]
fn test_check_reflects_the_cooldown_recorded_by_record_veto() {
    let temp = TempDir::new().expect("tempdir");
    let state_dir = temp.path().join("state");
    let store = FaceBackoffStore::open(&state_dir, config(), 0);

    assert_eq!(store.check(1000, 0), BackoffDecision::Allowed);
    store.record_veto(1000, 0);
    assert!(matches!(
        store.check(1000, 0),
        BackoffDecision::CoolingDown { .. }
    ));
    // A different UID is tracked independently.
    assert_eq!(store.check(2000, 0), BackoffDecision::Allowed);
}

#[test]
fn test_oversize_state_file_is_ignored_not_read() {
    let temp = TempDir::new().expect("tempdir");
    let state_dir = temp.path().join("state");
    fs::create_dir(&state_dir).expect("mkdir");
    fs::set_permissions(&state_dir, fs::Permissions::from_mode(0o700)).expect("chmod");
    let oversized = vec![b'0'; usize::try_from(MAX_FACE_BACKOFF_FILE_BYTES).unwrap() + 1];
    fs::write(state_dir.join(FACE_BACKOFF_FILE_NAME), &oversized).expect("write oversize state");

    // Must not panic or hang reading an oversize file; degrades to an empty in-memory state.
    let store = FaceBackoffStore::open(&state_dir, config(), 0);
    assert_eq!(store.check(1000, 0), BackoffDecision::Allowed);
}
