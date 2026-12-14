//! LEY3 (spec §3.2, §3.4): `set_enabled` is a read-modify-write under `<path>.lock`: the
//! density is read under the lock (a valid one is kept, else 124), the file is written
//! atomically with mode 0600, the last directory `soos` is created 0700 when missing (never
//! recursively, the parent checked), a symbolic link is replaced and never followed, root is
//! refused, and a held lock is `Locked` with nothing written.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use soos_lock_eyes::{
    encode_setting, read_setting, set_enabled, Density, LockEyes, Setting, WriteError,
};

use crate::common::{
    entries, mode_of, private_dir, random_failing, random_ok, soos_dir, uid, write_file,
};

fn setting(enabled: bool, value: u16) -> Setting {
    Setting {
        enabled,
        density: Density::new(value).unwrap_or_else(|| panic!("{value} is a density")),
    }
}

fn text_of(enabled: bool, value: u16) -> String {
    let text = encode_setting(setting(enabled, value));
    assert!(text.contains("enabled = "), "encode_setting is implemented");
    text
}

/// LEY3: `set_enabled(true)` writes the fixed text with mode 0600 and nothing else is left
/// in the directory but the lock file.
#[test]
fn test_ley3_write_atomic_0600() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 124));
    assert_eq!(mode_of(&path), 0o600);
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
    assert_eq!(
        read_setting(&path, uid()).0,
        LockEyes::On(Density::new(124).unwrap())
    );
    let names = entries(path.parent().unwrap());
    assert!(
        names
            .iter()
            .all(|n| n == "lock-eyes.toml" || n == "lock-eyes.toml.lock"),
        "no temporary file is left behind: {names:?}"
    );
    assert_eq!(set_enabled(&path, uid(), false, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(false, 124));
    assert_eq!(mode_of(&path), 0o600);
}

/// LEY3: a missing `soos` directory is created with 0700 under an existing private parent;
/// a second write keeps it; a missing parent is never created (no recursion).
#[test]
fn test_ley3_write_creates_soos_dir_0700_once() {
    let root = private_dir();
    let dir = root.path().join("soos");
    let path = dir.join("lock-eyes.toml");
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(mode_of(&dir), 0o700);
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 124));
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(mode_of(&dir), 0o700);

    let deep = root
        .path()
        .join("missing")
        .join("soos")
        .join("lock-eyes.toml");
    assert!(set_enabled(&deep, uid(), true, &random_ok()).is_err());
    assert!(
        !root.path().join("missing").exists(),
        "the parent is never created"
    );
}

/// LEY3: a group-writable parent of `soos`, or a group-writable `soos` directory, is refused
/// (`Insecure`) and nothing is created or written.
#[test]
fn test_ley3_write_parent_group_writable_refused() {
    let root = private_dir();
    let parent = root.path().join("config");
    fs::create_dir(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o770)).unwrap();
    let path = parent.join("soos").join("lock-eyes.toml");
    assert_eq!(
        set_enabled(&path, uid(), true, &random_ok()),
        Err(WriteError::Insecure)
    );
    assert!(!parent.join("soos").exists(), "nothing is created");

    let root = private_dir();
    let path = soos_dir(root.path(), 0o770);
    assert_eq!(
        set_enabled(&path, uid(), true, &random_ok()),
        Err(WriteError::Insecure)
    );
    assert!(!path.exists(), "nothing is written");
}

/// LEY3: a symbolic link at the path is replaced by a regular file; its target is untouched.
#[test]
fn test_ley3_write_replaces_symlink_never_follows() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    let target = root.path().join("target");
    write_file(&target, b"x", 0o600);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 124));
    assert_eq!(fs::read(&target).unwrap(), b"x", "the target is untouched");
}

/// LEY3: uid 0 is refused (`Root`) and nothing is created.
#[test]
fn test_ley3_write_root_refused_writes_nothing() {
    let root = private_dir();
    let dir = root.path().join("soos");
    let path = dir.join("lock-eyes.toml");
    assert_eq!(
        set_enabled(&path, 0, true, &random_ok()),
        Err(WriteError::Root)
    );
    assert!(!dir.exists(), "nothing is created as root");
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = false\ndensity = 200\n", 0o600);
    assert_eq!(
        set_enabled(&path, 0, true, &random_ok()),
        Err(WriteError::Root)
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        b"enabled = false\ndensity = 200\n"
    );
}

/// LEY3: turning off keeps the density; turning on keeps a valid density; an invalid file
/// is rewritten with 124.
#[test]
fn test_ley3_write_preserves_density_on_off() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = true\ndensity = 200\n", 0o600);
    assert_eq!(set_enabled(&path, uid(), false, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(false, 200));
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 200));

    write_file(&path, b"enabled = false\ndensity = 160\n", 0o644);
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 160));
    assert_eq!(mode_of(&path), 0o600, "rewritten 0600");

    for garbage in [
        &b"enabled = = true"[..],
        b"enabled = true\ndensity = 201\n",
        b"\xff\xfe",
    ] {
        write_file(&path, garbage, 0o600);
        assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            text_of(true, 124),
            "{garbage:?}"
        );
    }
    // A group-writable file is not trusted for its density either.
    write_file(&path, b"enabled = true\ndensity = 200\n", 0o620);
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 124));
    assert_eq!(mode_of(&path), 0o600);
}

/// LEY3: the density is read under `<path>.lock`: a second holder of the lock makes the
/// write `Locked` and nothing is written.
#[test]
fn test_ley3_write_density_read_under_the_lock() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = false\ndensity = 160\n", 0o600);
    let held = soos_companion_state::try_lock_file(&path, uid())
        .unwrap()
        .expect("the test holds the lock");
    assert_eq!(
        set_enabled(&path, uid(), true, &random_ok()),
        Err(WriteError::Locked)
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        b"enabled = false\ndensity = 160\n",
        "nothing is written while the lock is held"
    );
    drop(held);
    assert_eq!(set_enabled(&path, uid(), true, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), text_of(true, 160));
}

/// LEY3: a failing randomness source is `Io` and leaves the file and the directory as they
/// were.
#[test]
fn test_ley3_write_random_failure_writes_nothing() {
    let root = private_dir();
    let path = soos_dir(root.path(), 0o700);
    write_file(&path, b"enabled = false\ndensity = 200\n", 0o600);
    assert_eq!(
        set_enabled(&path, uid(), true, &random_failing()),
        Err(WriteError::Io)
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        b"enabled = false\ndensity = 200\n"
    );
    let names = entries(path.parent().unwrap());
    assert!(
        names.iter().all(|n| !n.contains(".tmp-")),
        "no temporary file: {names:?}"
    );
}
