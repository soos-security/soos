//! Swap protection subsystem and kernel memory page locking.
//!
//! Provides primitives to lock sensitive process memory pages and cryptographic/biometric
//! buffers into RAM via `mlock(2)` / `mlockall(2)`, preventing plaintext key material
//! or biometric vectors from being paged to unencrypted swap space on disk.
//!
//! Production wiring (GitHub #201, ADR 2026-09-30 "Swap Protection Is `mlockall` Only"):
//! `soos-daemon` calls [`enable_swap_protection`] once at startup. `mlockall` is the only
//! page-locking layer in use; [`LockedBuffer`] and [`mlock_slice`] are tested primitives that
//! are **not wired** around any production buffer. A refused `mlockall` is logged at `warn`
//! level and recorded in [`HealthState::memory_locked`].
//!
//! Core dumps (GitHub #520): `soos-daemon` also calls [`disable_core_dumps`] once at startup,
//! before [`enable_swap_protection`], so a native crash never writes locked memory to disk.

use std::ops::{Deref, DerefMut};
use tracing::{info, warn};
use zeroize::Zeroize;

use crate::health::HealthState;

/// Outcome of [`disable_core_dumps`] (GitHub #520, review finding DRUN-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreDumpProtection {
    /// `setrlimit(RLIMIT_CORE, 0, 0)` succeeded: the kernel and systemd-coredump write no core.
    pub core_limit_zero: bool,
    /// `prctl(PR_SET_DUMPABLE, 0)` succeeded (ptrace hardening; not a core-dump control on
    /// hosts with `fs.suid_dumpable=2`, where only the zero `RLIMIT_CORE` stops the dump).
    pub non_dumpable: bool,
}

impl CoreDumpProtection {
    /// `true` when both layers are in effect.
    pub fn is_complete(&self) -> bool {
        self.core_limit_zero && self.non_dumpable
    }
}

/// Stops the daemon from ever writing a core dump (GitHub #520, review finding DRUN-02).
///
/// `mlockall` keeps keys, templates and frames out of swap, not out of a core dump: systemd
/// hands services `RLIMIT_CORE=infinity`, and a native crash (ONNX Runtime, V4L2, an abort)
/// would store the whole locked address space under `/var/lib/systemd/coredump`. This lowers
/// the soft and hard `RLIMIT_CORE` to zero (also covering a manual run outside the unit, whose
/// `LimitCORE=0` does the same) and clears the dumpable flag. A refusal never stops the
/// daemon (defense in depth, like [`enable_swap_protection`]); it is logged at `warn` level.
pub fn disable_core_dumps() -> CoreDumpProtection {
    let core_limit_zero =
        nix::sys::resource::setrlimit(nix::sys::resource::Resource::RLIMIT_CORE, 0, 0).is_ok();
    let non_dumpable = nix::sys::prctl::set_dumpable(false).is_ok();
    let outcome = CoreDumpProtection {
        core_limit_zero,
        non_dumpable,
    };
    if outcome.is_complete() {
        info!("Core dump protection active: RLIMIT_CORE is 0 and the process is not dumpable");
    } else {
        warn!(
            core_limit_zero,
            non_dumpable,
            "Core dump protection incomplete: a crash may write key material and camera frames to disk"
        );
    }
    outcome
}

/// Locks the daemon address space with `mlockall` and records the outcome (GitHub #201).
///
/// Returns the `mlockall` result. See [`record_swap_protection`] for logging and health.
pub fn enable_swap_protection(health: &HealthState) -> bool {
    let locked = mlock_process_address_space();
    record_swap_protection(locked, health);
    locked
}

/// Records the swap-protection outcome in `health` and logs it.
///
/// Success is logged at `info`; a refusal at `warn`, because keys, templates and frames are
/// then swappable and no other page-locking layer compensates for it.
pub fn record_swap_protection(locked: bool, health: &HealthState) {
    health.set_memory_locked(locked);
    if locked {
        info!("Swap protection active: process memory pages locked into RAM via mlockall");
    } else {
        warn!(
            "Swap protection disabled: mlockall refused (requires CAP_IPC_LOCK and a sufficient RLIMIT_MEMLOCK); \
             key material and biometric buffers may be written to swap"
        );
    }
}

