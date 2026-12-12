//! Contractual tests for the subordinate-UID ranges used by account-keyed admission
//! (security review 2026-11-10, DIPCC-01, GitHub #514; matrix rows DAL1-DAL2).
//!
//! Contract:
//! - `/etc/subuid` lines are `owner:start:count`; blank, comment and malformed lines and
//!   `count == 0` are skipped; more than `MAX_SUBORDINATE_RANGES` ranges is an error.
//! - Membership is `start <= uid < start + count`, computed without overflow; UID 0 is never
//!   subordinate.
//! - `SubordinateIdSource` re-reads the file only when it changed, treats a missing file as the
//!   empty set and keeps the last good set when the file becomes invalid or oversized.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fmt::Write as _;
use std::fs;

use soos_admission::subordinate_ids::{
    SubordinateIdRanges, SubordinateIdSource, MAX_SUBORDINATE_RANGES, MAX_SUBUID_FILE_BYTES,
};
use tempfile::tempdir;

#[test]
fn test_dal1_parse_and_membership() {
    let ranges = SubordinateIdRanges::parse(
        "# comment\n\nalice:100000:65536\n1001:200000:10\nbroken line\nbob:x:5\nzero:300000:0\n",
    )
    .expect("valid file");
    assert_eq!(ranges.len(), 2, "malformed and empty ranges are skipped");
    assert!(ranges.contains(100_000));
    assert!(ranges.contains(165_535));
    assert!(!ranges.contains(165_536));
    assert!(!ranges.contains(99_999));
    assert!(ranges.contains(200_009));
    assert!(!ranges.contains(200_010));
    assert!(
        !ranges.contains(300_000),
        "a zero-length range holds nothing"
    );
    assert!(!ranges.contains(1000));
}

#[test]
fn test_dal1_root_is_never_subordinate_and_no_overflow() {
    let ranges =
        SubordinateIdRanges::parse("evil:0:100\nhigh:4294967000:4294967295\n").expect("valid");
    assert!(!ranges.contains(0), "UID 0 is never subordinate");
    assert!(ranges.contains(50));
    assert!(ranges.contains(u32::MAX - 1));
    assert!(ranges.contains(u32::MAX));
    assert!(SubordinateIdRanges::empty().is_empty());
    assert!(!SubordinateIdRanges::empty().contains(100_000));
}

#[test]
fn test_dal1_too_many_ranges_is_an_error() {
    let mut content = String::new();
    for i in 0..=MAX_SUBORDINATE_RANGES {
        let _ = writeln!(content, "u{i}:{}:10", 100_000 + i * 10);
    }
    assert!(SubordinateIdRanges::parse(&content).is_err());
    let mut exact = String::new();
    for i in 0..MAX_SUBORDINATE_RANGES {
        let _ = writeln!(exact, "u{i}:{}:10", 100_000 + i * 10);
    }
    assert_eq!(
        SubordinateIdRanges::parse(&exact).expect("bound").len(),
        MAX_SUBORDINATE_RANGES
    );
}

#[test]
fn test_dal2_source_missing_file_is_empty_and_changes_are_reloaded() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("subuid");
    let source = SubordinateIdSource::new(path.clone());
    assert!(source.current().is_empty(), "missing file: empty set");

    fs::write(&path, "alice:100000:65536\n").expect("write");
    assert!(source.current().contains(100_005));

    // Different length so the change is detected even within one mtime tick.
    fs::write(&path, "alice:500000:65536\nbob:700000:10\n").expect("rewrite");
    let current = source.current();
    assert!(!current.contains(100_005));
    assert!(current.contains(500_005));
    assert!(current.contains(700_001));

    fs::remove_file(&path).expect("remove");
    assert!(source.current().is_empty(), "removed file: empty set");
}

#[test]
fn test_dal2_source_keeps_last_good_set_on_invalid_or_oversized_file() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("subuid");
    fs::write(&path, "alice:100000:65536\n").expect("write");
    let source = SubordinateIdSource::new(path.clone());
    assert!(source.current().contains(100_001));

    let mut too_many = String::new();
    for i in 0..=MAX_SUBORDINATE_RANGES {
        let _ = writeln!(too_many, "u{i}:{}:1", 1_000_000 + i);
    }
    fs::write(&path, &too_many).expect("too many");
    assert!(
        source.current().contains(100_001),
        "an invalid file keeps the last good set"
    );

    let oversized = "a".repeat(usize::try_from(MAX_SUBUID_FILE_BYTES).unwrap() + 1);
    fs::write(&path, oversized).expect("oversized");
    assert!(
        source.current().contains(100_001),
        "an oversized file keeps the last good set"
    );
}

#[test]
fn test_dal2_disabled_source_is_always_empty() {
    assert!(SubordinateIdSource::disabled().current().is_empty());
}
