//! Process-level core-dump protection of `soos-gui` (GitHub #552, review finding GUI-07).
//!
//! The worker keeps camera pixels in `Zeroizing` buffers, but every rendered frame and every
//! 112x112 aligned crop is also copied by `egui::ColorImage::from_rgb` into an ordinary
//! `Vec<Color32>` and uploaded as a GPU texture. Those copies cannot be wiped, so a crash must
//! not hand the GUI's memory to systemd-coredump: [`disable_core_dumps`] lowers the soft and hard
//! `RLIMIT_CORE` to zero and clears the dumpable flag. `main` calls it before anything else.
//! Safe `nix` calls only (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

/// Outcome of [`disable_core_dumps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreDumpProtection {
    /// `setrlimit(RLIMIT_CORE, 0, 0)` succeeded: no core file is written.
    pub core_limit_zero: bool,
    /// `prctl(PR_SET_DUMPABLE, 0)` succeeded (also blocks same-user ptrace under Yama scope 1;
    /// on hosts with `fs.suid_dumpable=2` only the zero `RLIMIT_CORE` stops the dump).
    pub non_dumpable: bool,
}

impl CoreDumpProtection {
    /// `true` when both layers are in effect.
    pub fn is_complete(&self) -> bool {
        self.core_limit_zero && self.non_dumpable
    }
}

/// Lowers `RLIMIT_CORE` to zero (soft and hard, inherited by every helper the GUI spawns) and
/// clears the dumpable flag. Never fails the start; the caller logs an incomplete outcome.
pub fn disable_core_dumps() -> CoreDumpProtection {
    let core_limit_zero =
        nix::sys::resource::setrlimit(nix::sys::resource::Resource::RLIMIT_CORE, 0, 0).is_ok();
    let non_dumpable = nix::sys::prctl::set_dumpable(false).is_ok();
    CoreDumpProtection {
        core_limit_zero,
        non_dumpable,
    }
}
