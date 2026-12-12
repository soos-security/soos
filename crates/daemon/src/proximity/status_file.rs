//! The runtime status file `<socket_dir>/proximity-status` (`/run/soos/proximity-status` in
//! production; GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"), read by
//! `soos-admin status` and `soos-admin proximity status`.
//!
//! Root-owned `0640`, enums only (`soos_proximity::encode_status`): no address, RSSI value, key
//! or time, and no history (one current view, overwritten). Written atomically: a temporary file
//! created with `create_new` and `O_NOFOLLOW`, then renamed over the record; a stale temporary
//! file is unlinked first, never opened.
//!
//! The file takes the group of the runtime directory before the rename (GitHub #682 last code
//! slice): `root:soos` in production, like `/run/soos` (`0750 root:soos`), so the members of the
//! socket group (`soos-gui`, `soos-admin status` without sudo) read it and nobody else does. A
//! failed re-grouping (an unprivileged harness) keeps the creator's group: never wider.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use soos_proximity::{encode_status, RuntimeStatus};

/// Status file name inside the daemon's runtime directory.
pub const STATUS_FILE: &str = "proximity-status";
/// Mode of the status file (root and the root group read it).
pub const STATUS_FILE_MODE: u32 = 0o640;
/// Temporary file of an in-flight write.
const STATUS_TEMP_FILE: &str = ".proximity-status.tmp";

/// Writes `status` atomically into `dir`.
///
/// # Errors
/// The I/O error kind only (no path).
pub fn write_status(dir: &Path, status: &RuntimeStatus) -> Result<(), ErrorKind> {
    let temp = dir.join(STATUS_TEMP_FILE);
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.kind()),
    }
    let group = fs::metadata(dir).map(|meta| meta.gid()).ok();
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(STATUS_FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&temp)?;
        if let Some(gid) = group {
            // Best effort: on failure the file keeps the creator's group (narrower, not wider).
            let _ = std::os::unix::fs::fchown(&file, None, Some(gid));
        }
        file.write_all(encode_status(status).as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(STATUS_FILE))
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(error.kind());
    }
    Ok(())
}

/// Removes the status file (daemon stop); a missing file is fine.
pub fn remove_status(dir: &Path) {
    let _ = fs::remove_file(dir.join(STATUS_FILE));
    let _ = fs::remove_file(dir.join(STATUS_TEMP_FILE));
}
