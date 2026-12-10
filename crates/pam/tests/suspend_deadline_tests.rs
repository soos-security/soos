//! GitHub #561 (review finding PAM-04): the PAM budget and the response freshness use
//! clocks that stop during suspend, so an `Allow` written just before the lid closed could be
//! honoured hours later on resume. The exchange also measures `CLOCK_BOOTTIME`, which keeps
//! counting during suspend, and refuses a verdict once more boot time than the budget passed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

use pam_soos::ipc::{ExchangeDeadline, IpcError};

const START_BOOT_NS: u64 = 5_000_000_000;

#[test]
fn test_561_boot_time_within_the_budget_is_accepted() {
    let deadline = ExchangeDeadline::start_with_boottime(1000, START_BOOT_NS);
    assert!(deadline.verify_not_suspended_at(START_BOOT_NS).is_ok());
    assert!(deadline
        .verify_not_suspended_at(START_BOOT_NS + 5_000_000)
        .is_ok());
    assert!(deadline
        .verify_not_suspended_at(START_BOOT_NS + 1_000_000_000)
        .is_ok());
}

#[test]
fn test_561_a_suspend_longer_than_the_budget_refuses_the_verdict() {
    let deadline = ExchangeDeadline::start_with_boottime(1000, START_BOOT_NS);
    for now in [
        START_BOOT_NS + 1_000_000_001,
        START_BOOT_NS + 10_000_000_000,
        u64::MAX,
    ] {
        assert!(
            matches!(
                deadline.verify_not_suspended_at(now),
                Err(IpcError::Timeout)
            ),
            "{now}"
        );
    }
}

#[test]
fn test_561_unreadable_or_backwards_boot_clock_fails_closed() {
    let deadline = ExchangeDeadline::start_with_boottime(1000, START_BOOT_NS);
    for now in [0, START_BOOT_NS - 1] {
        assert!(
            matches!(
                deadline.verify_not_suspended_at(now),
                Err(IpcError::Timeout)
            ),
            "{now}"
        );
    }
    let unread = ExchangeDeadline::start_with_boottime(1000, 0);
    assert!(matches!(
        unread.verify_not_suspended_at(START_BOOT_NS),
        Err(IpcError::Timeout)
    ));
}

#[test]
fn test_561_the_exchange_checks_boot_time_before_honouring_a_verdict() {
    let source = include_str!("../src/ipc.rs");
    let check = source
        .find("deadline.verify_not_suspended_at(boottime_nanos())?")
        .expect("the exchange verifies the boot clock");
    let freshness = source
        .find("resp.check_freshness(")
        .expect("freshness check");
    let verdict = source
        .find("Ok((resp.verdict, resp.reason_class))")
        .expect("verdict return");
    assert!(check < freshness && freshness < verdict);
    assert!(source.contains("libc::CLOCK_BOOTTIME"));
}
