//! Per-user presence auto-unlock opt-in (security review 2026-11-10, DPRS-02 / GitHub #516).
//!
//! The choice is one empty marker per user next to the template: `<uid>.presence-off`.
//!
//! - **Marker absent: presence is allowed.** Every enrollment that existed before this feature
//!   has no marker and therefore keeps presence unlock after an upgrade (owner ruling: a silent
//!   removal of a working unlock path is worse than the risk it closes).
//! - **Marker present: presence is off.** The enrollment paths of the administrative tools write
//!   it for a *new* enrollment ([`BiometricStore::enroll_with_presence_default`]); the owner
//!   opts in with [`BiometricStore::set_presence_enabled`] (`soos-enroll presence on`).
//! - **Fail closed.** Any directory entry at the marker path, of any type, and any `lstat`
//!   error other than `NotFound`, reads as "off" ([`BiometricStore::presence_enabled`]).
//!
//! The marker never carries biometric data and is only ever *read* by the daemon.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use crate::error::BiometricStoreError;
use crate::store::{sync_dir, BiometricStore};
use crate::template::BiometricTemplate;

/// Suffix of the per-user presence-off marker: `<uid>.presence-off`.
pub const PRESENCE_OFF_SUFFIX: &str = ".presence-off";

/// Mode of a marker file (root only; it holds no data).
const PRESENCE_MARKER_MODE: u32 = 0o600;

impl BiometricStore {
    fn presence_marker_path(&self, uid: u32) -> PathBuf {
        self.base_dir_path()
            .join(format!("{uid}{PRESENCE_OFF_SUFFIX}"))
    }

    /// Whether presence auto-unlock may serve `uid`: `true` only when no entry exists at the
    /// marker path. Fails closed: any entry, and any error other than `NotFound`, is `false`.
    /// Re-evaluated on every call (no cache).
    #[must_use]
    pub fn presence_enabled(&self, uid: u32) -> bool {
        match std::fs::symlink_metadata(self.presence_marker_path(uid)) {
            Ok(_) => false,
            Err(err) => err.kind() == ErrorKind::NotFound,
        }
    }

    /// Opts `uid` in (`true`, removes the marker) or out (`false`, creates it). Idempotent.
    /// Runs under the exclusive store lock like [`BiometricStore::enroll`].
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::LockTimeout`], or [`BiometricStoreError::Io`] when the marker
    /// cannot be created or removed (a marker that is a directory included).
    pub fn set_presence_enabled(&self, uid: u32, enabled: bool) -> Result<(), BiometricStoreError> {
        let _lock = self.lock_store()?;
        self.write_presence_marker(uid, enabled)
    }

    /// Enrolls `template` like [`BiometricStore::enroll`]; when the user had **no** template
    /// before, the presence-off marker is written first, so a new enrollment defaults to
    /// presence off and never shows a template without its marker. Replacing an existing
    /// template leaves the marker, and therefore the user's earlier choice, untouched.
    ///
    /// # Errors
    ///
    /// The errors of [`BiometricStore::enroll`] and of [`BiometricStore::set_presence_enabled`].
    pub fn enroll_with_presence_default(
        &self,
        template: &BiometricTemplate,
    ) -> Result<(), BiometricStoreError> {
        let _lock = self.lock_store()?;
        let path = self.template_path(template.uid)?;
        let is_new = match std::fs::symlink_metadata(&path) {
            Ok(_) => false,
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => return Err(BiometricStoreError::Io(err)),
        };
        if is_new {
            self.write_presence_marker(template.uid, false)?;
        }
        self.write_template(template, None)
    }

    /// [`BiometricStore::enroll_if_absent`] with the presence default of
    /// [`BiometricStore::enroll_with_presence_default`]: always a new enrollment, so the marker
    /// is always written first.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::AlreadyEnrolled`] (nothing written) plus the errors of
    /// [`BiometricStore::enroll_if_absent`].
    pub fn enroll_if_absent_with_presence_default(
        &self,
        template: &BiometricTemplate,
    ) -> Result<(), BiometricStoreError> {
        let _lock = self.lock_store()?;
        match std::fs::symlink_metadata(self.template_path(template.uid)?) {
            Ok(_) => return Err(BiometricStoreError::AlreadyEnrolled(template.uid)),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(BiometricStoreError::Io(err)),
        }
        self.write_presence_marker(template.uid, false)?;
        self.write_template(template, None)
    }

    /// Creates (`enabled == false`) or removes (`enabled == true`) the marker. The store lock
    /// is held by the caller.
    fn write_presence_marker(&self, uid: u32, enabled: bool) -> Result<(), BiometricStoreError> {
        let path = self.presence_marker_path(uid);
        if enabled {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
                Err(err) => return Err(BiometricStoreError::Io(err)),
            }
        } else {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(PRESENCE_MARKER_MODE)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path)
            {
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::AlreadyExists => return Ok(()),
                Err(err) => return Err(BiometricStoreError::Io(err)),
            }
        }
        sync_dir(self.base_dir_path())
    }
}
