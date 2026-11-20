//! Core-dump protection contract of `soos-daemon` (GitHub #520, review finding DRUN-02).
//!
//! `mlockall` keeps pages out of swap but not out of a core dump. `disable_core_dumps` lowers
//! `RLIMIT_CORE` to zero (soft and hard), which systemd-coredump honours even under
//! `fs.suid_dumpable=2`, and clears the dumpable flag as ptrace hardening.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Test suite assertions"
)]

use nix::sys::resource::{getrlimit, Resource};
use soos_daemon::mlock::{disable_core_dumps, CoreDumpProtection};

#[test]
fn test_disable_core_dumps_zeroes_rlimit_core_and_clears_dumpable() {
    let outcome: CoreDumpProtection = disable_core_dumps();
    assert!(
        outcome.core_limit_zero,
        "setrlimit(RLIMIT_CORE, 0) must succeed"
    );
    assert!(outcome.non_dumpable, "PR_SET_DUMPABLE 0 must succeed");
    assert!(outcome.is_complete());
    assert_eq!(
        getrlimit(Resource::RLIMIT_CORE).unwrap(),
        (0, 0),
        "soft and hard RLIMIT_CORE must both be 0"
    );
    assert!(
        !nix::sys::prctl::get_dumpable().unwrap(),
        "the process must no longer be dumpable"
    );
    // Idempotent: a second call keeps the same result.
    assert!(disable_core_dumps().is_complete());
}

#[test]
fn test_core_dump_protection_is_incomplete_when_one_layer_failed() {
    let partial = CoreDumpProtection {
        core_limit_zero: true,
        non_dumpable: false,
    };
    assert!(!partial.is_complete());
    let none = CoreDumpProtection {
        core_limit_zero: false,
        non_dumpable: true,
    };
    assert!(!none.is_complete());
}
