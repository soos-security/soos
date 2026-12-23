//! Lost mode: a latch that stops face `Auth`, presence unlock, the tap unlock, the security key
//! unlock and the companion's remote unlock until an administrator clears it (security review
//! 2026-11-10, PPHY-02 / GitHub #570; persistence and lock on arming: GitHub #908, owner
//! decisions of 2026-12-23).
//!
//! The latch is the presence or absence of `<dir>/lost-mode`, probed fail closed exactly like
//! [`crate::switch::PresenceSwitch::is_engaged`] and `pam_soos::config::flag_present`.
//!
//! **Locations** (GitHub #908, ADR 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and
//! Refuses the Remote Unlock"): production wires the persistent state directory
//! [`LOST_MODE_STATE_DIR`] (`/var/lib/soos/latch`, `0750 root:soos`, inside the daemon's
//! `StateDirectory=`) with [`LostMode::with_state_dir`]; arming writes there, so the latch
//! survives a reboot and only root (`sudo soos-admin lost-mode clear`) removes it. The runtime
//! directory `dir` (`/run/soos`) still holds the dead-man stamp, and a latch armed there before
//! the upgrade keeps counting ([`LostMode::is_engaged`] probes both) and is copied to the state
//! directory at the daemon's start ([`LostMode::adopt_runtime_latch`]). Neither location is under
//! `/etc/soos` (fix-design caveat `G302-05` of GitHub #486): the daemon never writes there.
//! Without a state directory (every harness that never wires one) the runtime directory is the
//! only location, exactly as before.
//!
//! See §6 of `AI/architect_spec_face_service_scope.md` for why arming the latch can never be
//! abused as a local denial of service against its own owner: the worst state is the
//! password-only baseline.
//!
//! Moved from `crates/daemon/src/lost_mode.rs` (GitHub #671, follow-up of PR 10 of the split);
//! `soos-daemon` re-exports it as `soos_daemon::lost_mode`. [`LostMode::arm`] returns
//! [`PresenceError::Io`], which the daemon maps to its `Io` variant with the same message.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::PresenceError;

/// Name of the latch file inside the runtime directory.
pub const LOST_MODE_FLAG: &str = "lost-mode";

/// Mode of the latch file: readable by `root:soos`, written by root only.
pub const LOST_MODE_FLAG_MODE: u32 = 0o640;

/// Persistent directory of the latch (GitHub #908): under the daemon's `StateDirectory=`
/// (`/var/lib/soos`), which both unit definitions already make writable; never `/run` (cleared
/// by a reboot) and never `/etc/soos` (caveat `G302-05`).
pub const LOST_MODE_STATE_DIR: &str = "/var/lib/soos/latch";

/// Mode of [`LOST_MODE_STATE_DIR`]: the `soos` group can probe the latch (`soos-admin lost-mode
/// status` without sudo), only root can create or remove it.
pub const LOST_MODE_STATE_DIR_MODE: u32 = 0o750;

/// Lock attempts after one arming when the lock call fails (GitHub #908).
pub const LOST_MODE_LOCK_ATTEMPTS: u8 = 3;

/// The lost-mode latch: a runtime directory and, in production, a persistent state directory.
#[derive(Debug, Clone)]
pub struct LostMode {
    dir: PathBuf,
    state_dir: Option<PathBuf>,
}

/// Outcome of [`LostMode::arm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostModeArm {
    /// The latch did not exist and was created.
    Armed,
    /// The latch already existed; nothing was written and nothing is logged.
    AlreadyArmed,
    /// The persistent latch could not be created, so the runtime latch was (GitHub #908): lost
    /// mode is armed, but a reboot clears it. The caller logs one warning.
    ArmedUntilReboot,
}

