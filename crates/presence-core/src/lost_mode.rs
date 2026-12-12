//! Lost mode: a runtime latch that stops face `Auth` and presence unlock until an
//! administrator clears it (security review 2026-11-10, PPHY-02 / GitHub #570).
//!
//! The latch is the presence or absence of `<dir>/lost-mode`, probed fail closed exactly like
//! [`crate::switch::PresenceSwitch::is_engaged`] and `pam_soos::config::flag_present`.
//! `dir` is the daemon runtime directory (`/run/soos`, `0750 root:soos`): only root can create
//! or remove an entry there, so a member of the `soos` group can read the state (`status`) but
//! never clear it (`clear` needs root).
//!
//! The latch is deliberately **not** persisted under `/etc/soos` (fix-design caveat `G302-05`
//! of GitHub #486): the daemon needs no write access outside its own runtime directory, and a
//! reboot — which clears `/run` — also destroys every locked session and forces the initial
//! login through the password, because face never serves a login with no pre-existing session
//! (ADR 2026-09-30 "Local Session Binding for Facial `Auth`"). A daemon stop, crash or restart
//! does **not** clear the latch: the unit sets `RuntimeDirectoryPreserve=yes`, so systemd keeps
//! `/run/soos` across restarts; without it `Restart=on-failure` would silently disarm lost mode.
//!
//! See §6 of `AI/architect_spec_face_service_scope.md` for why arming the latch can never be
//! abused as a local denial of service against its own owner.
//!
//! Moved verbatim from `crates/daemon/src/lost_mode.rs` (GitHub #671, follow-up of PR 10 of the
//! split); `soos-daemon` re-exports it as `soos_daemon::lost_mode`. [`LostMode::arm`] returns
//! [`PresenceError::Io`], which the daemon maps to its `Io` variant with the same message.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::PresenceError;

/// Name of the latch file inside the runtime directory.
pub const LOST_MODE_FLAG: &str = "lost-mode";

/// Mode of the latch file: readable by `root:soos`, written by root only.
pub const LOST_MODE_FLAG_MODE: u32 = 0o640;

/// Runtime lost-mode latch.
#[derive(Debug, Clone)]
pub struct LostMode {
    dir: PathBuf,
}

/// Outcome of [`LostMode::arm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostModeArm {
    /// The latch did not exist and was created.
    Armed,
    /// The latch already existed; nothing was written and nothing is logged.
    AlreadyArmed,
}

impl LostMode {
    /// Watches the latch file of `dir` (production: the daemon's socket runtime directory).
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The runtime directory this latch watches.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `true` when the latch file exists as any directory entry, and on any stat error other
    /// than `NotFound` (fail closed, security review 2026-11-10, PAM-02 / GitHub #559 rule
    /// applied to this latch too). Re-evaluated on every call; no cache, so a TOCTOU swap of
    /// the entry is observed on the next call.
    #[must_use]
    pub fn is_engaged(&self) -> bool {
        match std::fs::symlink_metadata(self.dir.join(LOST_MODE_FLAG)) {
            Ok(_) => true,
            Err(err) => err.kind() != ErrorKind::NotFound,
        }
    }

    /// Creates the latch file with [`LOST_MODE_FLAG_MODE`]. Idempotent: an existing latch is
    /// [`LostModeArm::AlreadyArmed`] and is not rewritten.
    ///
    /// # Errors
    /// [`PresenceError::Io`] when the runtime directory is missing or the create fails for a
    /// reason other than the file already existing.
    pub fn arm(&self) -> Result<LostModeArm, PresenceError> {
        use std::fs::OpenOptions;
        use std::os::unix::fs::OpenOptionsExt;

        let path = self.dir.join(LOST_MODE_FLAG);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(LOST_MODE_FLAG_MODE)
            .open(&path)
        {
            Ok(_) => Ok(LostModeArm::Armed),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(LostModeArm::AlreadyArmed),
            Err(err) => Err(PresenceError::Io(err)),
        }
    }
}

