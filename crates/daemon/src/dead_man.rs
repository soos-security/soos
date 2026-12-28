//! Opt-in dead-man rule for lost mode (security review 2026-11-10, PPHY-02 / GitHub #570,
//! remediation batch 9 / GitHub #486; ADR 2026-12-11 "Opt-In Dead-Man Rule Arms Lost Mode").
//!
//! With `[lost_mode] auto_arm_after_hours = N` (off by default), the daemon arms the
//! [`LostMode`] latch by itself once `N` hours have passed on `CLOCK_BOOTTIME` (suspend
//! included) without a successful owner authentication: a face `Allow`, a presence unlock, or
//! a non-face credential success reported by a **root** PAM peer (`PasswordSucceeded`, the
//! same trust rule as the face back-off reset of GitHub #507) for an account with an enrolled
//! face (GitHub #925). A thief holding a locked
//! machine produces none of these without already having won, so the clock cannot be reset
//! from the lock screen; lid-closed or offline time counts, because the boot clock keeps
//! running through a suspend.
//!
//! Arming only ever adds a restriction: the armed latch stops face `Auth` and presence unlock
//! exactly like a latch armed by `soos-admin lost-mode arm` or the companion, and only root
//! (`sudo soos-admin lost-mode clear`) clears it: since GitHub #908 the latch is persistent and
//! survives a reboot. A later success never disarms it; a clear by root restarts the countdown.
//!
//! The rule is evaluated at every face `Auth` (dispatcher step 6e), at both kill-switch checks
//! of every presence tick, at every remote unlock permit, and every second by the lock on arming
//! (`crate::lost_mode_guard`, GitHub #908), so an expiry arms and locks within a second even with
//! presence off. The last success is kept in memory and mirrored to `<runtime dir>/dead-man-stamp`
//! (decimal boot-clock nanoseconds), so a daemon restart does not restart the countdown; the
//! runtime directory is cleared by a reboot, which also resets the boot clock.
//!
//! Fail closed: a stamp that is not a regular file, is unreadable, oversized or malformed
//! counts as "no success since boot" (boot-clock zero). A stamp from the future is clamped to
//! the current time. A clock failure never arms the latch (it never disarms one either); the
//! face paths fail closed on the same clock elsewhere.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tracing::{debug, info, warn};

use crate::error::DaemonError;
use crate::lost_mode::{LostMode, LostModeArm};

/// Name of the stamp file inside the runtime directory.
pub const DEAD_MAN_STAMP: &str = "dead-man-stamp";

/// Mode of the stamp file: readable by `root:soos`, written by root only.
pub const DEAD_MAN_STAMP_MODE: u32 = 0o640;

/// Largest stamp file read (a `u64` in decimal plus a newline fits in 21 bytes).
pub const MAX_DEAD_MAN_STAMP_BYTES: u64 = 32;

/// Smallest accepted `[lost_mode] auto_arm_after_hours` other than `0` (off).
pub const MIN_AUTO_ARM_AFTER_HOURS: u32 = 1;

/// Largest accepted `[lost_mode] auto_arm_after_hours` (one year).
pub const MAX_AUTO_ARM_AFTER_HOURS: u32 = 8760;

/// Boot-clock source of the rule (production: [`crate::pipeline::current_boot_nanos`]).
pub type BootClock = Arc<dyn Fn() -> Result<u64, DaemonError> + Send + Sync>;

/// `true` when more than `window_ns` have elapsed between `last_ns` and `now_ns`. Exactly
/// `window_ns` is not yet expired; a `now_ns` before `last_ns` is not expired.
#[must_use]
pub const fn dead_man_expired(last_ns: u64, now_ns: u64, window_ns: u64) -> bool {
    now_ns.saturating_sub(last_ns) > window_ns
}

