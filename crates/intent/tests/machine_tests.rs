//! Contract of the deliberate-gesture state machine (GitHub #680, ADR 2026-12-12 "Deliberate Eye
//! Gesture as the Presence Intent Signal: Pure State Machine First", matrix DBI1 to DBI13).
//!
//! Frames are synthetic: a script of eye states, each held for a duration, sampled at a fixed
//! frame period. No camera, no model.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use proptest::prelude::*;
use soos_intent::{
    evaluate, FaceCheck, IntentFrame, IntentGesture, IntentMachine, IntentOutcome, PresenceIntent,
    RejectReason, SubjectTag, DOUBLE_BLINK_MAX_GAP_MS, DOUBLE_BLINK_MIN_GAP_MS, EYE_CLOSED_BELOW,
    EYE_OPEN_ABOVE, INTENT_WINDOW_MS, LONG_CLOSE_MAX_MS, LONG_CLOSE_MIN_MS, MAX_BURST_FRAMES,
    MAX_FRAME_GAP_MS,
};

const OWNER: FaceCheck = FaceCheck::Matched(SubjectTag(1));
const PERIOD_MS: u64 = 25;

#[derive(Clone, Copy, Debug)]
enum Eye {
    Open,
    Closed,
    Ambiguous,
    WinkLeft,
}

impl Eye {
    fn scores(self) -> (f32, f32) {
        match self {
            Eye::Open => (0.9, 0.92),
            Eye::Closed => (0.05, 0.08),
            Eye::Ambiguous => (0.45, 0.45),
            Eye::WinkLeft => (0.05, 0.9),
        }
    }
}

fn frame(t_ms: u64, face: FaceCheck, eye: Eye) -> IntentFrame {
    let (left_eye_open, right_eye_open) = eye.scores();
    IntentFrame {
        t_ms,
        face,
        left_eye_open,
        right_eye_open,
    }
}

/// Samples `script` (eye state, duration in ms) every `PERIOD_MS`, starting at t = 1000.
fn script(segments: &[(Eye, u64)]) -> Vec<IntentFrame> {
    let mut frames = Vec::new();
    let mut t = 1_000;
    for &(eye, duration) in segments {
        let end = t + duration;
        while t < end {
            frames.push(frame(t, OWNER, eye));
            t += PERIOD_MS;
        }
    }
    frames
}

fn run(gesture: IntentGesture, frames: &[IntentFrame]) -> IntentOutcome {
    evaluate(gesture, frames)
}

// ---- DBI1: the presence_intent configuration value -------------------------------------------

#[test]
fn test_dbi1_presence_intent_accepts_exactly_three_values() {
    assert_eq!(PresenceIntent::parse("none"), Ok(PresenceIntent::None));
    assert_eq!(
        PresenceIntent::parse("double_blink"),
        Ok(PresenceIntent::DoubleBlink)
    );
    assert_eq!(
        PresenceIntent::parse("long_close"),
        Ok(PresenceIntent::LongClose)
    );
    for bad in [
        "",
        "None",
        " none",
        "none ",
        "blink",
        "double-blink",
        "DOUBLE_BLINK",
        "wink",
        "long_closure",
    ] {
        assert!(PresenceIntent::parse(bad).is_err(), "{bad:?} is refused");
    }
}

#[test]
fn test_dbi1_presence_intent_default_is_none_and_maps_to_gestures() {
    assert_eq!(PresenceIntent::default(), PresenceIntent::None);
    assert_eq!(PresenceIntent::None.gesture(), None);
    assert_eq!(
        PresenceIntent::DoubleBlink.gesture(),
        Some(IntentGesture::DoubleBlink)
    );
    assert_eq!(
        PresenceIntent::LongClose.gesture(),
        Some(IntentGesture::LongClose)
    );
    for value in [
        PresenceIntent::None,
        PresenceIntent::DoubleBlink,
        PresenceIntent::LongClose,
    ] {
        assert_eq!(PresenceIntent::parse(value.as_str()), Ok(value));
    }
}

// ---- DBI2: one natural blink never confirms --------------------------------------------------

#[test]
fn test_dbi2_one_natural_blink_never_confirms() {
    for blink in [100, 200, 400] {
        let frames = script(&[(Eye::Open, 500), (Eye::Closed, blink), (Eye::Open, 1_500)]);
        assert_eq!(
            run(IntentGesture::DoubleBlink, &frames),
            IntentOutcome::Expired
        );
        assert_eq!(
            run(IntentGesture::LongClose, &frames),
            IntentOutcome::Expired
        );
    }
}

