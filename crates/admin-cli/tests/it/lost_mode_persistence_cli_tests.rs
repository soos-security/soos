//! LMV9–LMV10 (GitHub #908, owner decision 1 of 2026-12-23; spec
//! `AI/architect_spec_lost_mode_v2.md` section 2.4): `soos-admin lost-mode` reads, arms and clears
//! the persistent latch and the runtime latch of an upgrade.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::Command;

use soos_admin_cli::lost_mode::{
    arm_persistent, arm_persistent_at, clear_all, is_armed_any, ArmLocation, LatchDirs,
    LostModeReport, DEFAULT_RUNTIME_FLAG_DIR, DEFAULT_STATE_FLAG_DIR, LOST_MODE_FLAG,
};
use soos_admin_cli::network_lock::FileAction;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(args)
        .output()
        .unwrap()
}

fn dirs(root: &std::path::Path) -> LatchDirs {
    let runtime = root.join("run");
    std::fs::create_dir(&runtime).unwrap();
    LatchDirs {
        runtime,
        state: root.join("latch"),
    }
}

/// LMV10: the defaults equal the daemon's constants (`/run/soos` and
/// `soos_presence_core::lost_mode::LOST_MODE_STATE_DIR`), pinned as literals because the CLI
/// never links the daemon graph.
#[test]
fn test_lmv10_default_dirs_match_the_daemon() {
    assert_eq!(DEFAULT_RUNTIME_FLAG_DIR, "/run/soos");
    assert_eq!(DEFAULT_STATE_FLAG_DIR, "/var/lib/soos/latch");
}

/// LMV9: arming creates a missing state directory `0750` with the group of the runtime
/// directory, writes the latch there, and is idempotent; clearing removes both latches.
#[test]
fn test_lmv9_arm_persistent_then_clear_all() {
    let root = tempfile::tempdir().unwrap();
    let dirs = dirs(root.path());
    assert!(!is_armed_any(&dirs));
    assert_eq!(arm_persistent(&dirs).unwrap(), FileAction::Written);
    let meta = std::fs::symlink_metadata(&dirs.state).unwrap();
    assert!(meta.is_dir());
    assert_eq!(meta.permissions().mode() & 0o7777, 0o750);
    assert_eq!(meta.gid(), std::fs::metadata(&dirs.runtime).unwrap().gid());
    assert!(dirs.state.join(LOST_MODE_FLAG).exists());
    assert!(!dirs.runtime.join(LOST_MODE_FLAG).exists());
    assert!(is_armed_any(&dirs));
    assert_eq!(arm_persistent(&dirs).unwrap(), FileAction::Written);

    // An upgrade left the runtime latch too: clear removes both.
    std::fs::write(dirs.runtime.join(LOST_MODE_FLAG), b"").unwrap();
    assert_eq!(clear_all(&dirs).unwrap(), FileAction::Removed);
    assert!(!is_armed_any(&dirs));
    assert!(!dirs.runtime.join(LOST_MODE_FLAG).exists());
    assert_eq!(clear_all(&dirs).unwrap(), FileAction::Absent);
}

/// LMV9: a symlinked or non-directory state path is refused and nothing is written through it;
/// arming then falls back to the runtime latch (armed until the next reboot), so it never fails
/// where it worked before; any odd entry reads armed (fail closed).
#[test]
fn test_lmv9_symlinked_state_dir_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let dirs = dirs(root.path());
    let target = root.path().join("elsewhere");
    std::fs::create_dir(&target).unwrap();
    std::os::unix::fs::symlink(&target, &dirs.state).unwrap();
    assert_eq!(arm_persistent_at(&dirs).unwrap(), ArmLocation::RuntimeOnly);
    assert!(
        !target.join(LOST_MODE_FLAG).exists(),
        "never through the link"
    );
    assert!(dirs.runtime.join(LOST_MODE_FLAG).exists());
    assert!(is_armed_any(&dirs));

    let file_root = tempfile::tempdir().unwrap();
    let file_dirs = self::dirs(file_root.path());
    let file_state = LatchDirs {
        runtime: file_dirs.runtime.clone(),
        state: file_root.path().join("file"),
    };
    std::fs::write(&file_state.state, b"").unwrap();
    assert!(is_armed_any(&file_state), "ENOTDIR fails closed");
    assert_eq!(arm_persistent(&file_state).unwrap(), FileAction::Written);
    assert!(file_state.runtime.join(LOST_MODE_FLAG).exists());

    // No location at all: an error, never a silent "armed".
    let none = LatchDirs {
        runtime: root.path().join("no-run"),
        state: root.path().join("no-parent").join("latch"),
    };
    assert!(arm_persistent(&none).is_err());
}

/// LMV9: the report names the persistent latch, and the runtime latch only when present.
#[test]
fn test_lmv9_report_names_both_locations() {
    let root = tempfile::tempdir().unwrap();
    let dirs = dirs(root.path());
    let report = LostModeReport::probe_dirs(&dirs);
    assert!(!report.armed);
    assert_eq!(report.path, dirs.state.join(LOST_MODE_FLAG));
    assert_eq!(report.legacy_path, None);
    assert!(!report.to_json().contains("legacy_path"));

    std::fs::write(dirs.runtime.join(LOST_MODE_FLAG), b"").unwrap();
    let report = LostModeReport::probe_dirs(&dirs);
    assert!(report.armed);
    assert_eq!(report.exit_code(), 1);
    assert_eq!(report.legacy_path, Some(dirs.runtime.join(LOST_MODE_FLAG)));
    assert!(report.format_table().contains("ARMED"));
}

/// LMV9: `status --state-dir` reads the persistent latch without root.
#[test]
fn test_lmv9_cli_status_reads_the_state_dir() {
    let root = tempfile::tempdir().unwrap();
    let dirs = dirs(root.path());
    let args = |format: &'static str| {
        vec![
            "--format".to_string(),
            format.to_string(),
            "lost-mode".to_string(),
            "status".to_string(),
            "--runtime-dir".to_string(),
            dirs.runtime.display().to_string(),
            "--state-dir".to_string(),
            dirs.state.display().to_string(),
        ]
    };
    fn to_refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let a = args("table");
    let out = run(&to_refs(&a));
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("not armed"));

    std::fs::create_dir(&dirs.state).unwrap();
    std::fs::write(dirs.state.join(LOST_MODE_FLAG), b"").unwrap();
    let a = args("json");
    let out = run(&to_refs(&a));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["armed"], true);
}

/// LMV9: `arm` and `clear` still need root with `--state-dir`; nothing is written.
#[test]
fn test_lmv9_cli_arm_and_clear_need_root() {
    if nix::unistd::geteuid().is_root() {
        eprintln!("skipping: running as root");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let dirs = dirs(root.path());
    for action in ["arm", "clear"] {
        let out = run(&[
            "lost-mode",
            action,
            "--runtime-dir",
            dirs.runtime.to_str().unwrap(),
            "--state-dir",
            dirs.state.to_str().unwrap(),
        ]);
        assert!(!out.status.success(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("root"));
        assert!(!dirs.state.exists(), "nothing written");
    }
}
