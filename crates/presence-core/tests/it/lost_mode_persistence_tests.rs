//! LMV1–LMV4 (GitHub #908, owner decisions of 2026-12-23; spec
//! `AI/architect_spec_lost_mode_v2.md` sections 2.2 and 3.1): the persistent lost-mode latch, the
//! upgrade path from the runtime latch, and the pure edge of the lock on arming.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::path::Path;

use proptest::prelude::*;
use soos_presence_core::lost_mode::{
    LostMode, LostModeArm, LostModeLockEdge, LOST_MODE_FLAG, LOST_MODE_LOCK_ATTEMPTS,
    LOST_MODE_STATE_DIR, LOST_MODE_STATE_DIR_MODE,
};
use soos_presence_core::switch::PresenceSwitch;

/// A runtime directory and a persistent state directory, both empty.
fn dirs() -> (tempfile::TempDir, tempfile::TempDir) {
    (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
}

fn latch(runtime: &Path, state: &Path) -> LostMode {
    LostMode::new(runtime.to_path_buf()).with_state_dir(state.to_path_buf())
}

/// LMV1: the production location is persistent, root-owned storage under the daemon's
/// `StateDirectory`, never `/run` (cleared by a reboot) and never `/etc/soos` (caveat G302-05).
#[test]
fn test_lmv1_state_dir_is_persistent_and_group_readable_only() {
    assert_eq!(LOST_MODE_STATE_DIR, "/var/lib/soos/latch");
    assert_eq!(LOST_MODE_STATE_DIR_MODE, 0o750);
    assert!(!LOST_MODE_STATE_DIR.starts_with("/run"));
    assert!(!LOST_MODE_STATE_DIR.starts_with("/etc"));
}

/// LMV1: with a state directory, arming writes the latch there (not in the runtime directory),
/// and the runtime directory stays the place of the dead-man stamp (`dir()`).
#[test]
fn test_lmv1_arm_writes_the_persistent_latch() {
    let (runtime, state) = dirs();
    let lost = latch(runtime.path(), state.path());
    assert_eq!(lost.dir(), runtime.path());
    assert_eq!(lost.state_dir(), Some(state.path()));
    assert_eq!(lost.latch_dir(), state.path());
    assert!(!lost.is_engaged());
    assert_eq!(lost.arm().unwrap(), LostModeArm::Armed);
    assert!(state.path().join(LOST_MODE_FLAG).exists());
    assert!(!runtime.path().join(LOST_MODE_FLAG).exists());
    assert!(lost.is_engaged());
    assert_eq!(lost.arm().unwrap(), LostModeArm::AlreadyArmed);
}

/// LMV1: a reboot clears `/run` but not the persistent latch: a fresh latch object over an
/// emptied runtime directory still reads armed.
#[test]
fn test_lmv1_latch_survives_a_cleared_runtime_directory() {
    let (runtime, state) = dirs();
    latch(runtime.path(), state.path()).arm().unwrap();
    // "Reboot": the runtime directory is a new, empty tmpfs.
    let fresh_runtime = tempfile::tempdir().unwrap();
    let after_boot = latch(fresh_runtime.path(), state.path());
    assert!(after_boot.is_engaged());
    // A daemon restart (same directories) keeps it as well.
    assert!(latch(runtime.path(), state.path()).is_engaged());
}

/// LMV2: either location armed counts as armed, and every odd entry fails closed in either.
#[test]
fn test_lmv2_either_location_engages_and_fails_closed() {
    let (runtime, state) = dirs();
    let lost = latch(runtime.path(), state.path());
    std::fs::write(runtime.path().join(LOST_MODE_FLAG), b"").unwrap();
    assert!(lost.is_engaged(), "the runtime (legacy) latch still counts");
    std::fs::remove_file(runtime.path().join(LOST_MODE_FLAG)).unwrap();
    assert!(!lost.is_engaged());

    std::os::unix::fs::symlink(
        state.path().join("never-exists"),
        state.path().join(LOST_MODE_FLAG),
    )
    .unwrap();
    assert!(lost.is_engaged(), "a dangling symlink counts as armed");
    std::fs::remove_file(state.path().join(LOST_MODE_FLAG)).unwrap();

    // A state "directory" that is a regular file: ENOTDIR, not NotFound: fail closed.
    let file_dir = state.path().join("not-a-dir");
    std::fs::write(&file_dir, b"").unwrap();
    assert!(latch(runtime.path(), &file_dir).is_engaged());
}

/// LMV2: when the persistent latch cannot be created, arming falls back to the runtime latch
/// (armed until the next reboot) instead of failing: arming never fails where it worked before.
#[test]
fn test_lmv2_arm_falls_back_to_the_runtime_latch() {
    let runtime = tempfile::tempdir().unwrap();
    let lost = latch(
        runtime.path(),
        &runtime.path().join("missing").join("latch"),
    );
    assert!(!lost.is_engaged());
    assert_eq!(lost.arm().unwrap(), LostModeArm::ArmedUntilReboot);
    assert!(runtime.path().join(LOST_MODE_FLAG).exists());
    assert!(lost.is_engaged());
    assert_eq!(lost.arm().unwrap(), LostModeArm::AlreadyArmed);

    // No location at all: the error of the persistent location.
    let gone = latch(
        &runtime.path().join("no-run"),
        &runtime.path().join("no-state"),
    );
    assert!(gone.arm().is_err());
}

/// LMV2: without a state directory the latch behaves exactly as before (the runtime directory
/// only), so every harness that never wires one keeps its meaning.
#[test]
fn test_lmv2_without_a_state_dir_the_runtime_latch_is_the_latch() {
    let runtime = tempfile::tempdir().unwrap();
    let lost = LostMode::new(runtime.path().to_path_buf());
    assert_eq!(lost.state_dir(), None);
    assert_eq!(lost.latch_dir(), runtime.path());
    lost.arm().unwrap();
    assert!(runtime.path().join(LOST_MODE_FLAG).exists());
    assert_eq!(lost.adopt_runtime_latch().unwrap(), None);
}

/// LMV3: the upgrade path. A latch armed under `/run` before the upgrade is copied to the
/// persistent location at the first start, and the runtime latch is left in place.
#[test]
fn test_lmv3_runtime_latch_is_adopted_at_start() {
    let (runtime, state) = dirs();
    std::fs::write(runtime.path().join(LOST_MODE_FLAG), b"").unwrap();
    let lost = latch(runtime.path(), state.path());
    assert_eq!(
        lost.adopt_runtime_latch().unwrap(),
        Some(LostModeArm::Armed)
    );
    assert!(state.path().join(LOST_MODE_FLAG).exists());
    assert!(
        runtime.path().join(LOST_MODE_FLAG).exists(),
        "the daemon never removes a latch"
    );
    // Idempotent at the next start.
    assert_eq!(
        lost.adopt_runtime_latch().unwrap(),
        Some(LostModeArm::AlreadyArmed)
    );
    // The "reboot" after the upgrade: still armed.
    let fresh_runtime = tempfile::tempdir().unwrap();
    assert!(latch(fresh_runtime.path(), state.path()).is_engaged());
}

/// LMV3: nothing to adopt writes nothing; an odd runtime entry is adopted too (fail closed).
#[test]
fn test_lmv3_adoption_writes_only_for_an_armed_runtime_latch() {
    let (runtime, state) = dirs();
    let lost = latch(runtime.path(), state.path());
    assert_eq!(lost.adopt_runtime_latch().unwrap(), None);
    assert!(!state.path().join(LOST_MODE_FLAG).exists());

    std::os::unix::fs::symlink(
        runtime.path().join("never-exists"),
        runtime.path().join(LOST_MODE_FLAG),
    )
    .unwrap();
    assert_eq!(
        lost.adopt_runtime_latch().unwrap(),
        Some(LostModeArm::Armed)
    );
    assert!(state.path().join(LOST_MODE_FLAG).exists());
}

/// LMV3: a failed adoption write is an error, and the latch still reads armed (the runtime
/// latch keeps counting): an upgrade never loses lost mode.
#[test]
fn test_lmv3_failed_adoption_still_reads_armed() {
    let runtime = tempfile::tempdir().unwrap();
    std::fs::write(runtime.path().join(LOST_MODE_FLAG), b"").unwrap();
    let lost = latch(
        runtime.path(),
        &runtime.path().join("missing").join("latch"),
    );
    assert!(lost.adopt_runtime_latch().is_err());
    assert!(lost.is_engaged());
}

/// LMV2: the presence stop clause probes the same two-location latch.
#[test]
fn test_lmv2_presence_switch_sees_the_persistent_latch() {
    let (runtime, state) = dirs();
    let flags = tempfile::tempdir().unwrap();
    let lost = latch(runtime.path(), state.path());
    let switch = PresenceSwitch::new(flags.path().to_path_buf()).with_lost_mode(lost.clone());
    assert!(!switch.is_engaged());
    lost.arm().unwrap();
    assert!(switch.is_engaged());
}

/// LMV4: only a transition the running daemon observes asks for a lock; a latch already armed
/// at start (after a reboot or a restart) never does.
#[test]
fn test_lmv4_lock_only_on_an_observed_transition() {
    let mut edge = LostModeLockEdge::new(false);
    assert!(!edge.observe(false));
    assert!(edge.observe(true), "arming locks at once");
    edge.lock_result(true);
    assert!(!edge.observe(true), "no lock loop while armed");
    assert!(!edge.observe(true));

    let mut armed_at_start = LostModeLockEdge::new(true);
    assert!(!armed_at_start.observe(true));
    assert!(!armed_at_start.observe(true));
}

/// LMV4: a failed lock is retried on the next polls, at most `LOST_MODE_LOCK_ATTEMPTS` times in
/// all; a cleared then re-armed latch locks again.
#[test]
fn test_lmv4_failed_lock_is_retried_a_bounded_number_of_times() {
    assert_eq!(LOST_MODE_LOCK_ATTEMPTS, 3);
    let mut edge = LostModeLockEdge::new(false);
    let mut asked = 0;
    for _ in 0..10 {
        if edge.observe(true) {
            asked += 1;
            edge.lock_result(false);
        }
    }
    assert_eq!(asked, usize::from(LOST_MODE_LOCK_ATTEMPTS));

    // Cleared by root, then armed again: a new transition, a new lock.
    assert!(!edge.observe(false));
    assert!(edge.observe(true));
    edge.lock_result(false);
    assert!(edge.observe(true), "the second attempt");
    edge.lock_result(true);
    assert!(!edge.observe(true), "a success ends the attempts");
}

proptest! {
    /// LMV4: whatever the sequence, a lock is asked only while engaged, and at most
    /// `LOST_MODE_LOCK_ATTEMPTS` times per armed period.
    #[test]
    fn prop_lmv4_bounded_locks_per_armed_period(
        steps in proptest::collection::vec((any::<bool>(), any::<bool>()), 0..64),
        start in any::<bool>(),
    ) {
        let mut edge = LostModeLockEdge::new(start);
        let mut in_period = 0_usize;
        for (engaged, locked) in steps {
            if !engaged {
                in_period = 0;
            }
            if edge.observe(engaged) {
                prop_assert!(engaged);
                in_period += 1;
                prop_assert!(in_period <= usize::from(LOST_MODE_LOCK_ATTEMPTS));
                edge.lock_result(locked);
            }
        }
    }
}