#[test]
fn test_dbi2_open_eyes_only_expire() {
    let frames = script(&[(Eye::Open, 2_000)]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Expired
    );
    assert_eq!(run(IntentGesture::DoubleBlink, &[]), IntentOutcome::Expired);
}

// ---- DBI3: a double blink inside the window confirms -----------------------------------------

#[test]
fn test_dbi3_double_blink_confirms() {
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 200),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Confirmed
    );
}

#[test]
fn test_dbi3_double_blink_confirms_only_when_the_eyes_reopen() {
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
    ]);
    let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
    for f in &frames {
        assert_eq!(machine.observe(f), IntentOutcome::Pending);
    }
    let reopen = frame(frames.last().unwrap().t_ms + PERIOD_MS, OWNER, Eye::Open);
    assert_eq!(machine.observe(&reopen), IntentOutcome::Confirmed);
    assert_eq!(machine.outcome(), IntentOutcome::Confirmed);
}

#[test]
fn test_dbi3_double_blink_is_not_a_long_close() {
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 200),
    ]);
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Expired
    );
}

// ---- DBI4: onset spacing bounds of the double blink ------------------------------------------

#[test]
fn test_dbi4_onsets_600_ms_apart_are_two_blinks() {
    assert_eq!(DOUBLE_BLINK_MAX_GAP_MS, 600);
    // Onsets at 1300 and 1900: exactly 600 ms apart.
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 200),
        (Eye::Open, 400),
        (Eye::Closed, 200),
        (Eye::Open, 300),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
    // One frame earlier (575 ms) confirms.
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 200),
        (Eye::Open, 375),
        (Eye::Closed, 200),
        (Eye::Open, 300),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Confirmed
    );
}

#[test]
fn test_dbi4_jitter_inside_one_blink_is_not_a_double_blink() {
    assert_eq!(DOUBLE_BLINK_MIN_GAP_MS, 150);
    // Model jitter: closed, one open frame, closed again 50 ms after the first onset.
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 25),
        (Eye::Open, 25),
        (Eye::Closed, 150),
        (Eye::Open, 1_000),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
}

#[test]
fn test_dbi4_jitter_keeps_the_first_onset() {
    // Jitter merged into the first blink, then a real second blink 300 ms after the first
    // onset: confirms (the merged onset keeps the first time).
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 25),
        (Eye::Open, 25),
        (Eye::Closed, 100),
        (Eye::Open, 150),
        (Eye::Closed, 100),
        (Eye::Open, 200),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Confirmed
    );
}

// ---- DBI5: the long closure ------------------------------------------------------------------

#[test]
fn test_dbi5_long_close_confirms_on_reopen() {
    let frames = script(&[(Eye::Open, 300), (Eye::Closed, 900), (Eye::Open, 200)]);
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Confirmed
    );
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
}

#[test]
fn test_dbi5_long_close_bounds() {
    assert_eq!(LONG_CLOSE_MIN_MS, 800);
    assert_eq!(LONG_CLOSE_MAX_MS, 2_000);
    // First to last closed frame: 775 ms (< 800).
    let short = script(&[(Eye::Open, 300), (Eye::Closed, 800), (Eye::Open, 200)]);
    assert_eq!(
        run(IntentGesture::LongClose, &short),
        IntentOutcome::Expired
    );
    // 800 ms exactly.
    let exact = script(&[(Eye::Open, 300), (Eye::Closed, 825), (Eye::Open, 200)]);
    assert_eq!(
        run(IntentGesture::LongClose, &exact),
        IntentOutcome::Confirmed
    );
    // Longer than 2 s never confirms.
    let long = script(&[(Eye::Open, 200), (Eye::Closed, 2_100), (Eye::Open, 200)]);
    assert_eq!(run(IntentGesture::LongClose, &long), IntentOutcome::Expired);
}

#[test]
fn test_dbi5_long_close_needs_the_reopen() {
    let frames = script(&[(Eye::Open, 300), (Eye::Closed, 1_500)]);
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Expired
    );
}

// ---- DBI6: identity change, no match and PAD failure never confirm --------------------------

fn double_blink_with(index: usize, face: FaceCheck) -> Vec<IntentFrame> {
    let mut frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 200),
    ]);
    frames[index].face = face;
    frames
}

#[test]
fn test_dbi6_subject_change_mid_gesture_rejects() {
    let frames = double_blink_with(15, FaceCheck::Matched(SubjectTag(2)));
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Rejected(RejectReason::SubjectChanged)
    );
}

