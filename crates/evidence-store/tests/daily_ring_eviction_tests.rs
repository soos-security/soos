//! Contractual tests for the per-class keep-most-recent eviction of the per-UID daily cap
//! (security review 2026-11-10, GitHub #571 / PPHY-03, `AI/architect_spec_face_backoff.md`
//! §2.5, §8).
//!
//! The daily cap used to refuse a write outright once a UID's quota for the day was spent
//! (`EvidenceStoreError::DailyCapExceeded`, `store.rs:599-605`). That let an intruder who
//! knows the daemon photographs failures cover the lens for ten wrong passwords -- burning
//! the quota on frames of nothing -- then uncover it and make the attempts that matter,
//! none of which were recorded.
//!
//! The fix keeps an explicit per-UID write-order ring (snapshot file names are random UUIDs,
//! and the capture time lives inside the encrypted record, so neither can order writes
//! without a key operation) and evicts within it instead of refusing once the cap is full:
//! - an `Observed` write (the daemon's own presentation-attack veto, full cap, no headroom)
//!   evicts the oldest `Telemetry` entry, or else the oldest `Observed` entry;
//! - a `Telemetry` write (an unprivileged/remote-triggerable event such as `PasswordFailed`,
//!   reduced cap) evicts only the oldest `Telemetry` entry, and nothing else;
//! - with no evictable victim at all, the cap still refuses exactly as before, so a lost or
//!   truncated index can only lose the ability to evict, never the cap itself;
//! - the global cap is unchanged by an eviction: one file in, one file out.
//!
//! This whole file is expected to fail to *compile* until `SnapshotClass`,
//! `CapHeadroom::class`, `DAILY_RING_FILE_PREFIX` and the eviction behaviour of
//! `store_record` exist and are re-exported from `soos_evidence_store` (TDD Red evidence,
//! spec §8).
//!
//! Note for the developer phase: `crates/evidence-store/tests/daily_cap_tests.rs` and
//! `crates/evidence-store/tests/cap_headroom_tests.rs` currently pin the old "refuse once the
//! cap is reached" behaviour with no eviction in play (every write in those tests belongs to
//! the one evictable class present, so a correct eviction implementation would make several
//! of their `DailyCapExceeded` assertions fail). This file intentionally does not touch
//! those tests (out of this phase's explicit scope); the developer phase will need to update
//! them to the new eviction semantics.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite uses direct assertions, unwrap and indexing"
)]

use std::collections::BTreeSet;

use soos_evidence_store::{
    CapHeadroom, EvidenceConfig, EvidenceFrame, EvidencePixelFormat, EvidenceStore,
    EvidenceStoreError, FrameMetadata, MasterKey, SnapshotClass,
};
use tempfile::TempDir;

const DATE: &str = "2026-11-20";
const TS: u64 = 1_795_000_000;

/// Non-`NONE` headroom with a `0` per-UID component, so a `Telemetry` write still gets the
/// full per-UID cap in these tests (only its *class* matters here, not the headroom math
/// already covered by `cap_headroom_tests.rs`).
const TELEMETRY_HEADROOM: CapHeadroom = CapHeadroom {
    per_uid: 0,
    total: 1,
};

