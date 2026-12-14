//! Contract of the phone-set threshold file `remote-intruder-threshold.json` (GitHub #839,
//! architect spec `AI/architect_spec_intruder_threshold_phone.md` §3.1, §3.2, D-1, D-2; test
//! contract §10 tests 1 to 10; matrix ITA64).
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
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use soos_intruder::{
    read_state, read_threshold, threshold_path_next_to, write_state, write_threshold, ArmSource,
    StateFileError, Threshold, ThresholdState, MAX_THRESHOLD_FILE_BYTES, STATE_FILE_NAME,
    THRESHOLD_FILE_NAME, THRESHOLD_FILE_VERSION,
};

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

fn threshold(n: u64) -> Threshold {
    Threshold::new(n).unwrap()
}

/// A 0700 temporary directory and the threshold path inside it (the literal name of the spec,
/// so a wrong constant cannot hide a wrong path).
fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join("remote-intruder-threshold.json");
    (d, path)
}

/// Writes raw `bytes` with `mode`.
fn put(path: &Path, bytes: &[u8], mode: u32) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

const VALID: &str = r#"{"v":1,"threshold":4,"changed_unix_ms":1765700000000,"by":"phone"}"#;

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// ITA64 (test 1): the name, version 1, at most 128 bytes; the name differs from the
/// armed-state file's.
#[test]
fn test_ita64_threshold_file_constants() {
    assert_eq!(THRESHOLD_FILE_NAME, "remote-intruder-threshold.json");
    assert_eq!(THRESHOLD_FILE_VERSION, 1);
    assert_eq!(MAX_THRESHOLD_FILE_BYTES, 128);
    assert_ne!(THRESHOLD_FILE_NAME, STATE_FILE_NAME);
    assert!(
        VALID.len() < 80,
        "the largest valid document is under 80 bytes"
    );
}

/// ITA64 (test 2): a write of 4 by the phone reads back as 4; the wire form is exactly
/// `v, threshold, changed_unix_ms, by`; the file is 0600 and owned by the uid; a second write
/// replaces it.
#[test]
fn test_ita64_threshold_file_round_trip_and_wire_form() {
    let (_d, path) = dir();
    write_threshold(
        &path,
        uid(),
        threshold(4),
        ArmSource::Phone,
        1_765_700_000_123,
    )
    .unwrap();
    let (state, t) = read_threshold(&path, uid()).unwrap().expect("present");
    assert_eq!(t, threshold(4));
    assert_eq!(
        state,
        ThresholdState {
            v: 1,
            threshold: 4,
            changed_unix_ms: 1_765_700_000_123,
            by: ArmSource::Phone,
        }
    );
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"v": 1, "threshold": 4, "changed_unix_ms": 1_765_700_000_123_u64, "by": "phone"})
    );
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), uid());

    for n in [1_u64, 10] {
        write_threshold(&path, uid(), threshold(n), ArmSource::Phone, 7).unwrap();
        let (state, t) = read_threshold(&path, uid()).unwrap().unwrap();
        assert_eq!(t.get() as u64, n);
        assert_eq!(state.threshold as u64, n);
        assert_eq!(state.changed_unix_ms, 7);
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    }
    // A hand-written valid document reads as well (the owner's own edit).
    put(&path, VALID.as_bytes(), 0o600);
    let (state, t) = read_threshold(&path, uid()).unwrap().unwrap();
    assert_eq!((state.threshold, t.get()), (4, 4));
    assert_eq!(state.by, ArmSource::Phone);
    put(&path, VALID.replace("phone", "pc").as_bytes(), 0o400);
    assert_eq!(
        read_threshold(&path, uid()).unwrap().unwrap().0.by,
        ArmSource::Pc,
        "0400 is fine; `by` is the shared ArmSource"
    );
}

/// ITA64 (test 3): a missing file is `None` (the `remote.toml` value applies).
#[test]
fn test_ita64_threshold_file_missing_is_none() {
    let (_d, path) = dir();
    assert_eq!(read_threshold(&path, uid()), Ok(None));
}

