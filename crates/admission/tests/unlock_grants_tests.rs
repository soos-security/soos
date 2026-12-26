//! ACT9, table part (GitHub #921, spec `AI/architect_spec_phone_activity.md` 5.2): one slot per
//! account, never served after 30 s, 16 accounts at most.

use soos_admission::unlock_grants::{UnlockGrants, GRANT_MAX_ACCOUNTS, GRANT_TTL_MS};
use soos_protocol::types::{UnlockGrant, UnlockMethod};

const MS: u64 = 1_000_000;
const FACE_AT: u64 = 100_000 * MS;
const TAP_AT: u64 = 101_000 * MS;
const FACE: Option<UnlockGrant> = Some(UnlockGrant {
    method: UnlockMethod::Face,
    boot_ms: 100_000,
});
const TAP: Option<UnlockGrant> = Some(UnlockGrant {
    method: UnlockMethod::Tap,
    boot_ms: 101_000,
});

#[test]
fn test_act9_one_slot_per_account_for_thirty_seconds() {
    assert_eq!(GRANT_TTL_MS, 30_000);
    let grants = UnlockGrants::default();
    assert_eq!(grants.view(1000, FACE_AT), None);

    let writer = grants.clone();
    writer.record(1000, UnlockMethod::Face, FACE_AT);
    assert_eq!(grants.view(1000, FACE_AT), FACE, "shared");
    assert_eq!(grants.view(1001, FACE_AT), None, "another account");
    // Reading does not consume it, and the next yes replaces it.
    assert_eq!(grants.view(1000, FACE_AT), FACE);
    grants.record(1000, UnlockMethod::Tap, TAP_AT);
    assert_eq!(grants.view(1000, TAP_AT), TAP);

    let last = TAP_AT.saturating_add(30_000 * MS);
    assert_eq!(grants.view(1000, last), TAP);
    assert_eq!(grants.view(1000, last.saturating_add(MS)), None);
    assert_eq!(grants.view(1000, TAP_AT), None, "erased, not hidden");

    // A yes noted while the reader already had its time: not served, and not lost.
    grants.record(1000, UnlockMethod::Tap, TAP_AT);
    assert_eq!(grants.view(1000, TAP_AT.saturating_sub(MS)), None);
    assert_eq!(grants.view(1000, TAP_AT), TAP);
    // A slow call that ends late never hides a newer yes.
    grants.record(1000, UnlockMethod::Face, FACE_AT);
    assert_eq!(grants.view(1000, TAP_AT), TAP);
}

#[test]
fn test_act9_at_most_sixteen_accounts() {
    assert_eq!(GRANT_MAX_ACCOUNTS, 16);
    let grants = UnlockGrants::default();
    let record = |uid: u32, ms: u64| {
        grants.record(uid, UnlockMethod::Face, ms.saturating_mul(MS));
    };
    let known = |uid: u32| grants.view(uid, 200 * MS).is_some();
    // The oldest yes is neither the first written nor the lowest account.
    record(7, 50);
    record(9, 1);
    for uid in 100..114_u32 {
        record(uid, u64::from(uid));
    }
    assert!(known(9), "sixteen fit");
    // The same account again takes no other place.
    record(113, 150);
    assert!(known(9));
    record(200, 160);
    assert!(!known(9), "the oldest yes left");
    assert!(std::iter::once(7).chain(100..114).chain([200]).all(known));
}
