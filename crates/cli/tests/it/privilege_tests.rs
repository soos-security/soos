//! SCL6: the menu reads the effective uid from `/proc/self/status`; an unreadable uid counts as
//! not root (root actions are then only printed, never run).

use soos_cli::privilege::effective_uid_from_status;

#[test]
fn test_scl6_effective_uid() {
    let status = "Name:\tsoos-cli\nUid:\t1000\t0\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n";
    assert_eq!(effective_uid_from_status(status), Some(0));
    assert_eq!(
        effective_uid_from_status("Uid:\t0\t1000\t0\t0\n"),
        Some(1000)
    );
    assert_eq!(effective_uid_from_status(""), None);
    assert_eq!(effective_uid_from_status("Uid:\t0\n"), None);
    assert_eq!(effective_uid_from_status("Uid:\t0\tx\n"), None);
}