fn store(temp: &TempDir, per_uid_cap: u32) -> EvidenceStore {
    let config = EvidenceConfig {
        enabled: true,
        base_dir: temp.path().join("evidence"),
        key_path: temp.path().join("evidence.key"),
        retention_days: 7,
        daily_cap_per_uid: per_uid_cap,
    };
    EvidenceStore::new(config, MasterKey::generate().unwrap()).with_daily_cap_total(1000)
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

/// Writes one `Observed` snapshot (full cap, no headroom): the daemon's own
/// presentation-attack veto.
fn write_observed(store: &EvidenceStore, uid: u32, reason: &str) -> Result<(), EvidenceStoreError> {
    store
        .store_snapshot(uid, reason, b"observed", Some(DATE), Some(TS))
        .map(|_| ())
}

/// Writes one `Telemetry` snapshot (reduced cap, non-`NONE` headroom): an
/// unprivileged/remote-triggerable event such as `PasswordFailed`.
fn write_telemetry(
    store: &EvidenceStore,
    uid: u32,
    reason: &str,
) -> Result<(), EvidenceStoreError> {
    let data = [0u8, 1u8];
    store
        .store_frame_snapshot_with_headroom(
            uid,
            reason,
            &frame(&data),
            TELEMETRY_HEADROOM,
            Some(DATE),
            Some(TS),
        )
        .map(|_| ())
}

/// The set of `reason` strings still present for `uid` on `DATE` (reasons are unique per
/// write in these tests, so this doubles as "which of my writes survived").
fn surviving_reasons(store: &EvidenceStore, uid: u32) -> BTreeSet<String> {
    store
        .list_snapshots_for_date(DATE)
        .unwrap()
        .into_iter()
        .filter_map(|path| store.load_snapshot(path).ok())
        .filter(|record| record.uid == uid)
        .map(|record| record.reason)
        .collect()
}

// ---------------------------------------------------------------------------
// CapHeadroom::class
// ---------------------------------------------------------------------------

#[test]
fn test_cap_headroom_class_none_is_observed_else_telemetry() {
    assert_eq!(CapHeadroom::NONE.class(), SnapshotClass::Observed);
    assert_eq!(
        CapHeadroom {
            per_uid: 1,
            total: 0
        }
        .class(),
        SnapshotClass::Telemetry
    );
    assert_eq!(
        CapHeadroom {
            per_uid: 0,
            total: 1
        }
        .class(),
        SnapshotClass::Telemetry
    );
    assert_eq!(
        CapHeadroom {
            per_uid: 3,
            total: 7
        }
        .class(),
        SnapshotClass::Telemetry
    );
}

// ---------------------------------------------------------------------------
// Telemetry writer: evicts only the oldest Telemetry entry, never Observed
// ---------------------------------------------------------------------------

#[test]
fn test_telemetry_writer_evicts_oldest_telemetry_never_observed() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 3);
    let uid = 1000;

    write_observed(&store, uid, "obs-1").unwrap();
    write_telemetry(&store, uid, "tel-1").unwrap();
    write_telemetry(&store, uid, "tel-2").unwrap();
    assert_eq!(store.daily_count(uid, DATE), 3, "the cap must be full");
    assert_eq!(store.daily_total(DATE), 3);

    // The 4th write, at the cap: a Telemetry writer may only evict a Telemetry entry.
    write_telemetry(&store, uid, "tel-3")
        .expect("a Telemetry write at the cap must evict the oldest Telemetry entry");

    assert_eq!(
        store.daily_count(uid, DATE),
        3,
        "an eviction is one-in-one-out: the per-UID count must not grow"
    );
    assert_eq!(
        store.daily_total(DATE),
        3,
        "an eviction is one-in-one-out: the global total must not grow"
    );

    let survivors = surviving_reasons(&store, uid);
    assert_eq!(
        survivors,
        BTreeSet::from([
            "obs-1".to_string(),
            "tel-2".to_string(),
            "tel-3".to_string()
        ]),
        "tel-1 (oldest Telemetry) must be evicted; obs-1 (Observed) must never be touched"
    );
}

#[test]
fn test_telemetry_writer_refuses_when_only_observed_entries_exist_no_victim() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 3);
    let uid = 1000;

    write_observed(&store, uid, "obs-1").unwrap();
    write_observed(&store, uid, "obs-2").unwrap();
    write_observed(&store, uid, "obs-3").unwrap();
    assert_eq!(store.daily_count(uid, DATE), 3);

    // A Telemetry write may never evict an Observed entry: with no Telemetry victim
    // available, the cap refuses exactly as it did before eviction existed.
    let res = write_telemetry(&store, uid, "tel-1");
    assert!(
        matches!(res, Err(EvidenceStoreError::DailyCapExceeded { .. })),
        "got {res:?}"
    );
    assert_eq!(
        store.daily_count(uid, DATE),
        3,
        "a refusal must consume nothing"
    );
    assert_eq!(
        surviving_reasons(&store, uid),
        BTreeSet::from([
            "obs-1".to_string(),
            "obs-2".to_string(),
            "obs-3".to_string()
        ]),
        "nothing must be evicted on a refusal"
    );
}

// ---------------------------------------------------------------------------
// Observed writer: evicts the oldest Telemetry entry first, else the oldest Observed entry
// ---------------------------------------------------------------------------

#[test]
fn test_observed_writer_prefers_evicting_telemetry_over_observed() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 3);
    let uid = 1000;

    write_observed(&store, uid, "obs-1").unwrap();
    write_telemetry(&store, uid, "tel-1").unwrap();
    write_observed(&store, uid, "obs-2").unwrap();
    assert_eq!(store.daily_count(uid, DATE), 3);

    // The 4th write, also Observed: a Telemetry entry exists (tel-1), so it must be the
    // victim, never obs-1 even though obs-1 is older overall.
    write_observed(&store, uid, "obs-3")
        .expect("an Observed write at the cap must evict the oldest Telemetry entry first");

    assert_eq!(store.daily_count(uid, DATE), 3);
    assert_eq!(
        surviving_reasons(&store, uid),
        BTreeSet::from([
            "obs-1".to_string(),
            "obs-2".to_string(),
            "obs-3".to_string()
        ]),
        "tel-1 must be the victim, never the older obs-1"
    );
}

