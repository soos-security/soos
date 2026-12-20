//! Contract tests of the face-in-view latch of the lock-state board (GitHub #840, owner
//! decisions of 2026-12-20, spec `AI/architect_spec_lock_eyes_face_signal.md` §2.1; matrix
//! LEF2).
//!
//! The latch tells the opt-in lock-screen eyes that the face detector saw a face during the
//! current scan. It must never help tune a presentation attack: it is revealed a fixed delay
//! after the inference start (not when the result is known), it stays set until the scan's end
//! is revealed (so an early veto and a full-length non-match look the same), and only the first
//! hit of a scan counts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_daemon::lock_state::{
    LockStateBoard, ScanEnd, FACE_IN_VIEW_REVEAL_DELAY_MS, MAX_SCANNING_MS,
    NOT_RECOGNIZED_REVEAL_FLOOR_MS,
};
use soos_protocol::types::LockWidgetState;

const MS: u64 = 1_000_000;
const T0: u64 = 1_000_000 * MS;
const UID: u32 = 1000;
const FLOOR: u64 = NOT_RECOGNIZED_REVEAL_FLOOR_MS * MS;
const DELAY: u64 = FACE_IN_VIEW_REVEAL_DELAY_MS * MS;

#[test]
fn test_lef2_delay_is_400_ms_and_inside_the_floor() {
    assert_eq!(FACE_IN_VIEW_REVEAL_DELAY_MS, 400);
    const { assert!(FACE_IN_VIEW_REVEAL_DELAY_MS < NOT_RECOGNIZED_REVEAL_FLOOR_MS) };
}

#[test]
fn test_lef2_no_scan_and_no_hit_read_false() {
    let board = LockStateBoard::new();
    assert!(!board.face_in_view(UID, T0), "unknown UID");
    let scan = board.begin_scan(UID, T0);
    for at in [T0, T0 + DELAY, T0 + FLOOR - MS] {
        assert!(!board.face_in_view(UID, at), "a scan without a hit at {at}");
    }
    scan.finish(ScanEnd::NotRecognized, Some(T0 + 900 * MS));
    assert!(!board.face_in_view(UID, T0 + FLOOR + MS));
}

#[test]
fn test_lef2_hit_is_revealed_at_the_inference_start_plus_the_delay() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    let start = T0 + 1_200 * MS;
    // The result is known 60 ms after the inference started: the reveal waits for the delay.
    scan.face_marker().mark(start, Some(start + 60 * MS));
    assert!(!board.face_in_view(UID, start + 60 * MS));
    assert!(!board.face_in_view(UID, start + DELAY - 1));
    assert!(board.face_in_view(UID, start + DELAY));
    assert!(board.face_in_view(UID, T0 + FLOOR - 1));
    drop(scan);
}

#[test]
fn test_lef2_a_result_known_late_is_revealed_when_known() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    let start = T0 + 1_000 * MS;
    let known = start + DELAY + 250 * MS;
    scan.face_marker().mark(start, Some(known));
    assert!(!board.face_in_view(UID, known - 1));
    assert!(board.face_in_view(UID, known));
    // Without a clock reading only the fixed delay applies.
    let other = LockStateBoard::new();
    let scan2 = other.begin_scan(UID, T0);
    scan2.face_marker().mark(start, None);
    assert!(other.face_in_view(UID, start + DELAY));
    drop((scan, scan2));
}

#[test]
fn test_lef2_only_the_first_hit_counts() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    let marker = scan.face_marker();
    marker.mark(T0 + 1_000 * MS, None);
    // A later hit never moves the reveal (no second edge, no new timing).
    marker.mark(T0 + 1_100 * MS, None);
    assert!(board.face_in_view(UID, T0 + 1_000 * MS + DELAY));
    // An earlier stamp after the first one does not move it forward either.
    let board2 = LockStateBoard::new();
    let scan2 = board2.begin_scan(UID, T0);
    scan2.face_marker().mark(T0 + 1_500 * MS, None);
    scan2.face_marker().mark(T0 + 1_000 * MS, None);
    assert!(!board2.face_in_view(UID, T0 + 1_000 * MS + DELAY));
    assert!(board2.face_in_view(UID, T0 + 1_500 * MS + DELAY));
    drop((scan, scan2));
}

/// An early end (a presentation-attack veto at the first capture) and a full-length non-match
/// give the same face timeline: latched until the same reveal instant, then cleared.
#[test]
fn test_lef2_early_and_full_length_ends_have_the_same_timeline() {
    let start = T0 + 1_000 * MS;
    let early = LockStateBoard::new();
    let scan = early.begin_scan(UID, T0);
    scan.face_marker().mark(start, Some(start + 40 * MS));
    scan.finish(ScanEnd::NotRecognized, Some(start + 45 * MS));

    let full = LockStateBoard::new();
    let scan = full.begin_scan(UID, T0);
    scan.face_marker().mark(start, Some(start + 90 * MS));
    scan.finish(ScanEnd::NotRecognized, Some(T0 + 2_100 * MS));

    let mut at = T0;
    while at < T0 + FLOOR + 4_000 * MS {
        assert_eq!(
            early.face_in_view(UID, at),
            full.face_in_view(UID, at),
            "the face bit differs at {} ms",
            (at - T0) / MS
        );
        assert_eq!(early.view(UID, at), full.view(UID, at));
        at += 10 * MS;
    }
    assert!(early.face_in_view(UID, T0 + FLOOR - 1));
    assert!(
        !early.face_in_view(UID, T0 + FLOOR),
        "cleared at the reveal"
    );
}

