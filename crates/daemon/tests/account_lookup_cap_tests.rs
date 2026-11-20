//! GitHub #499 (BSTO-01), review follow-up: a hung account lookup keeps its blocking-pool
//! thread after the timeout. The number of lookups in flight is capped; when the cap is
//! reached the check fails closed without starting another lookup.
//!
//! This file is its own test binary so that the process-wide cap is not shared with other
//! tests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use soos_biometric_store::AccountBinding;
use soos_daemon::account_binding::{
    check_template_account, ACCOUNT_LOOKUP_TIMEOUT_MS, MAX_ACCOUNT_LOOKUPS_IN_FLIGHT,
};

const HANG_MS: u64 = ACCOUNT_LOOKUP_TIMEOUT_MS * 4;

static FAST_LOOKUPS: AtomicUsize = AtomicUsize::new(0);

fn lookup_hung(_uid: u32) -> Result<Option<String>, String> {
    std::thread::sleep(Duration::from_millis(HANG_MS));
    Ok(Some("alice".to_string()))
}

fn lookup_fast(_uid: u32) -> Result<Option<String>, String> {
    FAST_LOOKUPS.fetch_add(1, Ordering::SeqCst);
    Ok(Some("alice".to_string()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_bsto01_hung_lookups_are_capped_and_fail_closed() {
    let hung: Vec<_> = (0..MAX_ACCOUNT_LOOKUPS_IN_FLIGHT)
        .map(|_| tokio::spawn(check_template_account(Some("alice"), 1000, lookup_hung)))
        .collect();
    for task in hung {
        assert_eq!(
            task.await.unwrap(),
            AccountBinding::NoAccount,
            "a lookup slower than the timeout fails closed"
        );
    }

    // The hung lookups still hold every slot: no new lookup starts.
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_fast).await,
        AccountBinding::NoAccount,
        "the cap is reached: fail closed"
    );
    assert_eq!(
        FAST_LOOKUPS.load(Ordering::SeqCst),
        0,
        "no lookup is started past the cap"
    );
    assert_eq!(
        check_template_account(None, 1000, lookup_fast).await,
        AccountBinding::Unbound,
        "an unbound template needs no lookup and is not affected by the cap"
    );

    // Once the hung lookups return, their slots are released.
    tokio::time::sleep(Duration::from_millis(HANG_MS + ACCOUNT_LOOKUP_TIMEOUT_MS)).await;
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_fast).await,
        AccountBinding::Bound
    );
    assert_eq!(FAST_LOOKUPS.load(Ordering::SeqCst), 1);
}
