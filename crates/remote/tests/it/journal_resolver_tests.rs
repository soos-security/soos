//! Contract tests of the fixed `journalctl` candidates (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1a.2 and §1a.5 test 1; matrix ITA1; owner decision
//! Q4).
//!
//! `resolve_journalctl(candidates, required_uid)` returns the first candidate that
//! `std::fs::metadata` (symlinks followed) shows as a regular file owned by `required_uid`,
//! without group or other write bits, with an execute bit; `None` when none qualifies. Every
//! check runs in a `TempDir` with `required_uid = getuid()`: no real binary is inspected
//! except through the constant list, which is compared, never resolved.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use soos_remote::journal::{resolve_journalctl, JOURNALCTL_CANDIDATES, JOURNALCTL_PATH};

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// A file with `mode` (set explicitly, independent of the umask).
fn file_with_mode(dir: &TempDir, name: &str, mode: u32) -> String {
    let path = dir.path().join(name);
    fs::write(&path, b"#!/bin/false\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    path.to_string_lossy().into_owned()
}

fn link_to(dir: &TempDir, name: &str, target: &str) -> String {
    let path = dir.path().join(name);
    symlink(target, &path).unwrap();
    path.to_string_lossy().into_owned()
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

/// Asserts that `candidates` resolve to the file `expected` (compared canonically, so a
/// symlink candidate may be returned as given or resolved).
fn assert_resolves_to(candidates: &[&str], expected: &str, what: &str) {
    let got = resolve_journalctl(candidates, own_uid());
    let got = got.unwrap_or_else(|| panic!("{what}: expected a resolved candidate, got None"));
    assert_eq!(
        canonical(&got),
        canonical(Path::new(expected)),
        "{what}: wrong candidate"
    );
}

fn assert_refused(candidates: &[&str], what: &str) {
    assert_eq!(
        resolve_journalctl(candidates, own_uid()),
        None,
        "{what} must be refused"
    );
}

/// ITA1: the candidate list is fixed, ordered, FHS first.
#[test]
fn test_ita1_journalctl_candidates_are_fixed_and_ordered() {
    assert_eq!(
        JOURNALCTL_CANDIDATES,
        [
            "/usr/bin/journalctl",
            "/run/current-system/sw/bin/journalctl"
        ]
    );
    assert_eq!(JOURNALCTL_CANDIDATES[0], JOURNALCTL_PATH);
    for candidate in JOURNALCTL_CANDIDATES {
        assert!(candidate.starts_with('/'), "{candidate} must be absolute");
    }
}

/// ITA1: a regular file owned by the required uid, mode 0755 (or 0700, 0500), is accepted.
#[test]
fn test_ita1_owned_executable_file_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    for (name, mode) in [
        ("rwxr-xr-x", 0o755),
        ("rwx------", 0o700),
        ("r-x------", 0o500),
    ] {
        let path = file_with_mode(&dir, name, mode);
        assert_resolves_to(&[path.as_str()], &path, name);
    }
}

/// ITA1: group-writable, other-writable, no execute bit, a directory, a dangling symlink and
/// a symlink to a refused file are all refused.
#[test]
fn test_ita1_unsafe_or_unusable_candidates_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let group_writable = file_with_mode(&dir, "group-writable", 0o775);
    assert_refused(&[group_writable.as_str()], "a group-writable file");
    let other_writable = file_with_mode(&dir, "other-writable", 0o757);
    assert_refused(&[other_writable.as_str()], "an other-writable file");
    let not_executable = file_with_mode(&dir, "not-executable", 0o644);
    assert_refused(&[not_executable.as_str()], "a file without an execute bit");
    let directory = dir.path().join("a-directory");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    let directory = directory.to_string_lossy().into_owned();
    assert_refused(&[directory.as_str()], "a directory");
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    let dangling = link_to(&dir, "dangling-link", &missing);
    assert_refused(&[dangling.as_str()], "a dangling symlink");
    let to_refused = link_to(&dir, "link-to-group-writable", &group_writable);
    assert_refused(&[to_refused.as_str()], "a symlink to a group-writable file");
    assert_refused(&[missing.as_str()], "a missing path");
}

/// ITA1: a file owned by another uid than the required one is refused. The file belongs to
/// the test's uid and the required uid is a different one, so the check holds whether or not
/// the test runs as root.
#[test]
fn test_ita1_candidate_of_another_uid_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_with_mode(&dir, "owned-by-me", 0o755);
    let other_uid = own_uid().wrapping_add(1);
    assert_eq!(
        resolve_journalctl(&[path.as_str()], other_uid),
        None,
        "a file not owned by the required uid must be refused"
    );
}

/// ITA1: a symlink to an accepted file is accepted (metadata follows symlinks).
#[test]
fn test_ita1_symlink_to_accepted_file_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let target = file_with_mode(&dir, "journalctl-real", 0o755);
    let link = link_to(&dir, "journalctl", &target);
    assert_resolves_to(&[link.as_str()], &target, "a symlink to an accepted file");
}

/// ITA1: the first accepted candidate wins; refused and missing candidates before it are
/// skipped, later accepted candidates are ignored.
#[test]
fn test_ita1_first_accepted_candidate_wins() {
    let dir = tempfile::tempdir().unwrap();
    let first = file_with_mode(&dir, "first", 0o755);
    let second = file_with_mode(&dir, "second", 0o755);
    let refused = file_with_mode(&dir, "refused", 0o777);
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    assert_resolves_to(
        &[first.as_str(), second.as_str()],
        &first,
        "[first, second]",
    );
    assert_resolves_to(
        &[second.as_str(), first.as_str()],
        &second,
        "[second, first]",
    );
    assert_resolves_to(
        &[
            missing.as_str(),
            refused.as_str(),
            second.as_str(),
            first.as_str(),
        ],
        &second,
        "[missing, refused, second, first]",
    );
}

/// ITA1: no candidate (empty list, or only missing and refused ones) gives `None`.
#[test]
fn test_ita1_no_accepted_candidate_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let refused = file_with_mode(&dir, "refused", 0o644);
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    assert_refused(&[], "an empty candidate list");
    assert_refused(
        &[missing.as_str(), refused.as_str()],
        "only missing and refused candidates",
    );
}