#[test]
fn test_lef2_a_recognized_end_clears_it_at_the_reveal() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    scan.face_marker().mark(T0 + 500 * MS, None);
    scan.finish(ScanEnd::Recognized, Some(T0 + 700 * MS));
    assert!(board.face_in_view(UID, T0 + 900 * MS));
    assert!(!board.face_in_view(UID, T0 + FLOOR));
    assert_eq!(board.view(UID, T0 + FLOOR).state, LockWidgetState::Idle);
}

#[test]
fn test_lef2_a_hit_after_the_end_is_ignored() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    let marker = scan.face_marker();
    scan.finish(ScanEnd::NotRecognized, Some(T0 + 500 * MS));
    marker.mark(T0 + 600 * MS, None);
    assert!(!board.face_in_view(UID, T0 + 600 * MS + DELAY));
}

#[test]
fn test_lef2_a_superseded_scan_never_raises_the_new_one() {
    let board = LockStateBoard::new();
    let first = board.begin_scan(UID, T0);
    let stale = first.face_marker();
    stale.mark(T0 + 100 * MS, None);
    assert!(board.face_in_view(UID, T0 + 100 * MS + DELAY));
    let second = board.begin_scan(UID, T0 + 1_000 * MS);
    assert!(
        !board.face_in_view(UID, T0 + 1_000 * MS),
        "a new scan starts without a face"
    );
    stale.mark(T0 + 1_100 * MS, None);
    assert!(!board.face_in_view(UID, T0 + 1_100 * MS + DELAY));
    second.face_marker().mark(T0 + 1_200 * MS, None);
    assert!(board.face_in_view(UID, T0 + 1_200 * MS + DELAY));
    drop((first, second));
}

#[test]
fn test_lef2_an_intent_scan_latches_the_same_way() {
    let board = LockStateBoard::new();
    let scan = board.begin_intent_scan(UID, T0, 2_000);
    scan.face_marker().mark(T0 + 300 * MS, None);
    assert!(board.face_in_view(UID, T0 + 300 * MS + DELAY));
    assert_eq!(
        board.view(UID, T0 + 300 * MS + DELAY).state,
        LockWidgetState::AwaitingIntent
    );
    // The extra floor of the intent scan keeps it latched past the plain floor.
    scan.finish(ScanEnd::NotRecognized, Some(T0 + 600 * MS));
    assert!(board.face_in_view(UID, T0 + FLOOR + 1_000 * MS));
    assert!(!board.face_in_view(UID, T0 + FLOOR + 2_000 * MS));
}

#[test]
fn test_lef2_a_stale_scan_reads_false() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    scan.face_marker().mark(T0 + 100 * MS, None);
    assert!(board.face_in_view(UID, T0 + MAX_SCANNING_MS * MS));
    assert!(!board.face_in_view(UID, T0 + MAX_SCANNING_MS * MS + 1));
    drop(scan);
}

#[test]
fn test_lef2_is_per_uid() {
    let board = LockStateBoard::new();
    let mine = board.begin_scan(UID, T0);
    let theirs = board.begin_scan(UID + 1, T0);
    theirs.face_marker().mark(T0 + 100 * MS, None);
    assert!(!board.face_in_view(UID, T0 + 100 * MS + DELAY));
    assert!(board.face_in_view(UID + 1, T0 + 100 * MS + DELAY));
    drop((mine, theirs));
}

#[test]
fn test_lef2_face_bit_never_changes_the_scan_view() {
    let with = LockStateBoard::new();
    let without = LockStateBoard::new();
    let a = with.begin_scan(UID, T0);
    let b = without.begin_scan(UID, T0);
    a.face_marker().mark(T0 + 100 * MS, None);
    a.finish(ScanEnd::NotRecognized, Some(T0 + 900 * MS));
    b.finish(ScanEnd::NotRecognized, Some(T0 + 900 * MS));
    let mut at = T0;
    while at < T0 + FLOOR + 5_000 * MS {
        assert_eq!(with.view(UID, at), without.view(UID, at));
        at += 50 * MS;
    }
}

/// A capture whose inference start could not be read (`u64::MAX`) never panics and is never
/// revealed (plan evaluation F6).
#[test]
fn test_lef2_an_unreadable_start_is_never_revealed() {
    let board = LockStateBoard::new();
    let scan = board.begin_scan(UID, T0);
    scan.face_marker().mark(u64::MAX, Some(T0 + 500 * MS));
    for at in [T0, T0 + 500 * MS, T0 + FLOOR - 1] {
        assert!(!board.face_in_view(UID, at));
    }
    drop(scan);
}
