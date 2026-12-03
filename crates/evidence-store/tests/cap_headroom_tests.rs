//! Contractual tests for the per-reason headroom of the daily evidence caps (security review
//! 2026-11-10, batch 12: DIPCC-01 #514, EVID-02 #529; matrix row DAL11).
//!
//! Contract:
//! - `store_frame_snapshot_with_headroom` refuses a write that would use one of the last
//!   `headroom.per_uid` slots of the UID's daily cap or one of the last `headroom.total` slots of
//!   the global daily cap, with the existing `DailyCapExceeded` / `GlobalDailyCapExceeded`
//!   errors, and consumes nothing when it refuses.
//! - `store_frame_snapshot` (no headroom) can still use every slot, so a reason stored without
//!   headroom (`PadFailed`) keeps the reserved slots.
//! - `CapHeadroom::fraction` reserves `cap / divisor` of each cap.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_evidence_store::{
    CapHeadroom, EvidenceConfig, EvidenceFrame, EvidencePixelFormat, EvidenceStore,
    EvidenceStoreError, FrameMetadata, MasterKey,
};
use tempfile::TempDir;

const DATE: &str = "2026-11-20";
const TS: u64 = 1_795_000_000;

fn store(temp: &TempDir, per_uid: u32, total: u32) -> EvidenceStore {
    let config = EvidenceConfig {
        enabled: true,
        base_dir: temp.path().join("evidence"),
        key_path: temp.path().join("evidence.key"),
        retention_days: 7,
        daily_cap_per_uid: per_uid,
    };
    EvidenceStore::new(config, MasterKey::generate().unwrap()).with_daily_cap_total(total)
}

fn frame(data: &[u8]) -> EvidenceFrame<'_> {
    EvidenceFrame {
        metadata: FrameMetadata {
            width: 2,
            height: 1,
            pixel_format: EvidencePixelFormat::Gray8,
            captured_at_mono_ns: 1,
            sequence: 1,
        },
        data,
    }
}

#[test]
fn test_dal11_fraction() {
    assert_eq!(
        CapHeadroom::fraction(10, 100, 5),
        CapHeadroom {
            per_uid: 2,
            total: 20
        }
    );
    assert_eq!(
        CapHeadroom::fraction(1, 3, 5),
        CapHeadroom {
            per_uid: 0,
            total: 0
        }
    );
    assert_eq!(CapHeadroom::fraction(10, 100, 0), CapHeadroom::NONE);
    assert_eq!(
        CapHeadroom::NONE,
        CapHeadroom {
            per_uid: 0,
            total: 0
        }
    );
}

#[test]
fn test_dal11_per_uid_headroom_is_kept_for_other_reasons() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 10, 100);
    let headroom = CapHeadroom::fraction(10, 100, 5);
    let data = [7u8, 9u8];
    for _ in 0..8 {
        store
            .store_frame_snapshot_with_headroom(
                1000,
                "PasswordFailed:su-l",
                &frame(&data),
                headroom,
                Some(DATE),
                Some(TS),
            )
            .expect("within the headroom");
    }
    // GitHub #571, PPHY-03: beyond the headroom-reduced per-UID cap, a Telemetry write now
    // evicts its own oldest Telemetry entry instead of being refused outright (a same-class
    // flood can only ever displace its own history, never the reserved headroom). The
    // headroom-reduced ceiling still holds: an eviction is one-in-one-out.
    store
        .store_frame_snapshot_with_headroom(
            1000,
            "PasswordFailed:su-l",
            &frame(&data),
            headroom,
            Some(DATE),
            Some(TS),
        )
        .expect("beyond the headroom a Telemetry write evicts its own oldest entry");
    assert_eq!(
        store.daily_count(1000, DATE),
        8,
        "an eviction is one-in-one-out: the headroom-reduced ceiling still holds"
    );

    for _ in 0..2 {
        store
            .store_frame_snapshot(1000, "PadFailed", &frame(&data), Some(DATE), Some(TS))
            .expect("the reserved slots stay usable without headroom");
    }
    assert_eq!(store.daily_count(1000, DATE), 10);

    // At the full (non-reduced) cap, an Observed write without headroom evicts the oldest
    // Telemetry entry first (still present from the writes above), never an Observed one.
    store
        .store_frame_snapshot(1000, "PadFailed", &frame(&data), Some(DATE), Some(TS))
        .expect("an Observed write evicts the oldest Telemetry entry at the full cap");
    assert_eq!(store.daily_count(1000, DATE), 10);
}

#[test]
fn test_dal11_global_headroom_is_kept_for_other_reasons() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 10, 10);
    let headroom = CapHeadroom {
        per_uid: 0,
        total: 3,
    };
    let data = [1u8, 2u8];
    for uid in 0..7u32 {
        store
            .store_frame_snapshot_with_headroom(
                2000 + uid,
                "PasswordFailed:sudo",
                &frame(&data),
                headroom,
                Some(DATE),
                Some(TS),
            )
            .expect("within the global headroom");
    }
    let refused = store.store_frame_snapshot_with_headroom(
        3000,
        "PasswordFailed:sudo",
        &frame(&data),
        headroom,
        Some(DATE),
        Some(TS),
    );
    assert!(
        matches!(
            refused,
            Err(EvidenceStoreError::GlobalDailyCapExceeded { .. })
        ),
        "got {refused:?}"
    );
    assert_eq!(store.daily_total(DATE), 7);
    for uid in 0..3u32 {
        store
            .store_frame_snapshot(4000 + uid, "PadFailed", &frame(&data), Some(DATE), Some(TS))
            .expect("the global reserve stays usable");
    }
    assert_eq!(store.daily_total(DATE), 10);
}

#[test]
fn test_dal11_zero_headroom_matches_the_plain_write() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 2, 100);
    let data = [3u8, 4u8];
    for _ in 0..2 {
        store
            .store_frame_snapshot_with_headroom(
                1000,
                "PasswordFailed:sudo",
                &frame(&data),
                CapHeadroom::NONE,
                Some(DATE),
                Some(TS),
            )
            .expect("every slot is usable without headroom");
    }
    // GitHub #571, PPHY-03: at the cap, a same-class (Observed) write now evicts its own
    // oldest entry instead of being refused; the per-UID count stays at the cap.
    store
        .store_frame_snapshot_with_headroom(
            1000,
            "PasswordFailed:sudo",
            &frame(&data),
            CapHeadroom::NONE,
            Some(DATE),
            Some(TS),
        )
        .expect("a same-class write at the cap evicts the oldest entry instead of refusing");
    assert_eq!(store.daily_count(1000, DATE), 2);
}
