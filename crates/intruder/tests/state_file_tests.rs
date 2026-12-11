//! Contract of the armed-state file `remote-intruder-alarm.json` (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.4 "State file rules"; test contract §1b.11
//! test 12; matrix ITA13).
//!
//! Every file lives in a `TempDir` made 0700. A FIFO read runs on a helper thread with a
//! bounded wait, so an implementation that blocks on a FIFO fails instead of hanging.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use soos_intruder::{
    read_state, stamp, state_path_next_to, write_state, ArmSource, ArmedState, StateFileError,
    MAX_STATE_FILE_BYTES, STATE_FILE_NAME, STATE_FILE_VERSION,
};

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

/// A 0700 temporary directory and the state path inside it.
fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join(STATE_FILE_NAME);
    (d, path)
}

/// Writes raw `bytes` with `mode`.
fn put(path: &Path, bytes: &[u8], mode: u32) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

const VALID: &str = r#"{"v":1,"armed":true,"changed_unix_ms":1700000000000,"by":"pc"}"#;

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// ITA13: constants.
#[test]
fn test_ita13_state_file_constants() {
    assert_eq!(STATE_FILE_NAME, "remote-intruder-alarm.json");
    assert_eq!(STATE_FILE_VERSION, 1);
    assert_eq!(MAX_STATE_FILE_BYTES, 256);
}

/// ITA13 (test 12): a write then a read gives back the same document; the stamp of the read
/// equals `stamp`.
#[test]
fn test_ita13_state_file_round_trip() {
    let (_d, path) = dir();
    for (armed, by, at) in [
        (true, ArmSource::Pc, 1_700_000_000_123),
        (false, ArmSource::Phone, 1_700_000_000_456),
    ] {
        write_state(&path, uid(), armed, by, at).unwrap();
        let (state, read_stamp) = read_state(&path, uid()).unwrap().expect("present");
        assert_eq!(
            state,
            ArmedState {
                v: STATE_FILE_VERSION,
                armed,
                changed_unix_ms: at,
                by,
            }
        );
        assert_eq!(stamp(&path).unwrap(), Some(read_stamp));
    }
}

/// ITA13 (test 12): the wire form is the documented JSON (`by` is `"pc"` or `"phone"`).
#[test]
fn test_ita13_state_file_wire_form() {
    let (_d, path) = dir();
    write_state(&path, uid(), true, ArmSource::Pc, 42).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"v": 1, "armed": true, "changed_unix_ms": 42, "by": "pc"})
    );
    put(&path, VALID.as_bytes(), 0o600);
    let (state, _) = read_state(&path, uid()).unwrap().unwrap();
    assert_eq!(state.by, ArmSource::Pc);
    put(
        &path,
        VALID.replace("\"pc\"", "\"phone\"").as_bytes(),
        0o600,
    );
    assert_eq!(
        read_state(&path, uid()).unwrap().unwrap().0.by,
        ArmSource::Phone
    );
}

/// ITA13 (test 12): a missing file is `None` (disarmed), for `read_state` and `stamp`.
#[test]
fn test_ita13_state_file_missing_is_none() {
    let (_d, path) = dir();
    assert_eq!(read_state(&path, uid()).unwrap(), None);
    assert_eq!(stamp(&path).unwrap(), None);
}

/// ITA13 (test 12): a symbolic link is refused, even to a valid file.
#[test]
fn test_ita13_state_file_symlink_refused() {
    let (d, path) = dir();
    let target = d.path().join("real.json");
    put(&target, VALID.as_bytes(), 0o600);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(read_state(&path, uid()), Err(StateFileError::NotRegular));
}

/// ITA13 (test 12): a FIFO is refused without blocking.
#[test]
fn test_ita13_state_file_fifo_refused_without_blocking() {
    let (_d, path) = dir();
    nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let (tx, rx) = mpsc::channel();
    let p = path.clone();
    let u = uid();
    std::thread::spawn(move || {
        let _ = tx.send(read_state(&p, u));
    });
    let result = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("read_state must not block on a FIFO");
    assert_eq!(result, Err(StateFileError::NotRegular));
    // Unblock a stuck reader, if any, so the thread ends.
    let _ = fs::OpenOptions::new()
        .write(true)
        .custom_flags_nonblock()
        .open(&path);
}

/// `O_NONBLOCK` for the unblocking writer above.
trait NonBlock {
    fn custom_flags_nonblock(&mut self) -> &mut Self;
}

impl NonBlock for fs::OpenOptions {
    fn custom_flags_nonblock(&mut self) -> &mut Self {
        std::os::unix::fs::OpenOptionsExt::custom_flags(self, nix::libc::O_NONBLOCK)
    }
}

/// ITA13 (test 12): a directory is refused.
#[test]
fn test_ita13_state_file_directory_refused() {
    let (_d, path) = dir();
    fs::create_dir(&path).unwrap();
    assert!(read_state(&path, uid()).is_err());
}

