//! LEY2 (spec §3.1, §3.2): `read_setting` is a bounded, owner-checked, non-blocking read:
//! `O_NOFOLLOW | O_NONBLOCK`, `fstat` on the same descriptor, a regular file owned by the uid,
//! not group/other writable, at most 512 bytes; every failure is off.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use soos_lock_eyes::{read_setting, Density, LockEyes, OffReason};

use crate::common::{private_dir, soos_dir, uid, write_file};

fn on(value: u16) -> LockEyes {
    LockEyes::On(Density::new(value).unwrap_or_else(|| panic!("{value} is a density")))
}

/// LEY2: a missing file is `NotConfigured` (the default) and gives no stamp.
#[test]
fn test_ley2_read_missing_is_not_configured() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    assert_eq!(
        read_setting(&path, uid()),
        (LockEyes::Off(OffReason::NotConfigured), None)
    );
    let no_dir = root.path().join("absent").join("lock-eyes.toml");
    assert_eq!(
        read_setting(&no_dir, uid()).0,
        LockEyes::Off(OffReason::NotConfigured),
        "a missing directory is not configured either"
    );
}

/// LEY2: a valid file is on with its density and a stamp; `enabled = false` is `Disabled`.
#[test]
fn test_ley2_read_valid_and_disabled() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\ndensity = 160\n", 0o600);
    let (state, stamp) = read_setting(&path, uid());
    assert_eq!(state, on(160));
    assert!(stamp.is_some(), "a read file has a stamp");
    write_file(&path, b"enabled = false\ndensity = 160\n", 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Disabled)
    );
    write_file(&path, b"enabled = true\ndensity = 161\n", 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Invalid)
    );
    write_file(&path, b"", 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Invalid),
        "an empty file is invalid"
    );
    write_file(&path, b"enabled = true\n\xff\n", 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Invalid),
        "non-UTF-8 is invalid"
    );
}

/// LEY2: 512 bytes are read, 513 bytes are `TooLarge`.
#[test]
fn test_ley2_read_oversize_is_too_large() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    let body = "enabled = true\ndensity = 200\n";
    let pad = |total: usize| {
        let mut text = String::from(body);
        text.push('#');
        while text.len() < total - 1 {
            text.push('x');
        }
        text.push('\n');
        assert_eq!(text.len(), total);
        text
    };
    write_file(&path, pad(512).as_bytes(), 0o600);
    assert_eq!(read_setting(&path, uid()).0, on(200), "512 bytes fit");
    write_file(&path, pad(513).as_bytes(), 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::TooLarge)
    );
    write_file(&path, &vec![b'#'; 1 << 20], 0o600);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::TooLarge)
    );
}

/// LEY2: a symbolic link to a valid file is never followed.
#[test]
fn test_ley2_read_symlink_is_insecure() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    let target = root.path().join("target.toml");
    write_file(&target, b"enabled = true\n", 0o600);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(
        read_setting(&path, uid()),
        (LockEyes::Off(OffReason::Insecure), None)
    );
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(root.path().join("missing.toml"), &path).unwrap();
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Insecure),
        "a dangling symbolic link is insecure, not missing"
    );
}

/// LEY2: a group- or other-writable file is insecure.
#[test]
fn test_ley2_read_group_writable_is_insecure() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    for mode in [0o620, 0o602, 0o622, 0o666, 0o660] {
        write_file(&path, b"enabled = true\n", mode);
        assert_eq!(
            read_setting(&path, uid()).0,
            LockEyes::Off(OffReason::Insecure),
            "mode {mode:o}"
        );
    }
}

/// LEY2: a file of another uid (the uid parameter differs from the owner) is insecure.
#[test]
fn test_ley2_read_other_uid_is_insecure() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\n", 0o600);
    assert_eq!(read_setting(&path, uid()).0, on(124));
    assert_eq!(
        read_setting(&path, uid().wrapping_add(1)).0,
        LockEyes::Off(OffReason::Insecure)
    );
}

/// LEY2: a FIFO at the path never blocks the reader (`O_NONBLOCK`, then not a regular file).
/// The bound is generous for loaded CI runners; a blocking open would never return.
#[test]
fn test_ley2_read_fifo_never_blocks() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let probe = path.clone();
    let me = uid();
    std::thread::spawn(move || {
        let start = Instant::now();
        let result = read_setting(&probe, me);
        let _ = tx.send((result, start.elapsed()));
    });
    let (result, elapsed) = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("read_setting blocked on a FIFO");
    assert!(
        elapsed < Duration::from_millis(500),
        "read_setting took {elapsed:?} on a FIFO"
    );
    assert!(
        matches!(result.0, LockEyes::Off(_)),
        "a FIFO is never on: {result:?}"
    );
    assert_ne!(result.0, LockEyes::Off(OffReason::NotConfigured));
    assert_ne!(result.0, LockEyes::Off(OffReason::Disabled));
}

/// LEY2: a directory at the path is insecure.
#[test]
fn test_ley2_read_directory_is_insecure() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Insecure)
    );
}

/// LEY2: a hand-written file with `umask 022` (0644) is accepted, as are 0600 and 0400.
#[test]
fn test_ley2_read_0644_is_accepted() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o755);
    for mode in [0o644, 0o600, 0o400, 0o640, 0o604] {
        write_file(&path, b"enabled = true\ndensity = 124\n", mode);
        assert_eq!(read_setting(&path, uid()).0, on(124), "mode {mode:o}");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

/// LEY2: an unreadable file (owner write-only) is `Unreadable` (skipped as root, which
/// bypasses the permission bits).
#[test]
fn test_ley2_read_unreadable() {
    if uid() == 0 {
        return;
    }
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\n", 0o200);
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::Off(OffReason::Unreadable)
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}