/// Decides whether `peer_uid` may arm lost mode for `requested_uid`.
///
/// Root arms it for anyone. Any other peer must declare its own UID. No local-seat session is
/// required: the owner must be able to arm lost mode from an SSH session on a machine they no
/// longer hold, and arming only ever *adds* restrictions (see the module doc and §6 of the
/// spec), so this is deliberately looser than `soos_daemon::session_policy`'s `Auth` rule.
///
/// # Errors
/// [`LostModeDenied::UidMismatch`] when `peer_uid` is neither root nor `requested_uid`.
pub fn authorize_lost_mode(peer_uid: u32, requested_uid: u32) -> Result<(), LostModeDenied> {
    if peer_uid == 0 || peer_uid == requested_uid {
        Ok(())
    } else {
        Err(LostModeDenied::UidMismatch {
            peer_uid,
            requested_uid,
        })
    }
}

/// Why [`authorize_lost_mode`] refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LostModeDenied {
    /// `peer_uid` is neither root nor `requested_uid`.
    #[error("peer uid {peer_uid} may not arm lost mode for uid {requested_uid}")]
    UidMismatch {
        /// Real UID of the connecting peer (`SO_PEERCRED`).
        peer_uid: u32,
        /// UID declared in the request.
        requested_uid: u32,
    },
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Unit tests of the lost-mode latch use direct assertions"
)]
mod tests {
    use super::*;

    #[test]
    fn is_engaged_false_when_absent() {
        let temp = tempfile::tempdir().unwrap();
        let latch = LostMode::new(temp.path().to_path_buf());
        assert!(!latch.is_engaged());
    }

    #[test]
    fn arm_then_is_engaged_true() {
        let temp = tempfile::tempdir().unwrap();
        let latch = LostMode::new(temp.path().to_path_buf());
        assert_eq!(latch.arm().unwrap(), LostModeArm::Armed);
        assert!(latch.is_engaged());
    }

    #[test]
    fn arm_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        let latch = LostMode::new(temp.path().to_path_buf());
        assert_eq!(latch.arm().unwrap(), LostModeArm::Armed);
        assert_eq!(latch.arm().unwrap(), LostModeArm::AlreadyArmed);
        assert!(latch.is_engaged());
    }

    #[test]
    fn arm_fails_when_runtime_dir_is_missing() {
        let temp = tempfile::tempdir().unwrap();
        let latch = LostMode::new(temp.path().join("does-not-exist"));
        assert!(latch.arm().is_err());
    }

    #[test]
    fn is_engaged_fails_closed_on_dangling_symlink() {
        let temp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            temp.path().join("never-exists"),
            temp.path().join(LOST_MODE_FLAG),
        )
        .unwrap();
        let latch = LostMode::new(temp.path().to_path_buf());
        assert!(latch.is_engaged());
    }

    #[test]
    fn is_engaged_reevaluates_every_call() {
        let temp = tempfile::tempdir().unwrap();
        let latch = LostMode::new(temp.path().to_path_buf());
        assert!(!latch.is_engaged());
        latch.arm().unwrap();
        assert!(latch.is_engaged());
        std::fs::remove_file(temp.path().join(LOST_MODE_FLAG)).unwrap();
        assert!(!latch.is_engaged());
    }

    #[test]
    fn authorize_root_arms_for_anyone() {
        assert!(authorize_lost_mode(0, 1000).is_ok());
        assert!(authorize_lost_mode(0, 0).is_ok());
    }

    #[test]
    fn authorize_peer_arms_for_itself() {
        assert!(authorize_lost_mode(1000, 1000).is_ok());
    }

    #[test]
    fn authorize_peer_cannot_arm_for_another_uid() {
        assert_eq!(
            authorize_lost_mode(1000, 1001),
            Err(LostModeDenied::UidMismatch {
                peer_uid: 1000,
                requested_uid: 1001
            })
        );
    }

    #[cfg(test)]
    proptest::proptest! {
        #[test]
        fn prop_authorize_only_root_or_self_succeeds(peer in 0u32..5, requested in 0u32..5) {
            let result = authorize_lost_mode(peer, requested);
            if peer == 0 || peer == requested {
                proptest::prop_assert!(result.is_ok());
            } else {
                proptest::prop_assert!(result.is_err());
            }
        }
    }
}
