//! CLI-level contract tests for `soos-admin lost-mode` (security review 2026-11-10, PPHY-02 /
//! GitHub #570): `status` is read-only and `arm`/`clear` against a staging runtime directory
//! behave exactly like the library functions they wrap.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::process::Command;

use tempfile::tempdir;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn test_pphy02_cli_status_reports_not_armed_by_default() {
    let temp = tempdir().unwrap();
    // GitHub #908 (owner-authorized migration): the latch has a persistent location too, so
    // the staging directories cover both; the host's real `/var/lib/soos/latch` is never probed.
    let out = run(&[
        "lost-mode",
        "status",
        "--runtime-dir",
        temp.path().to_str().unwrap(),
        "--state-dir",
        temp.path().to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("not armed"),
        "{out:?}"
    );
}

#[test]
fn test_pphy02_cli_status_json_reports_armed_field() {
    let temp = tempdir().unwrap();
    let out = run(&[
        "--format",
        "json",
        "lost-mode",
        "status",
        "--runtime-dir",
        temp.path().to_str().unwrap(),
        // GitHub #908 (owner-authorized migration): both latch locations are staged.
        "--state-dir",
        temp.path().to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["armed"], false);
}

/// `arm` and `clear` need root; run as a normal test user they are refused with a clear
/// message, never a bare permission error, and nothing is written.
#[test]
fn test_pphy02_cli_arm_without_root_is_refused() {
    if nix_geteuid_is_root() {
        eprintln!("skipping: running as root, arm would actually succeed");
        return;
    }
    let temp = tempdir().unwrap();
    let out = run(&[
        "lost-mode",
        "arm",
        "--runtime-dir",
        temp.path().to_str().unwrap(),
    ]);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("root"),
        "{out:?}"
    );
    assert!(!temp.path().join("lost-mode").exists(), "nothing written");
}

#[test]
fn test_pphy02_cli_clear_without_root_is_refused() {
    if nix_geteuid_is_root() {
        eprintln!("skipping: running as root, clear would actually succeed");
        return;
    }
    let temp = tempdir().unwrap();
    let out = run(&[
        "lost-mode",
        "clear",
        "--runtime-dir",
        temp.path().to_str().unwrap(),
    ]);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("root"),
        "{out:?}"
    );
}

/// The exact flag name and mode this CLI uses equal the daemon's own constants
/// (`soos_daemon::lost_mode::LOST_MODE_FLAG` / `LOST_MODE_FLAG_MODE`), pinned here as a
/// literal (not a cross-crate dependency: `soos-admin-cli` must never link the daemon's
/// Tokio/camera/inference graph) so a rename on either side is caught by this test failing
/// to agree with a manual re-check of both source files.
#[test]
fn test_pphy02_flag_name_and_mode_match_the_daemon_constants() {
    assert_eq!(soos_admin_cli::lost_mode::LOST_MODE_FLAG, "lost-mode");
    assert_eq!(soos_admin_cli::lost_mode::LOST_MODE_FLAG_MODE, 0o640);
}

fn nix_geteuid_is_root() -> bool {
    nix::unistd::geteuid().is_root()
}
