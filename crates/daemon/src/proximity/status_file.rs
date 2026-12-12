//! The runtime status file `<socket_dir>/proximity-status` (`/run/soos/proximity-status` in
//! production; GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"), read by
//! `soos-admin status` and `soos-admin proximity status`.
//!
//! Root-owned `0640`, enums only (`soos_proximity::encode_status`): no address, RSSI value, key
//! or time, and no history (one current view, overwritten). Written atomically: a temporary file
//! created with `create_new` and `O_NOFOLLOW`, then renamed over the record; a stale temporary
//! file is unlinked first, never opened.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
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
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(STATUS_FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&temp)?;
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
