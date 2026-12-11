//! Owner and mode check of the deployed model store (security review 2026-11-10, GitHub #555
//! INFR-03; ADR "Root-Owned Read-Only Model Store").
//!
//! The compiled allow-list ([`crate::pinned`]) binds every model hash to the binary. A root
//! process additionally refuses a store that someone other than root could have changed: the
//! models directory, the manifest (and its directory when it lives elsewhere) and every model
//! file the manifest lists must be owned by the required UID, must not be a symbolic link and
//! must carry neither the group- nor the world-write bit. The directory is checked first: once
//! it is root-owned and not writable by others, only root can replace the files checked after
//! it. Non-root processes (user, development and test runs) skip the check and keep their own
//! `models/` directory ([`ModelRegistry::verify_store_owner_for_euid`]).

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::error::InferenceError;
use crate::pinned::is_single_normal_component;
use crate::registry::ModelRegistry;

/// Group- and world-write permission bits.
const GROUP_OR_WORLD_WRITE: u32 = 0o022;

/// The effective UID whose processes must find a root-owned store.
const ROOT_UID: u32 = 0;

/// Expected kind of a store entry.
#[derive(Clone, Copy)]
enum Kind {
    Directory,
    File,
}

fn not_trusted(path: &Path, detail: &str) -> InferenceError {
    InferenceError::ModelStoreNotTrusted {
        path: path.to_path_buf(),
        detail: detail.to_string(),
    }
}

/// Checks one store entry without following a symbolic link.
fn check_entry(path: &Path, kind: Kind, owner_uid: u32) -> Result<(), InferenceError> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| not_trusted(path, "cannot be inspected (missing or unreadable)"))?;
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        return Err(not_trusted(path, "is a symbolic link"));
    }
    let kind_ok = match kind {
        Kind::Directory => file_type.is_dir(),
        Kind::File => file_type.is_file(),
    };
    if !kind_ok {
        return Err(not_trusted(path, "has an unexpected file type"));
    }
    if meta.uid() != owner_uid {
        return Err(not_trusted(path, "is not owned by the required user"));
    }
    if meta.mode() & GROUP_OR_WORLD_WRITE != 0 {
        return Err(not_trusted(path, "is group- or world-writable"));
    }
    Ok(())
}

impl ModelRegistry {
    /// Refuses the store unless the models directory, the manifest (and its directory when it
    /// is not the models directory) and every model file of the manifest are owned by
    /// `owner_uid`, are not symbolic links and are neither group- nor world-writable. A
    /// `filename` that is not one plain file name is refused before any path is joined.
    ///
    /// Errors: [`InferenceError::ModelStoreNotTrusted`] for the first defect found (directory
    /// first, then the manifest, then model files in sorted id order). No model byte is read.
    pub fn verify_store_owner(&self, owner_uid: u32) -> Result<(), InferenceError> {
        let config = self.config();
        let models_dir = config.models_dir.as_path();
        check_entry(models_dir, Kind::Directory, owner_uid)?;
        if let Some(manifest_dir) = config.manifest_path.parent() {
            if !manifest_dir.as_os_str().is_empty() && manifest_dir != models_dir {
                check_entry(manifest_dir, Kind::Directory, owner_uid)?;
            }
        }
        check_entry(&config.manifest_path, Kind::File, owner_uid)?;

        let manifest = self.manifest();
        let mut ids: Vec<&String> = manifest.models.keys().collect();
        ids.sort();
        for id in ids {
            let Some(meta) = manifest.models.get(id) else {
                continue;
            };
            if !is_single_normal_component(&meta.filename) {
                return Err(not_trusted(
                    models_dir,
                    "a manifest filename is not a single plain file name",
                ));
            }
            check_entry(&models_dir.join(&meta.filename), Kind::File, owner_uid)?;
        }
        Ok(())
    }

    /// Production entry point (owner decision 2026-12-10, GitHub #555 Q3): a process running
    /// with effective UID 0 requires a root-owned store ([`Self::verify_store_owner`] with UID
    /// 0) and fails closed otherwise; any other `euid` skips the check, so user, development
    /// and test runs keep a `models/` directory of their own. Called by `soos-daemon`,
    /// `soos-enroll` and `soos-gui` after [`Self::verify_pinned`] and before
    /// [`Self::verify_integrity`].
    pub fn verify_store_owner_for_euid(&self, euid: u32) -> Result<(), InferenceError> {
        if euid == ROOT_UID {
            self.verify_store_owner(ROOT_UID)
        } else {
            Ok(())
        }
    }
}
