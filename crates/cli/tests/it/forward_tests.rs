//! SCL2: the forwarding rule as pure functions: the program is the sibling of the running
//! `soos-cli` (the directory of `/proc/self/exe`), never a `PATH` lookup, and the exit code of
//! a forwarded run is the code of the program it ran.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use soos_cli::forward::{
    exit_code_of_error, exit_code_of_status, sibling_path, Tool, EXIT_CANNOT_RUN, EXIT_NOT_FOUND,
    SELF_EXE,
};

#[test]
fn test_scl2_tools_name_the_existing_programs() {
    assert_eq!(Tool::Admin.subcommand(), "admin");
    assert_eq!(Tool::Admin.program(), "soos-admin");
    assert_eq!(Tool::Enroll.subcommand(), "enroll");
    assert_eq!(Tool::Enroll.program(), "soos-enroll");
    assert_eq!(
        Tool::ALL,
        [
            Tool::Admin,
            Tool::Enroll,
            Tool::Setup,
            Tool::Lights,
            Tool::Lockstatus
        ]
    );
    assert_eq!(
        Tool::from_subcommand(OsStr::new("admin")),
        Some(Tool::Admin)
    );
    assert_eq!(
        Tool::from_subcommand(OsStr::new("enroll")),
        Some(Tool::Enroll)
    );
    assert_eq!(Tool::from_subcommand(OsStr::new("soos-admin")), None);
    assert_eq!(Tool::from_subcommand(OsStr::new("")), None);
    assert_eq!(SELF_EXE, "/proc/self/exe");
}

#[test]
fn test_scl2_sibling_is_in_the_directory_of_the_running_program() {
    assert_eq!(
        sibling_path(Path::new("/usr/bin/soos-cli"), Tool::Admin),
        Some(PathBuf::from("/usr/bin/soos-admin"))
    );
    assert_eq!(
        sibling_path(
            Path::new("/nix/store/abc-soos/bin/.soos-cli-wrapped"),
            Tool::Enroll
        ),
        Some(PathBuf::from("/nix/store/abc-soos/bin/soos-enroll"))
    );
    // A binary replaced while it runs: the kernel appends " (deleted)" to the file name only.
    assert_eq!(
        sibling_path(Path::new("/usr/local/bin/soos-cli (deleted)"), Tool::Admin),
        Some(PathBuf::from("/usr/local/bin/soos-admin"))
    );
}

#[test]
fn test_scl2_no_sibling_without_an_absolute_directory() {
    for path in ["soos-cli", "bin/soos-cli", "", "/", "./soos-cli"] {
        assert_eq!(sibling_path(Path::new(path), Tool::Admin), None, "{path:?}");
    }
}

#[test]
fn test_scl2_exit_codes() {
    assert_eq!(EXIT_NOT_FOUND, 127);
    assert_eq!(EXIT_CANNOT_RUN, 126);
    assert_eq!(
        exit_code_of_error(&io::Error::from(io::ErrorKind::NotFound)),
        EXIT_NOT_FOUND
    );
    assert_eq!(
        exit_code_of_error(&io::Error::from(io::ErrorKind::PermissionDenied)),
        EXIT_CANNOT_RUN
    );
    assert_eq!(exit_code_of_status(Some(0), None), 0);
    assert_eq!(exit_code_of_status(Some(37), None), 37);
    assert_eq!(exit_code_of_status(Some(255), None), 255);
    assert_eq!(exit_code_of_status(None, Some(15)), 143);
    assert_eq!(exit_code_of_status(None, Some(2)), 130);
    assert_eq!(exit_code_of_status(None, None), 1);
    assert_eq!(exit_code_of_status(Some(300), None), 1);
    assert_eq!(exit_code_of_status(Some(-1), None), 1);
}
