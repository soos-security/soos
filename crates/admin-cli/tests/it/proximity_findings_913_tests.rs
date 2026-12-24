//! GitHub #913 (first real-hardware run of the tap unlock), PC findings of `soos-admin`:
//!
//! - finding 3 (matrix THF1): `proximity pair` forwards the fixed advice of each class of a
//!   failed bond, and only for those;
//! - finding 5 (matrix THF3): `proximity status` run by a user on the root-only store reports
//!   "unknown, run as root", never `INVALID`; a store the daemon would refuse stays `INVALID`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use soos_admin_cli::proximity::{store_dir_verdict, PairingStatus, ReadFailure};
use soos_admin_cli::proximity_pair::PairError;
use soos_bluez_pairing::PairingError;

const BOND_CLASSES: [PairingError; 5] = [
    PairingError::BondAuthenticationFailed,
    PairingError::BondConnectionFailed,
    PairingError::BondNotReady,
    PairingError::BondInProgress,
    PairingError::BondFailed,
];

#[test]
fn test_thf1_pair_error_forwards_the_bond_advice() {
    for class in BOND_CLASSES {
        let error = PairError::Bluez(class);
        assert!(class.advice().is_some(), "{class:?}");
        assert_eq!(error.advice(), class.advice(), "{class:?}");
        assert_eq!(error.to_string(), format!("Bluetooth: {class}"));
    }
}

#[test]
fn test_thf1_other_pair_errors_carry_no_advice() {
    for error in [
        PairError::AlreadyPaired,
        PairError::StoreRefused,
        PairError::Bluez(PairingError::Timeout),
        PairError::Bluez(PairingError::Rejected),
        PairError::Bluez(PairingError::NoPhoneFound),
        PairError::NoNumericComparison,
        PairError::NotIdentityAddress,
        PairError::InvalidKey,
        PairError::Random,
    ] {
        assert_eq!(error.advice(), None, "{error:?}");
    }
}

const ROOT: u32 = 0;
const USER: u32 = 1000;
const OTHER: u32 = 1001;

#[test]
fn test_thf3_the_root_only_store_is_unknown_for_a_user() {
    assert_eq!(
        store_dir_verdict(ROOT, 0o700, USER),
        Err(ReadFailure::Denied)
    );
    // The file type bits of a `st_mode` do not matter.
    assert_eq!(
        store_dir_verdict(ROOT, 0o040_700, USER),
        Err(ReadFailure::Denied)
    );
}

#[test]
fn test_thf3_a_trusted_store_of_the_caller_is_read() {
    assert_eq!(store_dir_verdict(ROOT, 0o700, ROOT), Ok(()));
    assert_eq!(store_dir_verdict(USER, 0o700, USER), Ok(()));
    assert_eq!(store_dir_verdict(USER, 0o040_700, USER), Ok(()));
}

#[test]
fn test_thf3_a_store_the_daemon_refuses_stays_invalid() {
    for (owner, mode, euid) in [
        // Root-owned but loose: the daemon refuses it, whoever asks.
        (ROOT, 0o755, USER),
        (ROOT, 0o750, USER),
        (ROOT, 0o701, USER),
        (ROOT, 0o1700, USER),
        (ROOT, 0o755, ROOT),
        // Owned by someone else than root or the caller.
        (OTHER, 0o700, USER),
        (OTHER, 0o700, ROOT),
        (USER, 0o700, ROOT),
        // The caller's own store with a loose mode.
        (USER, 0o755, USER),
    ] {
        assert_eq!(
            store_dir_verdict(owner, mode, euid),
            Err(ReadFailure::Untrusted),
            "owner {owner}, mode {mode:o}, euid {euid}"
        );
    }
}

#[test]
fn test_thf3_unknown_says_run_as_root_never_invalid() {
    let label = PairingStatus::Unreadable.label();
    assert!(label.starts_with("unknown"), "{label}");
    assert!(label.contains("run as root"), "{label}");
    assert!(!label.contains("INVALID"), "{label}");
}