#[test]
fn test_dbi6_unmatched_or_pad_failed_frame_rejects() {
    for index in [0, 12, 20, 31] {
        assert_eq!(
            run(
                IntentGesture::DoubleBlink,
                &double_blink_with(index, FaceCheck::NotMatched)
            ),
            IntentOutcome::Rejected(RejectReason::FaceNotMatched),
            "index {index}"
        );
        assert_eq!(
            run(
                IntentGesture::DoubleBlink,
                &double_blink_with(index, FaceCheck::PadFailed)
            ),
            IntentOutcome::Rejected(RejectReason::PadFailed),
            "index {index}"
        );
    }
}

#[test]
fn test_dbi6_long_close_across_a_pad_failure_rejects() {
    let mut frames = script(&[(Eye::Open, 300), (Eye::Closed, 900), (Eye::Open, 200)]);
    frames[20].face = FaceCheck::PadFailed;
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Rejected(RejectReason::PadFailed)
    );
}

// ---- DBI7: the window and the frame budget expire --------------------------------------------

#[test]
fn test_dbi7_window_expires() {
    assert_eq!(INTENT_WINDOW_MS, 3_000);
    // The second blink starts after the window: 3 s of open eyes, then a double blink.
    let frames = script(&[
        (Eye::Open, 2_800),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 200),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
}

#[test]
fn test_dbi7_frame_at_the_window_edge_still_counts() {
    // Last frame exactly 3000 ms after the first one confirms; 3001 expires.
    for (edge, expected) in [
        (3_000, IntentOutcome::Confirmed),
        (3_001, IntentOutcome::Expired),
    ] {
        let mut frames = script(&[
            (Eye::Open, 2_300),
            (Eye::Closed, 150),
            (Eye::Open, 200),
            (Eye::Closed, 150),
        ]);
        let first = frames[0].t_ms;
        let last = frames.last().unwrap().t_ms;
        // Pad with closed frames up to just before the edge, then one open frame at the edge.
        let mut t = last + 50;
        while t < first + edge {
            frames.push(frame(t, OWNER, Eye::Closed));
            t += 50;
        }
        frames.push(frame(first + edge, OWNER, Eye::Open));
        assert_eq!(
            run(IntentGesture::DoubleBlink, &frames),
            expected,
            "edge {edge}"
        );
    }
}

#[test]
fn test_dbi7_frame_budget_expires() {
    assert_eq!(MAX_BURST_FRAMES, 192);
    // 1 ms apart: 192 open frames, then a valid double blink would need more frames.
    let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
    let mut t = 0;
    for _ in 0..MAX_BURST_FRAMES {
        t += 1;
        assert_eq!(
            machine.observe(&frame(t, OWNER, Eye::Open)),
            IntentOutcome::Pending
        );
    }
    t += 1;
    assert_eq!(
        machine.observe(&frame(t, OWNER, Eye::Closed)),
        IntentOutcome::Expired
    );
}

// ---- DBI8: fail closed on invalid input ------------------------------------------------------

#[test]
fn test_dbi8_invalid_eye_scores_reject() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
        for (left, right) in [(bad, 0.9), (0.9, bad)] {
            let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
            let f = IntentFrame {
                t_ms: 5,
                face: OWNER,
                left_eye_open: left,
                right_eye_open: right,
            };
            assert_eq!(
                machine.observe(&f),
                IntentOutcome::Rejected(RejectReason::InvalidEyeScore)
            );
        }
    }
    // The bounds themselves are valid.
    let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
    let f = IntentFrame {
        t_ms: 5,
        face: OWNER,
        left_eye_open: 0.0,
        right_eye_open: 1.0,
    };
    assert_eq!(machine.observe(&f), IntentOutcome::Pending);
}

#[test]
fn test_dbi8_time_must_increase() {
    for second in [10, 9] {
        let mut machine = IntentMachine::new(IntentGesture::LongClose);
        assert_eq!(
            machine.observe(&frame(10, OWNER, Eye::Open)),
            IntentOutcome::Pending
        );
        assert_eq!(
            machine.observe(&frame(second, OWNER, Eye::Open)),
            IntentOutcome::Rejected(RejectReason::NonMonotonicTime)
        );
    }
}

#[test]
fn test_dbi8_frame_gap_rejects() {
    assert_eq!(MAX_FRAME_GAP_MS, 100);
    let mut machine = IntentMachine::new(IntentGesture::LongClose);
    machine.observe(&frame(10, OWNER, Eye::Open));
    assert_eq!(
        machine.observe(&frame(110, OWNER, Eye::Open)),
        IntentOutcome::Pending
    );
    assert_eq!(
        machine.observe(&frame(211, OWNER, Eye::Closed)),
        IntentOutcome::Rejected(RejectReason::FrameGap)
    );
}

