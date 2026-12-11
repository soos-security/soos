//! Contract tests for `soos-admin face|presence enable|disable` (GitHub #758, review finding
//! GUI-08 part B; owner decision Q3 of 2026-12-10 on #553; matrix GPA1–GPA5).
//!
//! The subcommands replace the `pkexec /usr/bin/touch` / `pkexec /usr/bin/rm -f --` calls of
//! `soos-gui` (assumption AS-2 of ADR 2026-10-13): same effect on the same two fixed flag files
//! of `/etc/soos`, no path option, root only. The library functions are exercised against a
//! temporary directory; the binary is only ever run as a non-root user here (a test never
//! changes the host's `/etc/soos`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use clap::Parser;
use soos_admin_cli::feature_switch::{
    disable_feature, enable_feature, FeatureSwitch, FLAG_FILE_MODE, GLOBAL_DISABLE_FLAG,
    PRESENCE_DISABLE_FLAG, SOOS_ETC_DIR,
};
use soos_admin_cli::network_lock::FileAction;
use soos_admin_cli::{Cli, Commands, SwitchAction};
use tempfile::tempdir;

fn workspace_file(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// GPA1: the four subcommands parse to fixed actions and accept no path or extra argument.
#[test]
fn test_gpa1_subcommands_parse_without_any_path_option() {
    for (feature, verb, expected) in [
        ("face", "enable", SwitchAction::Enable),
        ("face", "disable", SwitchAction::Disable),
        ("presence", "enable", SwitchAction::Enable),
        ("presence", "disable", SwitchAction::Disable),
    ] {
        let cli = Cli::try_parse_from(["soos-admin", feature, verb]).unwrap();
        let (got_feature, got_action) = match cli.command {
            Commands::Face(args) => (FeatureSwitch::Face, args.action),
            Commands::Presence(args) => (FeatureSwitch::Presence, args.action),
            other => panic!("{feature} {verb}: unexpected command {other:?}"),
        };
        let want_feature = if feature == "face" {
            FeatureSwitch::Face
        } else {
            FeatureSwitch::Presence
        };
        assert_eq!(got_feature, want_feature);
        assert_eq!(got_action, expected);
    }
    for extra in [
        vec!["soos-admin", "face", "disable", "/tmp/elsewhere"],
        vec!["soos-admin", "face", "disable", "--root", "/tmp"],
        vec!["soos-admin", "presence", "enable", "--etc-dir", "/tmp"],
        vec!["soos-admin", "presence", "toggle"],
        vec!["soos-admin", "face"],
    ] {
        assert!(
            Cli::try_parse_from(&extra).is_err(),
            "{extra:?} must be refused"
        );
    }
}

/// GPA2: the flag files are the daemon's fixed names in `/etc/soos`.
#[test]
fn test_gpa2_flag_paths_are_the_fixed_daemon_set() {
    assert_eq!(SOOS_ETC_DIR, "/etc/soos");
    assert_eq!(FeatureSwitch::Face.flag_name(), GLOBAL_DISABLE_FLAG);
    assert_eq!(FeatureSwitch::Presence.flag_name(), PRESENCE_DISABLE_FLAG);
    assert_eq!(
        FeatureSwitch::Face.flag_path(),
        Path::new("/etc/soos/disabled")
    );
    assert_eq!(
        FeatureSwitch::Presence.flag_path(),
        Path::new("/etc/soos/presence.disable")
    );
    let daemon = workspace_file("crates/daemon/src/presence/mod.rs");
    assert!(daemon.contains(&format!(
        "pub const GLOBAL_DISABLE_FLAG: &str = \"{GLOBAL_DISABLE_FLAG}\";"
    )));
    assert!(daemon.contains(&format!(
        "pub const PRESENCE_DISABLE_FLAG: &str = \"{PRESENCE_DISABLE_FLAG}\";"
    )));
}

/// GPA3: `disable` creates the flag as a regular 0644 file (like `touch` under a 022 umask),
/// `enable` removes it (like `rm -f`); both are idempotent and touch nothing else.
#[test]
fn test_gpa3_disable_creates_and_enable_removes_the_flag_idempotently() {
    assert_eq!(FLAG_FILE_MODE, 0o644);
    for switch in [FeatureSwitch::Face, FeatureSwitch::Presence] {
        let dir = tempdir().unwrap();
        let flag = dir.path().join(switch.flag_name());
        assert_eq!(
            disable_feature(dir.path(), switch).unwrap(),
            FileAction::Written
        );
        let meta = std::fs::symlink_metadata(&flag).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.permissions().mode() & 0o7777, FLAG_FILE_MODE);
        assert_eq!(meta.len(), 0);
        assert_eq!(
            disable_feature(dir.path(), switch).unwrap(),
            FileAction::Written
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        assert_eq!(
            enable_feature(dir.path(), switch).unwrap(),
            FileAction::Removed
        );
        assert!(std::fs::symlink_metadata(&flag).is_err());
        assert_eq!(
            enable_feature(dir.path(), switch).unwrap(),
            FileAction::Absent
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

/// GPA3: the face switch never changes the presence flag and the reverse.
#[test]
fn test_gpa3_each_switch_changes_only_its_own_flag() {
    let dir = tempdir().unwrap();
    disable_feature(dir.path(), FeatureSwitch::Presence).unwrap();
    disable_feature(dir.path(), FeatureSwitch::Face).unwrap();
    enable_feature(dir.path(), FeatureSwitch::Face).unwrap();
    assert!(dir.path().join(PRESENCE_DISABLE_FLAG).is_file());
    assert!(!dir.path().join(GLOBAL_DISABLE_FLAG).exists());
}

/// GPA4: `disable` never writes through a symbolic link: an existing entry of any type is
/// already "disabled" for the daemon (fail closed), so it is left untouched; `enable` removes
/// a link itself, never its target. A missing directory is an error.
#[test]
fn test_gpa4_symbolic_links_are_never_followed() {
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("target");
    let flag = dir.path().join(GLOBAL_DISABLE_FLAG);
    std::os::unix::fs::symlink(&target, &flag).unwrap();
    assert_eq!(
        disable_feature(dir.path(), FeatureSwitch::Face).unwrap(),
        FileAction::Written
    );
    assert!(!target.exists(), "the link target is never created");
    assert!(std::fs::symlink_metadata(&flag)
        .unwrap()
        .file_type()
        .is_symlink());

    std::fs::write(&target, "keep\n").unwrap();
    assert_eq!(
        enable_feature(dir.path(), FeatureSwitch::Face).unwrap(),
        FileAction::Removed
    );
    assert!(std::fs::symlink_metadata(&flag).is_err());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep\n");

    let missing = dir.path().join("missing");
    assert!(disable_feature(&missing, FeatureSwitch::Presence).is_err());
}

/// GPA5: as a non-root user the binary refuses before touching anything, with a clear
/// message (it is only ever run through `pkexec` or `sudo`).
#[test]
fn test_gpa5_binary_refuses_without_root() {
    if nix::unistd::geteuid().is_root() {
        // Never change the host's /etc/soos from a test.
        return;
    }
    for feature in ["face", "presence"] {
        for verb in ["enable", "disable"] {
            let out = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
                .args([feature, verb])
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1), "{feature} {verb}: {out:?}");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.contains("needs root"), "{feature} {verb}: {stderr}");
        }
    }
}
