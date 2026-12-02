//! Best-effort page locking of the root CLIs (GitHub #494, finding #572 PPHY-04).
//!
//! `soos-enroll` and `soos-gui` (system store, root) hold the master key, decrypted templates
//! and camera frames. They lock their address space like `soos-daemon` does, through the safe
//! `nix` wrapper of `mlockall(2)`, so this crate needs no raw system call. Locking
//! keeps these pages out of swap; it does **not** keep them out of a hibernation image, which
//! needs encrypted swap/resume or no hibernation (`Docs/MEMORY_PROTECTION_AND_SWAP.md`).

use nix::sys::mman::MlockAllFlags;

/// Fixed warning printed (CLI) or logged (GUI) when the kernel refuses `mlockall`.
pub const MEMORY_LOCK_REFUSED_WARNING: &str =
    "[WARN] Memory locking (mlockall) was refused; key material may reach swap. Use encrypted swap.";

/// Locks the current and future pages of the process (`MCL_CURRENT | MCL_FUTURE`).
///
/// Returns `true` when the kernel accepted the lock, `false` otherwise (missing
/// `CAP_IPC_LOCK` with a small `RLIMIT_MEMLOCK`, or no memory). A refusal never stops the
/// caller; it prints or logs [`MEMORY_LOCK_REFUSED_WARNING`].
pub fn lock_process_memory_best_effort() -> bool {
    nix::sys::mman::mlockall(MlockAllFlags::MCL_CURRENT | MlockAllFlags::MCL_FUTURE).is_ok()
}
