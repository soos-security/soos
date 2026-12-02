//! Process-level memory hardening of `soos-remote` (GitHub #593, review finding RCAMB-02).
//!
//! During a live camera view the companion holds raw frames from the daemon and the JPEG
//! encoder's working buffers, which are freed without zeroization (documented residual of
//! `camera_jpeg`). A crash must not hand that memory to systemd-coredump: [`disable_core_dumps`]
//! lowers the soft and hard `RLIMIT_CORE` to zero (the user unit sets `LimitCORE=0` too, this
//! also covers a run outside the unit) and clears the dumpable flag. Swap is kept away by the
//! unit's `MemorySwapMax=0`. Safe `nix` calls only (`#![forbid(unsafe_code)]`).

/// Outcome of [`disable_core_dumps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreDumpProtection {
    /// `setrlimit(RLIMIT_CORE, 0, 0)` succeeded: no core file is written.
    pub core_limit_zero: bool,
    /// `prctl(PR_SET_DUMPABLE, 0)` succeeded (ptrace hardening; on hosts with
    /// `fs.suid_dumpable=2` only the zero `RLIMIT_CORE` stops the dump).
    pub non_dumpable: bool,
}

impl CoreDumpProtection {
    /// `true` when both layers are in effect.
    pub fn is_complete(&self) -> bool {
        self.core_limit_zero && self.non_dumpable
    }
}

/// Lowers `RLIMIT_CORE` to zero and clears the dumpable flag; never fails the start, the
/// caller logs an incomplete outcome.
pub fn disable_core_dumps() -> CoreDumpProtection {
    let core_limit_zero =
        nix::sys::resource::setrlimit(nix::sys::resource::Resource::RLIMIT_CORE, 0, 0).is_ok();
    let non_dumpable = nix::sys::prctl::set_dumpable(false).is_ok();
    CoreDumpProtection {
        core_limit_zero,
        non_dumpable,
    }
}