#[test]
fn test_dbi8_gap_cannot_fake_a_long_close() {
    // Two natural blinks 900 ms apart with the open frames between them lost: rejected, never
    // read as one long closure.
    let mut machine = IntentMachine::new(IntentGesture::LongClose);
    machine.observe(&frame(0, OWNER, Eye::Open));
    machine.observe(&frame(25, OWNER, Eye::Closed));
    assert_eq!(
        machine.observe(&frame(925, OWNER, Eye::Closed)),
        IntentOutcome::Rejected(RejectReason::FrameGap)
    );
}

// ---- DBI9: closures need a prior open state, winks are not closures --------------------------

#[test]
fn test_dbi9_closure_before_any_open_state_does_not_count() {
    let frames = script(&[
        (Eye::Closed, 200),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 500),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
    // Waking up: eyes closed from the start for 1 s, then open.
    let frames = script(&[(Eye::Closed, 1_000), (Eye::Open, 500)]);
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Expired
    );
}

#[test]
fn test_dbi9_winks_are_not_closures() {
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::WinkLeft, 150),
        (Eye::Open, 200),
        (Eye::WinkLeft, 150),
        (Eye::Open, 300),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
    let frames = script(&[(Eye::Open, 300), (Eye::WinkLeft, 1_000), (Eye::Open, 300)]);
    assert_eq!(
        run(IntentGesture::LongClose, &frames),
        IntentOutcome::Expired
    );
}

// ---- DBI10: terminal outcomes are sticky -----------------------------------------------------

#[test]
fn test_dbi10_terminal_outcomes_are_sticky() {
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 150),
        (Eye::Open, 200),
        (Eye::Closed, 150),
        (Eye::Open, 100),
    ]);
    let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
    for f in &frames {
        machine.observe(f);
    }
    assert_eq!(machine.outcome(), IntentOutcome::Confirmed);
    let after = frames.last().unwrap().t_ms + 10;
    assert_eq!(
        machine.observe(&frame(after, FaceCheck::PadFailed, Eye::Open)),
        IntentOutcome::Confirmed
    );

    let mut machine = IntentMachine::new(IntentGesture::DoubleBlink);
    machine.observe(&frame(0, FaceCheck::PadFailed, Eye::Open));
    for f in &frames {
        assert_eq!(
            machine.observe(f),
            IntentOutcome::Rejected(RejectReason::PadFailed)
        );
    }
}

// ---- DBI12: no eye score in Debug ------------------------------------------------------------

#[test]
fn test_dbi12_debug_never_prints_eye_scores() {
    let f = IntentFrame {
        t_ms: 7,
        face: OWNER,
        left_eye_open: 0.123_456,
        right_eye_open: 0.654_321,
    };
    let text = format!("{f:?}");
    assert!(!text.contains("0.123"), "{text}");
    assert!(!text.contains("0.654"), "{text}");
    assert!(text.contains("redacted"), "{text}");
}

// ---- DBI13: hysteresis -----------------------------------------------------------------------

#[test]
fn test_dbi13_ambiguous_scores_keep_the_state() {
    // Closed, ambiguous, closed: one closure only.
    let frames = script(&[
        (Eye::Open, 300),
        (Eye::Closed, 100),
        (Eye::Ambiguous, 200),
        (Eye::Closed, 100),
        (Eye::Open, 500),
    ]);
    assert_eq!(
        run(IntentGesture::DoubleBlink, &frames),
        IntentOutcome::Expired
    );
    const { assert!(EYE_CLOSED_BELOW < EYE_OPEN_ABOVE) };
}

// ---- DBI11: property tests -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Closure onsets (first closed frame after an open state) at least 600 ms apart.
    SpacedOnsets,
    /// Every closure spans less than 800 ms from its first to its last closed frame.
    ShortClosures,
}

