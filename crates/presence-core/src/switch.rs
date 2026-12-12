//! Presence kill switch (GitHub #323, D9).
//!
//! `<dir>/disabled` (the existing global PAM flag) or `<dir>/presence.disable` stops presence
//! at the next tick and again right before any `UnlockSession`; `gdm.disable` and the other
//! per-service PAM flags do not.
//!
//! Moved verbatim from `crates/daemon/src/presence/switch.rs` (GitHub #671, follow-up of PR 10
//! of the split); `soos-daemon` re-exports it as `soos_daemon::presence::switch`.

use std::io::ErrorKind;
use std::path::PathBuf;

use crate::lost_mode::LostMode;
use crate::{GLOBAL_DISABLE_FLAG, PRESENCE_DISABLE_FLAG};

/// Kill-switch flag files of one directory.
#[derive(Debug, Clone)]
pub struct PresenceSwitch {
    dir: PathBuf,
    /// Runtime flag directory of the lost-mode latch (security review 2026-11-10, PPHY-02 /
    /// GitHub #570). `None` disables the lost-mode clause of [`PresenceSwitch::is_engaged`],
    /// which is what every pre-existing test harness wants: a switch built with [`new`] reads
    /// nothing outside `dir`.
    runtime_dir: Option<PathBuf>,
}

impl PresenceSwitch {
    /// Watches the flag files of `dir` (production: `DEFAULT_KILL_SWITCH_DIR`).
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            runtime_dir: None,
        }
    }

    /// Also stops presence when the lost-mode latch under `dir` is armed (production: the
    /// daemon's socket runtime directory, `/run/soos`).
    #[must_use]
    pub fn with_runtime_dir(mut self, dir: PathBuf) -> Self {
        self.runtime_dir = Some(dir);
        self
    }

    /// `true` when `<dir>/disabled` or `<dir>/presence.disable` exists as any entry (a
    /// dangling symlink counts), on any stat error other than `NotFound` (fail closed), or
    /// when the lost-mode latch of [`PresenceSwitch::with_runtime_dir`] is armed.
    /// Re-evaluated on every call.
    #[must_use]
    pub fn is_engaged(&self) -> bool {
        [GLOBAL_DISABLE_FLAG, PRESENCE_DISABLE_FLAG]
            .iter()
            .any(
                |flag| match std::fs::symlink_metadata(self.dir.join(flag)) {
                    Ok(_) => true,
                    Err(err) => err.kind() != ErrorKind::NotFound,
                },
            )
            || self
                .runtime_dir
                .as_ref()
                .is_some_and(|dir| LostMode::new(dir.clone()).is_engaged())
    }
}