/// The dead-man rule over one lost-mode latch.
pub struct DeadManRule {
    latch: LostMode,
    window_ns: u64,
    last_success_ns: Mutex<u64>,
    clock: BootClock,
    /// Whether the last evaluation found the latch armed (GitHub #908): a latch seen armed and
    /// then found cleared was cleared by root, which counts as an owner success, so the eager
    /// evaluation never re-arms right after `sudo soos-admin lost-mode clear`.
    seen_engaged: AtomicBool,
    /// One warning per failure streak of the arming write (the rule is now evaluated every
    /// second by the lock on arming).
    arm_failure_logged: AtomicBool,
    /// Serialises [`DeadManRule::enforce`] (held only across probes and one create, bounded).
    enforce_serial: Mutex<()>,
}

impl fmt::Debug for DeadManRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeadManRule")
            .field("latch", &self.latch)
            .field("window_ns", &self.window_ns)
            .finish_non_exhaustive()
    }
}

/// Outcome of reading the stamp at start-up.
enum StampRead {
    Missing,
    Value(u64),
    Invalid,
}

impl DeadManRule {
    /// Opens the rule over `latch` with the production boot clock.
    #[must_use]
    pub fn open(latch: LostMode, window: Duration) -> Self {
        Self::open_with_clock(latch, window, Arc::new(crate::pipeline::current_boot_nanos))
    }

    /// Opens the rule over `latch` with an injected boot clock (test hook).
    ///
    /// The countdown resumes from `<latch dir>/dead-man-stamp`: a missing stamp (first start
    /// since boot) starts it now and writes the stamp; an invalid one counts as boot-clock
    /// zero (fail closed); a future one is clamped to now. A clock failure at open starts the
    /// countdown at zero (fail closed).
    #[must_use]
    pub fn open_with_clock(latch: LostMode, window: Duration, clock: BootClock) -> Self {
        let window_ns = u64::try_from(window.as_nanos()).unwrap_or(u64::MAX);
        let now = clock().ok();
        let stamp_path = latch.dir().join(DEAD_MAN_STAMP);
        let last = match (read_stamp(&stamp_path), now) {
            (StampRead::Value(value), Some(now)) => value.min(now),
            (StampRead::Value(_) | StampRead::Missing, None) | (StampRead::Invalid, _) => {
                warn!(
                    "Dead-man stamp unusable or clock unavailable; counting from boot (fail closed)"
                );
                0
            }
            (StampRead::Missing, Some(now)) => {
                write_stamp_logged(&stamp_path, now);
                now
            }
        };
        let seen_engaged = AtomicBool::new(latch.is_engaged());
        Self {
            latch,
            window_ns,
            last_success_ns: Mutex::new(last),
            clock,
            seen_engaged,
            arm_failure_logged: AtomicBool::new(false),
            enforce_serial: Mutex::new(()),
        }
    }

    /// The latch this rule arms.
    #[must_use]
    pub const fn latch(&self) -> &LostMode {
        &self.latch
    }

    /// The configured window in nanoseconds.
    #[must_use]
    pub const fn window_ns(&self) -> u64 {
        self.window_ns
    }