#[test]
fn test_observed_writer_evicts_oldest_observed_when_no_telemetry_present() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 3);
    let uid = 1000;

    write_observed(&store, uid, "obs-1").unwrap();
    write_observed(&store, uid, "obs-2").unwrap();
    write_observed(&store, uid, "obs-3").unwrap();
    assert_eq!(store.daily_count(uid, DATE), 3);

    write_observed(&store, uid, "obs-4").expect(
        "an Observed write at the cap, with no Telemetry present, evicts the oldest Observed entry",
    );

    assert_eq!(store.daily_count(uid, DATE), 3);
    assert_eq!(
        surviving_reasons(&store, uid),
        BTreeSet::from([
            "obs-2".to_string(),
            "obs-3".to_string(),
            "obs-4".to_string()
        ]),
        "obs-1 (oldest Observed) must be evicted"
    );
}

// ---------------------------------------------------------------------------
// GitHub #571 scenario: a covered lens burning the per-UID quota on Telemetry writes must
// never cost the Observed capture that matters once the lens is uncovered.
// ---------------------------------------------------------------------------

#[test]
fn test_covered_lens_burning_quota_never_evicts_the_later_observed_capture() {
    let temp = TempDir::new().unwrap();
    let per_uid_cap = 5;
    let store = store(&temp, per_uid_cap);
    let uid = 1000;

    // Simulate ten wrong passwords with the lens covered: far more Telemetry writes than
    // the per-UID cap, each evicting the previous oldest Telemetry entry once the cap is
    // reached. Below the cap the count ramps up normally (no victim yet); from the cap
    // onward it must never exceed it (one-in-one-out).
    for i in 1u32..=10u32 {
        write_telemetry(&store, uid, &format!("tel-{i}"))
            .unwrap_or_else(|e| panic!("telemetry write #{i} must evict, not refuse: {e:?}"));
        assert_eq!(
            store.daily_count(uid, DATE),
            per_uid_cap.min(i),
            "the ring must ramp up to the cap and never exceed it"
        );
    }
    assert_eq!(
        surviving_reasons(&store, uid),
        (6..=10)
            .map(|i| format!("tel-{i}"))
            .collect::<BTreeSet<_>>(),
        "only the five most recent Telemetry writes must survive the flood"
    );

    // The lens is uncovered: the attempt that matters is an Observed write (a
    // presentation-attack veto). It must evict the oldest Telemetry entry (tel-6), not
    // itself be refused or silently dropped.
    write_observed(&store, uid, "obs-matters")
        .expect("the Observed capture that matters must never be refused after a Telemetry flood");

    assert_eq!(
        store.daily_count(uid, DATE),
        per_uid_cap,
        "one-in-one-out: the count must stay at the cap"
    );
    assert_eq!(
        store.daily_total(DATE),
        per_uid_cap,
        "the global total must stay unchanged too"
    );

    let survivors = surviving_reasons(&store, uid);
    assert!(
        survivors.contains("obs-matters"),
        "the capture that matters must be retrievable, got {survivors:?}"
    );
    assert!(
        !survivors.contains("tel-6"),
        "the Observed write must have displaced the oldest surviving Telemetry entry \
         (tel-6), got {survivors:?}"
    );
    assert_eq!(
        survivors,
        BTreeSet::from(["tel-7", "tel-8", "tel-9", "tel-10", "obs-matters"].map(str::to_string)),
        "exactly one Telemetry entry must have been displaced by the Observed write"
    );
}

/// The newest capture is always retrievable after repeated evictions, whatever the mix of
/// classes that led to it.
///
/// A single `Observed` write is inserted in the middle of a long `Telemetry` flood: since an
/// `Observed` entry is only ever evicted by *another* `Observed` write (and only when no
/// `Telemetry` victim exists), one lone `Observed` entry simply occupies one ring slot
/// permanently while `Telemetry` rotates through the rest -- never starving either class of
/// an evictable victim, so every write below is expected to succeed.
#[test]
fn test_newest_capture_is_always_retrievable_after_repeated_evictions() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp, 4);
    let uid = 1000;

    for i in 1..=20 {
        let reason = format!("write-{i}");
        if i == 10 {
            write_observed(&store, uid, &reason).unwrap();
        } else {
            write_telemetry(&store, uid, &reason).unwrap();
        }
        let survivors = surviving_reasons(&store, uid);
        assert!(
            survivors.contains(&reason),
            "write #{i} ({reason}) must be retrievable immediately after it is stored, \
             got {survivors:?}"
        );
    }

    // The lone Observed write from the middle of the flood must still be retrievable at the
    // very end: it was never a Telemetry writer's victim.
    assert!(
        surviving_reasons(&store, uid).contains("write-10"),
        "the single Observed write must survive the Telemetry flood around it"
    );
}