/// Attempts to lock the virtual memory pages backing the specified byte slice into RAM.
///
/// Returns `true` if `mlock` succeeded, or `false` if the process lacks `CAP_IPC_LOCK`
/// or exceeded resource limits (e.g. running in an unprivileged test container).
pub fn mlock_slice(slice: &[u8]) -> bool {
    if slice.is_empty() {
        return true;
    }
    // SAFETY:
    // `slice.as_ptr()` is a valid, readable pointer to `slice.len()` bytes allocated in the
    // current process's address space. `libc::mlock` does not mutate the buffer contents or
    // access beyond the page range containing `[ptr, ptr + len)`.
    let res = unsafe { libc::mlock(slice.as_ptr().cast(), slice.len()) };
    res == 0
}

/// Unlocks virtual memory pages previously pinned into RAM via `mlock`.
pub fn munlock_slice(slice: &[u8]) {
    if slice.is_empty() {
        return;
    }
    // SAFETY:
    // `slice.as_ptr()` points to `slice.len()` bytes allocated in the process's address space.
    // `libc::munlock` simply instructs the kernel to unpin the pages.
    unsafe {
        libc::munlock(slice.as_ptr().cast(), slice.len());
    }
}

/// Attempts to lock the calling process's entire address space into RAM via `mlockall`.
///
/// Uses `MCL_CURRENT | MCL_FUTURE` to ensure both current allocations and any future
/// heap/stack allocations made during authentication remain in physical RAM.
/// Returns `true` if granted (typically requires root / `CAP_IPC_LOCK`), or `false` if unprivileged.
pub fn mlock_process_address_space() -> bool {
    let flags = libc::MCL_CURRENT | libc::MCL_FUTURE;
    // SAFETY:
    // `libc::mlockall` is a standard POSIX system call operating on the calling process.
    // Flags `MCL_CURRENT | MCL_FUTURE` are valid kernel flags.
    let res = unsafe { libc::mlockall(flags) };
    res == 0
}

/// Unlocks all process virtual memory pages previously locked via `mlockall`.
pub fn munlock_process_address_space() {
    // SAFETY:
    // `libc::munlockall` is a standard POSIX system call unpinning pages for the calling process.
    unsafe {
        libc::munlockall();
    }
}

/// RAII memory-locked container that pins buffer pages into RAM and zeroizes on drop.
pub struct LockedBuffer<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> {
    inner: T,
    is_locked: bool,
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> LockedBuffer<T> {
    /// Creates a new `LockedBuffer`, attempting to lock backing pages into physical RAM.
    pub fn new(mut inner: T) -> Self {
        let is_locked = mlock_slice(inner.as_mut());
        Self { inner, is_locked }
    }

    /// Returns `true` if the underlying pages were successfully locked by the kernel.
    pub fn is_locked(&self) -> bool {
        self.is_locked
    }

    /// Borrows the inner data as an immutable slice.
    pub fn as_slice(&self) -> &[u8] {
        self.inner.as_ref()
    }

    /// Borrows the inner data as a mutable slice.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.inner.as_mut()
    }
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> AsRef<[u8]> for LockedBuffer<T> {
    fn as_ref(&self) -> &[u8] {
        self.inner.as_ref()
    }
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> AsMut<[u8]> for LockedBuffer<T> {
    fn as_mut(&mut self) -> &mut [u8] {
        self.inner.as_mut()
    }
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> Deref for LockedBuffer<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> DerefMut for LockedBuffer<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl<T: AsRef<[u8]> + AsMut<[u8]> + Zeroize> Drop for LockedBuffer<T> {
    fn drop(&mut self) {
        if self.is_locked {
            munlock_slice(self.inner.as_ref());
        }
        self.inner.zeroize();
    }
}