/// A burst of matched frames following `kinds` (0 open, 1 closed, 2 ambiguous), with frame gaps
/// in 1..=MAX_FRAME_GAP_MS and scores random inside each band. A closed request that would
/// break `rule` is downgraded (to ambiguous for an early onset, to open for a too long closure),
/// so the burst satisfies the rule by construction. The generator starts in the open state, so it
/// counts at least the closures the machine counts.
fn burst(gaps: &[u64], kinds: &[u8], noise: &[(f32, f32)], rule: Rule) -> Vec<IntentFrame> {
    let mut frames = Vec::new();
    let mut t = 0;
    let mut closed = false;
    let mut last_onset: Option<u64> = None;
    for (i, gap) in gaps.iter().enumerate() {
        t += gap;
        let mut kind = kinds[i % kinds.len()];
        if kind == 1 {
            if !closed {
                let early = rule == Rule::SpacedOnsets
                    && last_onset.is_some_and(|on| t - on < DOUBLE_BLINK_MAX_GAP_MS);
                if early {
                    kind = 2;
                } else {
                    last_onset = Some(t);
                    closed = true;
                }
            } else if rule == Rule::ShortClosures
                && last_onset.is_some_and(|on| t - on >= LONG_CLOSE_MIN_MS)
            {
                kind = 0;
            }
        }
        if kind == 0 {
            closed = false;
        }
        let (a, b) = noise[i % noise.len()];
        let (left, right) = match kind {
            1 => (a * (EYE_CLOSED_BELOW - 0.01), b * (EYE_CLOSED_BELOW - 0.01)),
            2 => (
                EYE_CLOSED_BELOW + a * (EYE_OPEN_ABOVE - EYE_CLOSED_BELOW),
                EYE_CLOSED_BELOW + b * (EYE_OPEN_ABOVE - EYE_CLOSED_BELOW),
            ),
            _ => (
                (EYE_OPEN_ABOVE + 0.01) + a * (0.99 - EYE_OPEN_ABOVE),
                (EYE_OPEN_ABOVE + 0.01) + b * (0.99 - EYE_OPEN_ABOVE),
            ),
        };
        frames.push(IntentFrame {
            t_ms: t,
            face: OWNER,
            left_eye_open: left,
            right_eye_open: right,
        });
    }
    frames
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// DBI11: at most one closure onset per 600 ms never confirms a double blink.
    #[test]
    fn prop_dbi11_spaced_closures_never_confirm_a_double_blink(
        gaps in prop::collection::vec(1u64..=MAX_FRAME_GAP_MS, 1..=MAX_BURST_FRAMES + 8),
        kinds in prop::collection::vec(0u8..3, 1..64),
        noise in prop::collection::vec((0.0f32..=1.0, 0.0f32..=1.0), 1..16),
    ) {
        let frames = burst(&gaps, &kinds, &noise, Rule::SpacedOnsets);
        prop_assert_ne!(evaluate(IntentGesture::DoubleBlink, &frames), IntentOutcome::Confirmed);
    }

    /// DBI11: closures shorter than the long-close minimum never confirm a long closure.
    #[test]
    fn prop_dbi11_short_closures_never_confirm_a_long_close(
        gaps in prop::collection::vec(1u64..=MAX_FRAME_GAP_MS, 1..=MAX_BURST_FRAMES + 8),
        kinds in prop::collection::vec(0u8..3, 1..64),
        noise in prop::collection::vec((0.0f32..=1.0, 0.0f32..=1.0), 1..16),
    ) {
        let frames = burst(&gaps, &kinds, &noise, Rule::ShortClosures);
        prop_assert_ne!(evaluate(IntentGesture::LongClose, &frames), IntentOutcome::Confirmed);
    }

    /// DBI11: any frame sequence terminates with a non-pending outcome and never panics.
    #[test]
    fn prop_dbi11_evaluate_is_total(
        raw in prop::collection::vec(
            (any::<u64>(), 0u8..4, any::<u64>(), any::<f32>(), any::<f32>()),
            0..256,
        ),
        double in any::<bool>(),
    ) {
        let frames: Vec<IntentFrame> = raw
            .iter()
            .map(|&(t_ms, kind, subject, left_eye_open, right_eye_open)| IntentFrame {
                t_ms,
                face: match kind {
                    0 => FaceCheck::NotMatched,
                    1 => FaceCheck::PadFailed,
                    _ => FaceCheck::Matched(SubjectTag(subject % 3)),
                },
                left_eye_open,
                right_eye_open,
            })
            .collect();
        let gesture = if double { IntentGesture::DoubleBlink } else { IntentGesture::LongClose };
        prop_assert!(!evaluate(gesture, &frames).is_pending());
    }

    /// DBI6: a frame of another subject anywhere in a burst never lets it confirm after it.
    #[test]
    fn prop_dbi6_identity_change_never_confirms(index in 0usize..33, other in 2u64..100) {
        let frames = double_blink_with(index, FaceCheck::Matched(SubjectTag(other)));
        prop_assert_eq!(
            evaluate(IntentGesture::DoubleBlink, &frames),
            IntentOutcome::Rejected(RejectReason::SubjectChanged)
        );
    }
}
