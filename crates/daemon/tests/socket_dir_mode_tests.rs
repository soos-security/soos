//! GitHub #513 (review finding DIPCB-01): the socket directory is the only thing that stops a
//! non-root process from impersonating the daemon, so a group- or other-writable directory
//! without the sticky bit is refused, and `[socket] enforce_root_owner = false` is accepted
//! only with the simulated camera (test harnesses), like `enforce_active_session`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

use std::os::unix::fs::PermissionsExt;

use soos_daemon::config::DaemonConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::socket::open_and_validate_directory;

fn dir_with_mode(mode: u32) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
    dir
}

#[test]
fn test_513_group_or_other_writable_directory_is_refused() {
    for mode in [0o770, 0o730, 0o720, 0o775, 0o777, 0o702] {
        let dir = dir_with_mode(mode);
        match open_and_validate_directory(dir.path(), false) {
            Err(DaemonError::SocketDirValidation(message)) => {
                assert!(message.contains("writable"), "{mode:o}: {message}");
            }
            other => panic!("{mode:o} must be refused, got {other:?}"),
        }
    }
}

#[test]
fn test_513_private_and_sticky_directories_are_accepted() {
    for mode in [0o700, 0o750, 0o755, 0o1770, 0o1777] {
        let dir = dir_with_mode(mode);
        assert!(
            open_and_validate_directory(dir.path(), false).is_ok(),
            "{mode:o} must be accepted"
        );
    }
}

#[test]
fn test_513_enforce_root_owner_false_needs_the_mock_camera() {
    let refused = DaemonConfig::from_toml_str("[socket]\nenforce_root_owner = false\n");
    match refused {
        Err(DaemonError::Config(message)) => {
            assert!(message.contains("enforce_root_owner"), "{message}");
        }
        other => panic!("a real-camera daemon must refuse it, got {other:?}"),
    }
    let accepted = DaemonConfig::from_toml_str(
        "[socket]\nenforce_root_owner = false\n[pipeline]\nuse_mock_camera = true\n",
    );
    assert!(accepted.is_ok(), "{accepted:?}");
}
