//! Contractual tests for account-keyed admission and the first-frame deadline of root peers
//! (security review 2026-11-10, DIPCC-01 #514 and PAM-01 #558; matrix rows DAL3 and DAL5).
//!
//! Contract:
//! - Every UID inside an `/etc/subuid` range is the same "subordinate" account for admission:
//!   together they hold at most `SUBORDINATE_BUCKET_CONNECTIONS` connection and never the
//!   auth-reserved permit, so one `soos` member with a subordinate range cannot fill the
//!   unprivileged capacity and keep another account's lock screen out.
//! - `try_acquire(uid)` keeps its previous behaviour (root, or one account per UID).
//! - Root peers and the auth-reserved permit must deliver their first frame within 200 ms;
//!   other peers keep `connection_timeout`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::time::Duration;

use soos_daemon::limits::{
    first_request_timeout, AdmissionClass, ConnectionRejection, PeerAccount, PeerConnectionLimiter,
    PeerLimitsConfig, AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS, ROOT_FIRST_REQUEST_TIMEOUT_MS,
    SUBORDINATE_BUCKET_CONNECTIONS, SUBORDINATE_BUCKET_KEY,
};
use soos_daemon::subordinate_ids::SubordinateIdRanges;

fn ranges() -> SubordinateIdRanges {
    SubordinateIdRanges::parse("mallory:100000:65536\n").expect("ranges")
}

#[test]
fn test_dal3_classification() {
    let r = ranges();
    assert_eq!(PeerAccount::classify(0, &r), PeerAccount::Root);
    assert_eq!(PeerAccount::classify(1000, &r), PeerAccount::Account(1000));
    assert_eq!(PeerAccount::classify(100_005, &r), PeerAccount::Subordinate);
    assert_eq!(
        PeerAccount::classify(u32::MAX, &SubordinateIdRanges::empty()),
        PeerAccount::Subordinate,
        "(uid_t)-1 is never a real account"
    );
    assert_eq!(PeerAccount::Root.quota_key(), 0);
    assert_eq!(PeerAccount::Account(1000).quota_key(), 1000);
    assert_eq!(PeerAccount::Subordinate.quota_key(), SUBORDINATE_BUCKET_KEY);
    assert_eq!(SUBORDINATE_BUCKET_CONNECTIONS, 1);
}

/// Issue #514 regression: six subordinate UIDs do not keep a real account out.
#[test]
fn test_dal3_subordinate_uids_share_one_permit() {
    let r = ranges();
    let limiter = PeerConnectionLimiter::new(8, &PeerLimitsConfig::default());
    let mut held = Vec::new();
    let mut refused = Vec::new();
    for i in 0..6u32 {
        match limiter.try_acquire_account(PeerAccount::classify(100_000 + i, &r)) {
            Ok(p) => held.push(p),
            Err(e) => refused.push(e),
        }
    }
    assert_eq!(held.len(), 1, "all subordinate UIDs share one permit");
    assert_eq!(refused, vec![ConnectionRejection::PerUidCap; 5]);
    for i in 0..6u32 {
        assert_eq!(
            limiter
                .try_acquire_auth_reserve_account(PeerAccount::classify(100_000 + i, &r))
                .err(),
            Some(ConnectionRejection::PerUidCap),
            "subordinate UIDs never get the auth-reserved permit"
        );
    }

    let victim1 = limiter
        .try_acquire_account(PeerAccount::Account(1000))
        .expect("the victim's lock screen is admitted");
    let victim2 = limiter
        .try_acquire_account(PeerAccount::Account(1000))
        .expect("second regular permit of the victim");
    let reserve = limiter
        .try_acquire_auth_reserve_account(PeerAccount::Account(1000))
        .expect("the victim keeps its auth-reserved permit");
    assert_eq!(reserve.class(), AdmissionClass::AuthReserve);
    let root = limiter
        .try_acquire_account(PeerAccount::Root)
        .expect("root keeps its reservation");

    drop((held, victim1, victim2, reserve, root));
    assert_eq!(limiter.in_use(), 0);
    assert_eq!(limiter.tracked_uids(), 0);
    let again = limiter
        .try_acquire_account(PeerAccount::classify(100_042, &r))
        .expect("a released bucket permit is reusable");
    drop(again);
}

#[test]
fn test_dal3_uid_entry_points_keep_their_behaviour() {
    let limiter = PeerConnectionLimiter::new(8, &PeerLimitsConfig::default());
    let a = limiter.try_acquire(100_001).expect("first");
    let b = limiter
        .try_acquire(100_002)
        .expect("plain UIDs are separate accounts");
    let c = limiter
        .try_acquire(100_001)
        .expect("second of the same UID");
    assert_eq!(
        limiter.try_acquire(100_001).err(),
        Some(ConnectionRejection::PerUidCap)
    );
    let d = limiter
        .try_acquire_auth_reserve(100_001)
        .expect("reserve by UID");
    assert_eq!(a.peer_uid(), 100_001);
    drop((a, b, c, d));
    assert_eq!(limiter.in_use(), 0);
}

#[test]
fn test_dal5_first_request_window_applies_to_root_and_reserve_only() {
    assert_eq!(ROOT_FIRST_REQUEST_TIMEOUT_MS, 200);
    assert_eq!(
        first_request_timeout(0, AdmissionClass::Regular),
        Some(Duration::from_millis(ROOT_FIRST_REQUEST_TIMEOUT_MS))
    );
    assert_eq!(
        first_request_timeout(1000, AdmissionClass::AuthReserve),
        Some(Duration::from_millis(AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS))
    );
    assert_eq!(first_request_timeout(1000, AdmissionClass::Regular), None);
    assert!(
        first_request_timeout(0, AdmissionClass::Regular)
            .is_some_and(|window| window
                < soos_daemon::config::DispatcherConfig::default().connection_timeout),
        "the root window is shorter than the connection timeout"
    );
}