impl LostMode {
    /// Watches the latch file of `dir` (production: the daemon's socket runtime directory).
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            state_dir: None,
        }
    }

    /// Adds the persistent state directory (production: [`LOST_MODE_STATE_DIR`]): arming writes
    /// there, and [`LostMode::is_engaged`] probes it as well as the runtime directory.
    #[must_use]
    pub fn with_state_dir(mut self, dir: PathBuf) -> Self {
        self.state_dir = Some(dir);
        self
    }

    /// The runtime directory of this latch (the dead-man stamp lives there).
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The persistent state directory, when wired.
    #[must_use]
    pub fn state_dir(&self) -> Option<&Path> {
        self.state_dir.as_deref()
    }

    /// The directory [`LostMode::arm`] writes to: the state directory, else the runtime one.
    #[must_use]
    pub fn latch_dir(&self) -> &Path {
        self.state_dir.as_deref().unwrap_or(&self.dir)
    }

    /// `true` when the latch file exists as any directory entry in the state directory or in
    /// the runtime directory, and on any stat error other than `NotFound` in either (fail
    /// closed, security review 2026-11-10, PAM-02 / GitHub #559 rule applied to this latch too).
    /// Re-evaluated on every call; no cache, so a TOCTOU swap of an entry is observed on the
    /// next call.
    #[must_use]
    pub fn is_engaged(&self) -> bool {
        self.state_dir
            .iter()
            .chain(std::iter::once(&self.dir))
            .any(
                |dir| match std::fs::symlink_metadata(dir.join(LOST_MODE_FLAG)) {
                    Ok(_) => true,
                    Err(err) => err.kind() != ErrorKind::NotFound,
                },
            )
    }

    /// `true` when the runtime-directory latch probes engaged (same fail-closed rule).
    fn runtime_latch_engaged(&self) -> bool {
        Self::new(self.dir.clone()).is_engaged()
    }

    /// Upgrade path (GitHub #908): with a state directory and a runtime latch that probes
    /// engaged (a latch armed under `/run` before the upgrade), arms the persistent latch and
    /// returns its outcome; otherwise `Ok(None)`. The runtime latch is never removed here; it
    /// keeps counting until root clears it or the boot clears `/run`.
    ///
    /// # Errors
    /// [`PresenceError::Io`] when the persistent latch cannot be created.
    pub fn adopt_runtime_latch(&self) -> Result<Option<LostModeArm>, PresenceError> {
        match self.state_dir.as_deref() {
            Some(state_dir) if self.runtime_latch_engaged() => {
                Self::create_latch(state_dir).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Creates the latch file with [`LOST_MODE_FLAG_MODE`] in [`LostMode::latch_dir`].
    /// Idempotent: an existing latch is [`LostModeArm::AlreadyArmed`] and is not rewritten.
    /// When the persistent latch cannot be created (a missing or refused state directory), the
    /// runtime latch is created instead ([`LostModeArm::ArmedUntilReboot`], GitHub #908): arming
    /// never fails where it worked before the persistent location existed.
    ///
    /// # Errors
    /// [`PresenceError::Io`] when no latch can be created in any location (the error of the
    /// first location).
    pub fn arm(&self) -> Result<LostModeArm, PresenceError> {
        match Self::create_latch(self.latch_dir()) {
            Err(err) if self.state_dir.is_some() => match Self::create_latch(&self.dir) {
                Ok(LostModeArm::Armed) => Ok(LostModeArm::ArmedUntilReboot),
                Ok(outcome) => Ok(outcome),
                Err(_) => Err(err),
            },
            outcome => outcome,
        }
    }

    /// The one write of the latch: a create-new of `<dir>/lost-mode`.
    fn create_latch(dir: &Path) -> Result<LostModeArm, PresenceError> {
        use std::fs::OpenOptions;
        use std::os::unix::fs::OpenOptionsExt;

        let path = dir.join(LOST_MODE_FLAG);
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

/// Pure edge of the lock on arming (GitHub #908, owner decision 2 of 2026-12-23): only a
/// transition from not armed to armed that the running daemon observes asks for a lock, with at
/// most [`LOST_MODE_LOCK_ATTEMPTS`] attempts when the lock call fails. A latch already armed at
/// the daemon's start never asks, and an armed latch never asks again after a success or the
/// last attempt, so the owner can sign in with the password and work. A cleared latch resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LostModeLockEdge {
    engaged: bool,
    attempts_left: u8,
    pending: bool,
}

impl LostModeLockEdge {
    /// The edge of a daemon that found the latch `engaged_at_start`.
    #[must_use]
    pub const fn new(engaged_at_start: bool) -> Self {
        Self {
            engaged: engaged_at_start,
            attempts_left: 0,
            pending: false,
        }
    }

    /// Feeds one probe of the latch; `true` asks for one lock call now.
    pub fn observe(&mut self, engaged: bool) -> bool {
        if !engaged {
            *self = Self::new(false);
            return false;
        }
        if !self.engaged {
            self.engaged = true;
            self.attempts_left = LOST_MODE_LOCK_ATTEMPTS;
            self.pending = true;
        }
        if self.pending && self.attempts_left > 0 {
            self.attempts_left = self.attempts_left.saturating_sub(1);
            return true;
        }
        false
    }

    /// The outcome of the lock call asked by the last [`LostModeLockEdge::observe`].
    pub fn lock_result(&mut self, locked: bool) {
        if locked || self.attempts_left == 0 {
            self.pending = false;
        }
    }
}

/// The lock-screen sign of lost mode (GitHub #908, owner decision 4 of 2026-12-23), from
/// `[lost_mode] lock_screen_sign` and `lock_screen_contact`. Discreet by default: off, the lock
/// screen learns nothing, armed or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LostModeSign {
    enabled: bool,
    contact: String,
}

impl LostModeSign {
    /// The sign as configured (`contact` already validated by the configuration loader).
    #[must_use]
    pub const fn new(enabled: bool, contact: String) -> Self {
        Self { enabled, contact }
    }

    /// What the lock screen shows with the latch `engaged`: `(true, contact)` only when the sign
    /// is on and the latch is armed; otherwise `(false, "")`, so the off answer and the unarmed
    /// answer are the same bytes.
    #[must_use]
    pub fn answer(&self, engaged: bool) -> (bool, &str) {
        if self.enabled && engaged {
            (true, self.contact.as_str())
        } else {
            (false, "")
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