/// ITA64 (test 4, D-2): a threshold outside 1..=10 is `Malformed`, never clamped.
#[test]
fn test_ita64_threshold_file_out_of_range_is_malformed() {
    let (_d, path) = dir();
    for n in [0_u32, 11, 12, 100, 255] {
        let body = format!(r#"{{"v":1,"threshold":{n},"changed_unix_ms":1,"by":"phone"}}"#);
        put(&path, body.as_bytes(), 0o600);
        assert_eq!(
            read_threshold(&path, uid()),
            Err(StateFileError::Malformed),
            "{body}"
        );
    }
    // The bounds themselves are accepted.
    for n in [1_u32, 10] {
        let body = format!(r#"{{"v":1,"threshold":{n},"changed_unix_ms":1,"by":"phone"}}"#);
        put(&path, body.as_bytes(), 0o600);
        assert_eq!(
            read_threshold(&path, uid()).unwrap().unwrap().1.get() as u32,
            n
        );
    }
}

/// ITA64 (test 5): every bad type or shape is `Malformed`: 256, -1, 3.5, a string, `null`, a
/// missing key, an unknown key, `v` 2 or 0, a bad `by`, bad JSON, empty, an array.
#[test]
fn test_ita64_threshold_file_bad_types_are_malformed() {
    let (_d, path) = dir();
    for body in [
        r#"{"v":1,"threshold":256,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":-1,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":3.5,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":"4","changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":null,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":4,"by":"phone"}"#,
        r#"{"v":1,"threshold":4,"changed_unix_ms":1}"#,
        r#"{"threshold":4,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":4,"changed_unix_ms":1,"by":"phone","extra":1}"#,
        r#"{"v":1,"threshold":4,"changed_unix_ms":1,"by":"phone","armed":true}"#,
        r#"{"v":2,"threshold":4,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":0,"threshold":4,"changed_unix_ms":1,"by":"phone"}"#,
        r#"{"v":1,"threshold":4,"changed_unix_ms":1,"by":"root"}"#,
        r#"{"v":1,"armed":true,"changed_unix_ms":1,"by":"pc"}"#,
        "{not json",
        "",
        "[]",
        "4",
    ] {
        put(&path, body.as_bytes(), 0o600);
        assert_eq!(
            read_threshold(&path, uid()),
            Err(StateFileError::Malformed),
            "{body}"
        );
    }
}

/// `O_NONBLOCK` for the unblocking writer of the FIFO case.
fn open_nonblocking_writer(path: &Path) {
    let _ = fs::OpenOptions::new()
        .write(true)
        .custom_flags(nix::libc::O_NONBLOCK)
        .open(path);
}

/// ITA64 (test 6): a symbolic link (even to a valid file), a FIFO (without blocking) and a
/// directory are `NotRegular`.
#[test]
fn test_ita64_threshold_file_symlink_fifo_dir_refused() {
    let (d, path) = dir();
    let target = d.path().join("real.json");
    put(&target, VALID.as_bytes(), 0o600);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(
        read_threshold(&path, uid()),
        Err(StateFileError::NotRegular),
        "symlink"
    );

    let (_d2, fifo) = dir();
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let (tx, rx) = mpsc::channel();
    let p = fifo.clone();
    let u = uid();
    std::thread::spawn(move || {
        let _ = tx.send(read_threshold(&p, u));
    });
    let result = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("read_threshold must not block on a FIFO");
    assert_eq!(result, Err(StateFileError::NotRegular), "fifo");
    open_nonblocking_writer(&fifo);

    let (_d3, as_dir) = dir();
    fs::create_dir(&as_dir).unwrap();
    assert_eq!(
        read_threshold(&as_dir, uid()),
        Err(StateFileError::NotRegular),
        "directory"
    );
}

/// ITA64 (test 7): another owner is `WrongOwner` (skipped as root), group or other bits are
/// `InsecureMode`, 129 bytes are `TooLarge` (128 are fine).
#[test]
fn test_ita64_threshold_file_owner_mode_size_refused() {
    let (_d, path) = dir();
    if !is_root() {
        put(&path, VALID.as_bytes(), 0o600);
        assert_eq!(
            read_threshold(&path, uid().wrapping_add(1)),
            Err(StateFileError::WrongOwner)
        );
    }
    for mode in [0o640, 0o604, 0o660, 0o644, 0o610] {
        put(&path, VALID.as_bytes(), mode);
        assert_eq!(
            read_threshold(&path, uid()),
            Err(StateFileError::InsecureMode),
            "mode {mode:o}"
        );
    }
    let pad = |n: usize| {
        let mut s = VALID.to_string();
        while s.len() < n {
            s.push(' ');
        }
        s
    };
    put(&path, pad(128).as_bytes(), 0o600);
    assert!(
        read_threshold(&path, uid()).unwrap().is_some(),
        "128 bytes are accepted"
    );
    put(&path, pad(129).as_bytes(), 0o600);
    assert_eq!(read_threshold(&path, uid()), Err(StateFileError::TooLarge));
    put(&path, &vec![b' '; 1 << 20], 0o600);
    assert_eq!(read_threshold(&path, uid()), Err(StateFileError::TooLarge));
}

/// ITA64 (test 8): a group- or other-writable directory is `UnsafeDir`; the directory listing
/// is unchanged (no temp file, no target); a failed rename leaves no temp file either.
#[test]
fn test_ita64_threshold_file_unsafe_dir_leaves_no_temp() {
    for mode in [0o770, 0o707, 0o777] {
        let (d, path) = dir();
        put(&d.path().join("keep"), b"x", 0o600);
        let before = entries(d.path());
        fs::set_permissions(d.path(), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            write_threshold(&path, uid(), threshold(4), ArmSource::Phone, 1),
            Err(StateFileError::UnsafeDir),
            "dir mode {mode:o}"
        );
        assert_eq!(entries(d.path()), before, "nothing written");
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let (d, path) = dir();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("keep"), b"x").unwrap();
    assert!(write_threshold(&path, uid(), threshold(4), ArmSource::Phone, 1).is_err());
    assert_eq!(
        entries(d.path()),
        vec!["remote-intruder-threshold.json".to_string()],
        "no temp file left"
    );
}

/// ITA64 (test 9): the threshold file sits next to `remote.toml`, like the armed-state file.
#[test]
fn test_ita64_threshold_path_next_to_remote_toml() {
    assert_eq!(
        threshold_path_next_to(Path::new("/home/u/.config/soos/remote.toml")),
        Some(PathBuf::from(
            "/home/u/.config/soos/remote-intruder-threshold.json"
        ))
    );
    assert_eq!(
        threshold_path_next_to(Path::new("/etc/soos/remote.toml"))
            .unwrap()
            .parent(),
        Some(Path::new("/etc/soos")),
        "the same directory as the armed-state file"
    );
    assert_eq!(threshold_path_next_to(Path::new("/")), None);
}

/// ITA64 (test 10, F3): writing the threshold file leaves the armed-state file's bytes and
/// `read_state` result unchanged, and writing the armed-state file leaves the threshold file
/// unchanged; neither reader accepts the other's document.
#[test]
fn test_ita64_threshold_file_independent_of_armed_state() {
    let (d, path) = dir();
    let state_path = d.path().join(STATE_FILE_NAME);
    write_state(&state_path, uid(), true, ArmSource::Pc, 1_700_000_000_000).unwrap();
    let state_bytes = fs::read(&state_path).unwrap();
    let state_read = read_state(&state_path, uid()).unwrap();

    write_threshold(
        &path,
        uid(),
        threshold(6),
        ArmSource::Phone,
        1_765_700_000_000,
    )
    .unwrap();
    assert_eq!(fs::read(&state_path).unwrap(), state_bytes);
    assert_eq!(read_state(&state_path, uid()).unwrap(), state_read);

    let threshold_bytes = fs::read(&path).unwrap();
    write_state(
        &state_path,
        uid(),
        false,
        ArmSource::Phone,
        1_700_000_000_001,
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), threshold_bytes);
    assert_eq!(
        read_threshold(&path, uid()).unwrap().unwrap().1,
        threshold(6)
    );

    assert_eq!(
        read_threshold(&state_path, uid()),
        Err(StateFileError::Malformed),
        "the armed-state document is no threshold document"
    );
    assert_eq!(
        read_state(&path, uid()),
        Err(StateFileError::Malformed),
        "the threshold document is no armed-state document"
    );
}
