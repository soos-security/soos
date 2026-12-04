//! GitHub #526 (ENRL-03): `write_debug_report` never follows a symbolic link in any
//! component of the output path, and only writes into a directory owned by the effective user
//! that no one else can write to, through a descriptor pinned before the file is created.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::os::unix::fs::{symlink, PermissionsExt};

use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::write_debug_report;
use tempfile::TempDir;

fn refused(res: Result<(), EnrollmentCliError>) -> bool {
    matches!(res, Err(EnrollmentCliError::DebugReportRefused { .. }))
}

#[test]
fn test_enrl03_writes_into_private_directory() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("out");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join("report.html");

    write_debug_report(&path, "<html></html>").unwrap();

    let meta = std::fs::metadata(&path).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "<html></html>");
}

#[test]
fn test_enrl03_refuses_symlink_in_an_intermediate_component() {
    let temp = TempDir::new().unwrap();
    let real = temp.path().join("real");
    std::fs::create_dir_all(real.join("sub")).unwrap();
    std::fs::set_permissions(real.join("sub"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = temp.path().join("link");
    symlink(&real, &link).unwrap();

    // `link` is an intermediate component; the parent `sub` itself is a real directory.
    let path = link.join("sub").join("report.html");
    assert!(refused(write_debug_report(&path, "x")));
    assert!(!real.join("sub").join("report.html").exists());
}

#[test]
fn test_enrl03_refuses_group_or_world_writable_directory() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("shared");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let path = dir.join("report.html");

    assert!(refused(write_debug_report(&path, "x")));
    assert!(!path.exists());

    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o770)).unwrap();
    assert!(refused(write_debug_report(&path, "x")));
}

#[test]
fn test_enrl03_create_is_relative_to_the_pinned_directory() {
    let src =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/service.rs")).unwrap();
    let start = src.find("pub fn write_debug_report(").unwrap();
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").unwrap()];
    assert!(
        !body.contains(".open(path)"),
        "the report must not be opened by its full path name"
    );
    assert!(body.contains("open_pinned_report_dir("));
}