    /// Boot-clock time of the last recorded success.
    #[must_use]
    pub fn last_success_ns(&self) -> u64 {
        *self
            .last_success_ns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records a successful owner authentication now: restarts the countdown and mirrors it
    /// to the stamp file. Never disarms an armed latch. A clock failure records nothing.
    pub fn record_success(&self) {
        let Ok(now) = (self.clock)() else {
            debug!("Dead-man rule: clock unavailable, success not recorded");
            return;
        };
        let mut guard = self
            .last_success_ns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now <= *guard {
            return;
        }
        *guard = now;
        drop(guard);
        write_stamp_logged(&self.latch.dir().join(DEAD_MAN_STAMP), now);
    }

    /// Evaluates the rule now: arms the latch when the window has expired, then returns
    /// whether the latch is engaged. A clock failure arms nothing and returns the latch state.
    ///
    /// GitHub #908: a latch this rule saw armed and now finds cleared was cleared by root
    /// (`sudo soos-admin lost-mode clear`); that owner action restarts the countdown first, so
    /// the clear sticks instead of being undone by the next evaluation.
    #[must_use]
    pub fn enforce(&self) -> bool {
        // One evaluation at a time (GitHub #908): a clear observed by one caller and an expiry
        // seen by a concurrent one can never interleave into a re-arm with a stale success.
        let _serial = self
            .enforce_serial
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let engaged = self.latch.is_engaged();
        if self.seen_engaged.swap(engaged, Ordering::SeqCst) && !engaged {
            info!("Lost mode was cleared: the dead-man countdown restarts now");
            self.record_success();
        }
        if let Ok(now) = (self.clock)() {
            let last = self.last_success_ns();
            if dead_man_expired(last, now, self.window_ns) {
                match self.latch.arm() {
                    Ok(LostModeArm::Armed) => {
                        self.arm_failure_logged.store(false, Ordering::SeqCst);
                        self.seen_engaged.store(true, Ordering::SeqCst);
                        warn!(
                            window_hours = self.window_ns / 3_600_000_000_000,
                            "Lost mode armed by the dead-man rule: no successful owner \
                             authentication within the configured window"
                        );
                    }
                    Ok(LostModeArm::ArmedUntilReboot) => {
                        self.arm_failure_logged.store(false, Ordering::SeqCst);
                        self.seen_engaged.store(true, Ordering::SeqCst);
                        warn!(
                            window_hours = self.window_ns / 3_600_000_000_000,
                            "Lost mode armed by the dead-man rule in the runtime directory only \
                             (the persistent latch could not be written): a reboot clears it"
                        );
                    }
                    Ok(LostModeArm::AlreadyArmed) => {
                        self.seen_engaged.store(true, Ordering::SeqCst);
                    }
                    Err(err) => {
                        if !self.arm_failure_logged.swap(true, Ordering::SeqCst) {
                            warn!(error = %err, "Dead-man rule could not arm lost mode");
                        }
                        // Fail closed for this decision even when the latch file cannot be
                        // written: the window has expired.
                        return true;
                    }
                }
            }
        }
        self.latch.is_engaged()
    }
}

fn read_stamp(path: &Path) -> StampRead {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() && meta.len() <= MAX_DEAD_MAN_STAMP_BYTES => {}
        Ok(_) => return StampRead::Invalid,
        Err(err) if err.kind() == ErrorKind::NotFound => return StampRead::Missing,
        Err(_) => return StampRead::Invalid,
    }
    let Ok(file) = std::fs::File::open(path) else {
        return StampRead::Invalid;
    };
    let mut text = String::new();
    if file
        .take(MAX_DEAD_MAN_STAMP_BYTES)
        .read_to_string(&mut text)
        .is_err()
    {
        return StampRead::Invalid;
    }
    text.trim_end_matches('\n')
        .parse::<u64>()
        .map_or(StampRead::Invalid, StampRead::Value)
}

fn write_stamp_logged(path: &Path, value: u64) {
    if let Err(err) = write_stamp(path, value) {
        warn!(error = %err, "Dead-man stamp could not be written; the in-memory countdown still applies");
    }
}

/// Writes the stamp atomically: a fresh temporary file (`create_new`, mode `0640`), then a
/// rename over the stamp.
fn write_stamp(path: &Path, value: u64) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let tmp: PathBuf = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(DEAD_MAN_STAMP_MODE)
        .open(&tmp)?;
    file.write_all(format!("{value}\n").as_bytes())?;
    drop(file);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Unit tests of the dead-man rule use direct assertions"
)]
mod tests {
    use super::*;

    #[test]
    fn expired_is_strictly_greater_than_the_window() {
        assert!(!dead_man_expired(0, 10, 10));
        assert!(dead_man_expired(0, 11, 10));
        assert!(!dead_man_expired(20, 10, 5));
    }

    proptest::proptest! {
        #[test]
        fn prop_expired_matches_saturating_difference(last: u64, now: u64, window: u64) {
            proptest::prop_assert_eq!(
                dead_man_expired(last, now, window),
                now.saturating_sub(last) > window
            );
        }
    }
}
