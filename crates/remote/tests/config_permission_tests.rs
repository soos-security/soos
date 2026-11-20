//! `remote.toml` owner, mode and symbolic-link checks (GitHub #598, review finding RCFG-03;
//! spec `AI/architect_spec_unit_hardening.md` §2.5, matrix UHD10).
//!
//! The file decides who is authorized (`allowed_logins`) and what is exposed, so it is held to
//! the rule of the stores next to it: no symbolic link, owned by the service uid, not
//! group/world-writable, in a directory owned by that uid that is not group/world-writable.
//! Everything runs in a private tempdir.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use soos_remote::config::{
    load_config, load_config_with_android, load_config_with_android_for_uid, ConfigError,
};

const VALID: &str = "allowed_logins = [\"owner@example.com\"]\n";

/// A syntactic runtime directory (never touched): the socket path derives from it.
fn runtime() -> Option<&'static Path> {
    Some(Path::new("/run/user/1000"))
}

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// A private directory (0700) holding `remote.toml` with `mode`.
fn config_in_dir(mode: u32) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("remote.toml");
    fs::write(&path, VALID).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    (dir, path)
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn test_uhd10_owner_only_and_world_readable_files_are_accepted() {
    for mode in [0o600, 0o640, 0o644, 0o400] {
        let (_dir, path) = config_in_dir(mode);
        assert!(
            load_config(&path, runtime()).is_ok(),
            "a mode {mode:o} file owned by the service user is valid"
        );
    }
}

#[test]
fn test_uhd10_group_or_world_writable_file_is_refused() {
    for mode in [0o620, 0o602, 0o660, 0o666, 0o622] {
        let (_dir, path) = config_in_dir(mode);
        assert_eq!(
            load_config(&path, runtime()),
            Err(ConfigError::Insecure),
            "a mode {mode:o} remote.toml must be refused"
        );
        assert_eq!(
            load_config_with_android(&path, runtime()).unwrap_err(),
            ConfigError::Insecure,
            "both start-up reads refuse it"
        );
    }
}

#[test]
fn test_uhd10_symbolic_link_is_refused_even_to_a_valid_file() {
    let (dir, target) = config_in_dir(0o600);
    let link = dir.path().join("link.toml");
    symlink(&target, &link).unwrap();
    assert_eq!(load_config(&link, runtime()), Err(ConfigError::Insecure));
    let dangling = dir.path().join("dangling.toml");
    symlink(dir.path().join("absent.toml"), &dangling).unwrap();
    assert_eq!(
        load_config(&dangling, runtime()),
        Err(ConfigError::Insecure)
    );
}

#[test]
fn test_uhd10_writable_parent_directory_is_refused() {
    for dir_mode in [0o770, 0o707, 0o777, 0o1777] {
        let (dir, path) = config_in_dir(0o600);
        set_mode(dir.path(), dir_mode);
        let result = load_config(&path, runtime());
        set_mode(dir.path(), 0o700);
        assert_eq!(
            result,
            Err(ConfigError::Insecure),
            "a remote.toml in a mode {dir_mode:o} directory must be refused"
        );
    }
    let (dir, path) = config_in_dir(0o600);
    set_mode(dir.path(), 0o755);
    assert!(
        load_config(&path, runtime()).is_ok(),
        "a 0755 directory is not writable by others"
    );
}

#[test]
fn test_uhd10_file_of_another_owner_is_refused() {
    let (_dir, path) = config_in_dir(0o600);
    assert!(load_config_with_android_for_uid(&path, runtime(), uid()).is_ok());
    assert_eq!(
        load_config_with_android_for_uid(&path, runtime(), uid().wrapping_add(1)).unwrap_err(),
        ConfigError::Insecure,
        "a file (and directory) owned by another uid must be refused"
    );
}

#[test]
fn test_uhd10_missing_file_and_directory_keep_their_errors() {
    let (dir, _path) = config_in_dir(0o600);
    assert_eq!(
        load_config(&dir.path().join("absent.toml"), runtime()),
        Err(ConfigError::NotFound)
    );
    assert_eq!(
        load_config(dir.path(), runtime()),
        Err(ConfigError::Unreadable)
    );
}

#[test]
fn test_uhd10_insecure_message_is_fixed_english_text() {
    assert_eq!(
        ConfigError::Insecure.to_string(),
        "configuration file is a symbolic link, or it or its directory is not owned by the \
         service user or is group/world-writable"
    );
}
