//! Shared fixtures of the `soos-lock-eyes` contract: private temporary directories, the
//! current uid and a deterministic CSPRNG stand-in for the `write_atomic` seam.

#![allow(
    dead_code,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The uid of this test process (the owner of every file it creates).
pub fn uid() -> u32 {
    fs::metadata("/proc/self").map(|m| m.uid()).unwrap()
}

/// A `0700` temporary directory.
pub fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

/// `<root>/soos` created with `mode`, and the setting path inside it.
pub fn soos_dir(root: &Path, mode: u32) -> PathBuf {
    let dir = root.join("soos");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
    dir.join("lock-eyes.toml")
}

/// Writes `bytes` at `path` with `mode`.
pub fn write_file(path: &Path, bytes: &[u8], mode: u32) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The permission bits of `path` (not following a symbolic link).
pub fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

/// The randomness seam of `write_atomic`, as the companion passes it (a shared pointer to a
/// fill closure).
pub type Random = Box<dyn Fn(&mut [u8]) -> Result<(), ()>>;

/// A fill closure that always succeeds (deterministic bytes; tests only).
pub fn random_ok() -> Random {
    Box::new(|buf: &mut [u8]| {
        buf.fill(0x5a);
        Ok(())
    })
}

/// A fill closure that always fails.
pub fn random_failing() -> Random {
    Box::new(|_: &mut [u8]| Err(()))
}

/// The names of the entries of `dir`, sorted.
pub fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
