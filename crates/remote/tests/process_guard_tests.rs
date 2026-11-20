//! Core-dump protection of `soos-remote` (GitHub #593, review finding RCAMB-02; spec
//! `AI/architect_spec_unit_hardening.md` §2.3, matrix UHD6).
//!
//! The companion holds raw camera frames during a live view; a crash must not hand them to
//! systemd-coredump. `disable_core_dumps` lowers `RLIMIT_CORE` to zero (soft and hard) and
//! clears the dumpable flag.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Test suite assertions"
)]

use nix::sys::resource::{getrlimit, Resource};
use soos_remote::process_guard::{disable_core_dumps, CoreDumpProtection};

#[test]
fn test_uhd6_disable_core_dumps_zeroes_rlimit_core_and_clears_dumpable() {
    let outcome: CoreDumpProtection = disable_core_dumps();
    assert!(outcome.core_limit_zero);
    assert!(outcome.non_dumpable);
    assert!(outcome.is_complete());
    assert_eq!(getrlimit(Resource::RLIMIT_CORE).unwrap(), (0, 0));
    assert!(!nix::sys::prctl::get_dumpable().unwrap());
    assert!(disable_core_dumps().is_complete(), "idempotent");
}

#[test]
fn test_uhd6_protection_is_incomplete_when_one_layer_failed() {
    assert!(!CoreDumpProtection {
        core_limit_zero: false,
        non_dumpable: true
    }
    .is_complete());
    assert!(!CoreDumpProtection {
        core_limit_zero: true,
        non_dumpable: false
    }
    .is_complete());
}
