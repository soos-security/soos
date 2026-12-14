//! LEY2 (spec §3.2): `SettingWatcher` opens and `fstat`s once per poll, re-checks owner and
//! mode on every poll, and re-reads the content only when the stamp (dev, ino, len, mtime,
//! ctime, mode, uid) changed or the file appeared or vanished. `content_reads()` is the read
//! counter seam of this rule (spec §9.1 "read counter spy").

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, SystemTime};

use soos_lock_eyes::{Density, LockEyes, OffReason, SettingWatcher};

use crate::common::{private_dir, soos_dir, uid, write_file};

fn on(value: u16) -> LockEyes {
    LockEyes::On(Density::new(value).unwrap_or_else(|| panic!("{value} is a density")))
}

/// LEY2: no configuration directory is `NoConfigDir`, on every poll.
#[test]
fn test_ley2_watcher_without_config_dir() {
    let mut watcher = SettingWatcher::new(None, uid());
    for _ in 0..3 {
        assert_eq!(watcher.poll(), LockEyes::Off(OffReason::NoConfigDir));
    }
    assert_eq!(watcher.content_reads(), 0);
}

/// LEY2: an unchanged file is read once; a change of length, of mtime alone, or a replaced
/// file (new inode) is read again.
#[test]
fn test_ley2_watcher_rereads_only_on_stamp_change() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\ndensity = 124\n", 0o600);
    let mut watcher = SettingWatcher::new(Some(path.clone()), uid());
    for _ in 0..5 {
        assert_eq!(watcher.poll(), on(124));
    }
    assert_eq!(watcher.content_reads(), 1, "unchanged: read once");

    write_file(&path, b"enabled = true\ndensity = 200\n", 0o600);
    assert_eq!(watcher.poll(), on(200));
    assert_eq!(
        watcher.content_reads(),
        2,
        "a rewrite (new mtime and ctime) is re-read"
    );
    assert_eq!(watcher.poll(), on(200));
    assert_eq!(watcher.content_reads(), 2);

    // Same length, new content, the mtime moved an hour forward.
    write_file(&path, b"enabled = true\ndensity = 160\n", 0o600);
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    drop(file);
    assert_eq!(watcher.poll(), on(160));
    assert_eq!(watcher.content_reads(), 3, "a changed mtime is re-read");

    // Replaced by a rename (new inode, same length and content).
    let other = path.with_file_name("other.toml");
    write_file(&other, b"enabled = true\ndensity = 160\n", 0o600);
    fs::rename(&other, &path).unwrap();
    assert_eq!(watcher.poll(), on(160));
    assert_eq!(watcher.content_reads(), 4, "a new inode is re-read");
}

/// LEY2: the file appears, vanishes and appears again; each transition is seen at the next
/// poll.
#[test]
fn test_ley2_watcher_appear_vanish() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    let mut watcher = SettingWatcher::new(Some(path.clone()), uid());
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::NotConfigured));
    write_file(&path, b"enabled = true\n", 0o600);
    assert_eq!(watcher.poll(), on(124));
    fs::remove_file(&path).unwrap();
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::NotConfigured));
    write_file(&path, b"enabled = true\ndensity = 200\n", 0o600);
    assert_eq!(watcher.poll(), on(200));
    write_file(&path, b"enabled = false\n", 0o600);
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Disabled));
    write_file(&path, b"garbage = = \n", 0o600);
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Invalid));
}

/// LEY2: `chmod g+w` turns the eyes off at the next poll although size and mtime are
/// unchanged; restoring 0600 turns them on again. A symbolic link swapped in is off too.
#[test]
fn test_ley2_watcher_chmod_group_writable_turns_off_without_mtime_change() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\ndensity = 160\n", 0o600);
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let mut watcher = SettingWatcher::new(Some(path.clone()), uid());
    assert_eq!(watcher.poll(), on(160));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o620)).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        mtime,
        "chmod keeps the mtime"
    );
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Insecure));
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Insecure));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(watcher.poll(), on(160));

    let target = root.path().join("target.toml");
    write_file(&target, b"enabled = true\ndensity = 160\n", 0o600);
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Insecure));
}

/// LEY2: a watcher built with another uid is off on every poll (owner re-checked each time).
#[test]
fn test_ley2_watcher_other_uid_is_insecure() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\n", 0o600);
    let mut watcher = SettingWatcher::new(Some(path), uid().wrapping_add(1));
    for _ in 0..3 {
        assert_eq!(watcher.poll(), LockEyes::Off(OffReason::Insecure));
    }
}