/// ITA13 (test 12): a file owned by another uid is refused (skipped as root, where the
/// expected uid of the test would be root's own).
#[test]
fn test_ita13_state_file_wrong_owner_refused() {
    if is_root() {
        return;
    }
    let (_d, path) = dir();
    put(&path, VALID.as_bytes(), 0o600);
    assert_eq!(
        read_state(&path, uid().wrapping_add(1)),
        Err(StateFileError::WrongOwner)
    );
}

/// ITA13 (test 12): group or other bits are refused (0640, 0604, 0660, 0644).
#[test]
fn test_ita13_state_file_insecure_mode_refused() {
    let (_d, path) = dir();
    for mode in [0o640, 0o604, 0o660, 0o644, 0o610] {
        put(&path, VALID.as_bytes(), mode);
        assert_eq!(
            read_state(&path, uid()),
            Err(StateFileError::InsecureMode),
            "mode {mode:o}"
        );
    }
    put(&path, VALID.as_bytes(), 0o400);
    assert!(read_state(&path, uid()).unwrap().is_some(), "0400 is fine");
}

/// ITA13 (test 12): 256 bytes are accepted, 257 refused.
#[test]
fn test_ita13_state_file_size_bound() {
    let (_d, path) = dir();
    let pad = |n: usize| {
        let mut s = VALID.to_string();
        while s.len() < n {
            s.push(' ');
        }
        s
    };
    put(&path, pad(256).as_bytes(), 0o600);
    assert!(read_state(&path, uid()).unwrap().is_some(), "256 bytes");
    put(&path, pad(257).as_bytes(), 0o600);
    assert_eq!(read_state(&path, uid()), Err(StateFileError::TooLarge));
    put(&path, &vec![b' '; 1 << 20], 0o600);
    assert_eq!(read_state(&path, uid()), Err(StateFileError::TooLarge));
}

/// ITA13 (test 12): an unknown field, `v: 2`, a missing field, bad JSON and a wrong `by`
/// are `Malformed`.
#[test]
fn test_ita13_state_file_malformed_refused() {
    let (_d, path) = dir();
    for body in [
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"pc","extra":1}"#,
        r#"{"v":2,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
        r#"{"v":0,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
        r#"{"v":1,"armed":true,"by":"pc"}"#,
        r#"{"v":1,"armed":"yes","changed_unix_ms":1,"by":"pc"}"#,
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"root"}"#,
        "{not json",
        "",
        "[]",
    ] {
        put(&path, body.as_bytes(), 0o600);
        assert_eq!(
            read_state(&path, uid()),
            Err(StateFileError::Malformed),
            "{body}"
        );
    }
}

/// ITA13 (test 12): a write creates mode 0600 owned by the uid, whatever the umask, and
/// replaces an existing file.
#[test]
fn test_ita13_state_file_write_mode_0600() {
    let (_d, path) = dir();
    write_state(&path, uid(), true, ArmSource::Pc, 1).unwrap();
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), uid());
    write_state(&path, uid(), false, ArmSource::Pc, 2).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert!(!read_state(&path, uid()).unwrap().unwrap().0.armed);
}

/// ITA13: the stamp changes when the content changes.
#[test]
fn test_ita13_state_file_stamp_changes_with_content() {
    let (_d, path) = dir();
    write_state(&path, uid(), true, ArmSource::Pc, 1).unwrap();
    let a = stamp(&path).unwrap().expect("present");
    write_state(&path, uid(), false, ArmSource::Pc, 2).unwrap();
    let b = stamp(&path).unwrap().expect("present");
    assert_ne!(a, b);
    assert_eq!(
        a.len,
        fs::metadata(&path).unwrap().len() - 1,
        "true vs false"
    );
}

/// ITA13 (test 12): a group- or other-writable directory is `UnsafeDir`; nothing is written.
#[test]
fn test_ita13_state_file_unsafe_dir_refused() {
    for mode in [0o770, 0o707, 0o777] {
        let (d, path) = dir();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            write_state(&path, uid(), true, ArmSource::Pc, 1),
            Err(StateFileError::UnsafeDir),
            "dir mode {mode:o}"
        );
        assert!(entries(d.path()).is_empty(), "nothing written");
    }
}

/// ITA13 (test 12): no temp file is left after a failed write (the target is a non-empty
/// directory, so the rename fails).
#[test]
fn test_ita13_state_file_failed_write_leaves_no_temp_file() {
    let (d, path) = dir();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("keep"), b"x").unwrap();
    assert!(write_state(&path, uid(), true, ArmSource::Pc, 1).is_err());
    assert_eq!(entries(d.path()), vec![STATE_FILE_NAME.to_string()]);
}

/// ITA13: the state file sits next to `remote.toml`.
#[test]
fn test_ita13_state_path_next_to_remote_toml() {
    assert_eq!(
        state_path_next_to(Path::new("/home/u/.config/soos/remote.toml")),
        Some(PathBuf::from(
            "/home/u/.config/soos/remote-intruder-alarm.json"
        ))
    );
    assert_eq!(state_path_next_to(Path::new("/")), None);
}
