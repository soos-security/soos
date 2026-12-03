//! GitHub #646 (XSUB-01): the root CLI `soos-admin` never resolves a helper program through
//! the inherited `PATH`; `usermod`, `journalctl` and `systemctl` are spawned by absolute path.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_admin_cli::programs::{JOURNALCTL_PROGRAM, SYSTEMCTL_PROGRAM, USERMOD_PROGRAM};

#[test]
fn test_xsub01_helper_programs_are_absolute() {
    for (name, path) in [
        ("usermod", USERMOD_PROGRAM),
        ("journalctl", JOURNALCTL_PROGRAM),
        ("systemctl", SYSTEMCTL_PROGRAM),
    ] {
        assert!(path.starts_with('/'), "{name} must be an absolute path");
        assert!(
            path.ends_with(&format!("/{name}")),
            "{path} must name {name}"
        );
        assert!(!path.contains(".."));
    }
}

#[test]
fn test_xsub01_no_spawn_by_bare_program_name() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        assert!(
            !src.contains("Command::new(\""),
            "{} spawns a program by a string literal; use the absolute constants of programs.rs",
            path.display()
        );
        assert!(
            !src.contains("OsStr::new(\"systemctl\")"),
            "{} resolves systemctl through PATH",
            path.display()
        );
    }
}

#[test]
fn test_xsub01_journalctl_environment_is_cleared() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/logs.rs")).unwrap();
    let start = src.find("fn read_and_filter_journalctl(").unwrap();
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").unwrap()];
    assert!(body.contains("Command::new(JOURNALCTL_PROGRAM)"));
    assert!(
        body.contains(".env_clear()"),
        "journalctl must run with a cleared environment"
    );
}
