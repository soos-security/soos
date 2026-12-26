//! Contract tests of the widget animation state machine (GitHub #401; matrix LKA3, LKA8;
//! spec §2.2, §9 R2/R9/R10, §10 R2-1), carried from the ring and the star to the curtain and the
//! banner (GitHub #1008; matrix LDE9).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_lock_eyes::design::Design;
use soos_lock_widget::scene::{
    drawn, FrameSpec, Line, Scene, LIGHT_BLINK, LIGHT_REST, LIGHT_RISE, LIGHT_SHUT,
};
use soos_lockstatus::format::{
    AWAITING_INTENT_TEXT, NOT_RECOGNIZED_TEXT, REMOTE_VIEW_TEXT, SCANNING_TEXT,
};
use soos_lockstatus::motion::{
    MotionPrefs, AMBIENT_REPAINT_MS, PENDING_LOOP_MAX_MS, T_MEDIUM_MS, T_PENDING_MS, T_SHORT_MS,
};
use soos_lockstatus::view::{LockView, ViewState};

const FULL: MotionPrefs = MotionPrefs { reduced: false };
const REDUCED: MotionPrefs = MotionPrefs { reduced: true };

fn v(state: ViewState, sequence: u64) -> LockView {
    LockView {
        state,
        sequence,
        remote_view: false,
    }
}

/// What moves in a frame, at the still picture of `label`.
fn assert_still(f: &FrameSpec, levels: [f32; 6], refusal: f32, line: Line, what: &str) {
    assert_eq!(f.levels, levels, "{what}");
    assert_eq!(f.refusal, refusal, "{what}");
    assert_eq!(f.line, line, "{what}");
    assert!(!f.animating, "{what}");
}

#[test]
fn test_lka8_new_scene_is_idle_and_settled() {
    let f = Scene::new(FULL, 1000).frame(1000);
    assert_still(
        &f,
        LIGHT_REST,
        0.0,
        Line::Rest,
        "idle draws no further frame",
    );
    assert_eq!((f.label, f.fade), ("", 1.0));
}

/// The eyes are a JavaScript core: this program shows the banner for them, and only for them.
#[test]
fn test_lde9_the_eyes_are_the_banner_here() {
    assert_eq!(drawn(Design::Eyes), Design::Banner);
    for design in [Design::Curtain, Design::Banner, Design::Off] {
        assert_eq!(drawn(design), design);
    }
}

#[test]
fn test_lka8_label_is_in_the_first_frame() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::Scanning, 1), 100);
    assert_eq!(s.frame(100).label, SCANNING_TEXT);
    assert_eq!(s.frame(100).from_label, "");
    s.update(v(ViewState::NotRecognized, 2), 3340);
    assert_eq!(s.frame(3340).label, NOT_RECOGNIZED_TEXT);
    assert_eq!(s.frame(3340).from_label, SCANNING_TEXT);
    s.update(v(ViewState::Idle, 2), 6340);
    assert_eq!(s.frame(6340).label, "");
}

#[test]
fn test_lde9_a_change_settles_over_its_token_from_what_is_shown() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::NotRecognized, 2), 1000);
    let f = s.frame(1000);
    assert_eq!((f.levels, f.refusal, f.fade), (LIGHT_REST, 0.0, 0.0));
    assert_eq!(f.line, Line::Warn, "the line changes at once");
    assert!(f.animating);
    let half = s.frame(1000 + T_MEDIUM_MS / 2);
    assert!((half.refusal - 0.75).abs() < 0.01, "{}", half.refusal);
    assert!(half.levels[0] < LIGHT_REST[0] && half.levels[0] > LIGHT_SHUT);
    assert_eq!(s.frame(1000 + T_SHORT_MS).fade, 0.5, "the old words left");
    let settled = s.frame(1000 + T_MEDIUM_MS);
    assert_eq!((settled.levels, settled.refusal), ([LIGHT_SHUT; 6], 1.0));
    let end = s.frame(1000 + 2 * T_SHORT_MS);
    assert_still(&end, [LIGHT_SHUT; 6], 1.0, Line::Warn, "settled");
    // Back to idle in the middle of the change: from there, not from the end of it.
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::NotRecognized, 2), 0);
    let shown = s.frame(100);
    s.update(v(ViewState::Idle, 2), 100);
    assert_eq!(s.frame(100).levels, shown.levels);
    assert_eq!(s.frame(100).refusal, shown.refusal);
}

/// Scanning: one wave per two beats, the centre first, each place up by LIGHT_RISE and back.
#[test]
fn test_lde9_the_light_rises_in_a_wave_from_the_centre() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::Scanning, 1), 0);
    let peak = |place: usize| (5 - place as u64) * 110 + 480;
    for beat in [0, 2] {
        for (place, rest) in LIGHT_REST.iter().enumerate() {
            let f = s.frame(beat * T_PENDING_MS + peak(place));
            assert!(
                (f.levels[place] - rest - LIGHT_RISE).abs() < 0.001,
                "beat {beat} place {place}: {:?}",
                f.levels
            );
        }
        // At the peak of the centre the outside still rests or barely moves.
        let f = s.frame(beat * T_PENDING_MS + peak(5));
        assert!(f.levels[0] < LIGHT_REST[0] + 0.01, "{:?}", f.levels);
    }
    for t in [2000, 2399, 4500, PENDING_LOOP_MAX_MS] {
        assert_eq!(s.frame(t).levels, LIGHT_REST, "{t}");
    }
}

/// The line of the banner goes from end to end, one way per beat, and is back at the end.
#[test]
fn test_lde9_the_line_travels() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::Scanning, 1), 0);
    let at = |t: u64| match s.frame(t).line {
        Line::Travel(x) => x,
        other => panic!("{t}: {other:?}"),
    };
    assert_eq!(at(0), 0.0);
    assert!((at(T_PENDING_MS / 2) - 0.5).abs() < 0.001);
    assert!((at(T_PENDING_MS) - 1.0).abs() < 0.001);
    assert!(at(2 * T_PENDING_MS) < 0.001);
    assert_eq!(at(PENDING_LOOP_MAX_MS), 0.0);
}

#[test]
fn test_lka8_pending_loop_is_bounded_per_scan() {
    for state in [ViewState::Scanning, ViewState::AwaitingIntent] {
        let mut s = Scene::new(FULL, 0);
        s.update(v(state, 1), 0);
        assert_eq!(PENDING_LOOP_MAX_MS, 4 * T_PENDING_MS);
        for t in (0..PENDING_LOOP_MAX_MS).step_by(37) {
            assert!(s.frame(t).animating, "{t}");
        }
        let words = s.frame(0).label;
        let rest = s.frame(PENDING_LOOP_MAX_MS);
        assert!(
            !rest.animating,
            "nothing moves after 4.8 s even while scanning"
        );
        assert_eq!(rest.label, words, "the words still say it");
        assert_eq!(s.frame(9000), rest);
    }
}

/// Presence failing repeatedly: no jump of the light or of the red, whatever the timing, and
/// rest at the end.
#[test]
fn test_lka8_presence_cadence_never_jumps() {
    let mut s = Scene::new(FULL, 0);
    let mut events = Vec::new();
    let mut start = 0u64;
    // Another scan first, seen while the light of this one is at its highest.
    events.push((0, v(ViewState::Scanning, 101)));
    events.push((700, v(ViewState::Scanning, 102)));
    start += 3000;
    for k in 0..7u64 {
        let seen = start + if k % 2 == 0 { 0 } else { 500 };
        let state = if k % 3 == 2 {
            ViewState::AwaitingIntent
        } else {
            ViewState::Scanning
        };
        events.push((seen, v(state, 2 * k + 1)));
        events.push((start + 3240, v(ViewState::NotRecognized, 2 * k + 2)));
        start += 4240;
    }
    let end = start + 6000;
    // The steepest step: half a blink crosses LIGHT_BLINK - LIGHT_SHUT in 200 ms (sine), a change of
    // state crosses at most the highest wave down to LIGHT_SHUT in T_MEDIUM_MS (ease out).
    let frame = AMBIENT_REPAINT_MS as f32;
    let first = 1.0 - (1.0 - frame / T_MEDIUM_MS as f32).powi(2);
    let highest = LIGHT_REST[0] + LIGHT_RISE;
    let level_step = ((LIGHT_BLINK - LIGHT_SHUT) * 1.58 * frame / 200.0)
        .max((highest - LIGHT_SHUT) * first)
        + 0.001;
    assert!(level_step < 0.2, "far below a jump");
    let red_step = first;
    let (mut next, mut t) = (0, 0);
    let mut previous = s.frame(0);
    while t <= end {
        while next < events.len() && events[next].0 <= t {
            s.update(events[next].1, events[next].0);
            next += 1;
        }
        let f = s.frame(t);
        for place in 0..6 {
            let step = (f.levels[place] - previous.levels[place]).abs();
            assert!(step <= level_step, "jump at {t}, place {place}: {step}");
            assert!((0.0..=1.0).contains(&f.levels[place]));
        }
        assert!(
            (f.refusal - previous.refusal).abs() <= red_step + 0.001,
            "{t}"
        );
        previous = f;
        t += AMBIENT_REPAINT_MS;
    }
    assert!(!s.frame(end).animating);
}

#[test]
fn test_lka8_reduced_motion_settles_at_once() {
    let mut s = Scene::new(REDUCED, 0);
    for (state, levels, refusal, line, words) in [
        (
            ViewState::Scanning,
            LIGHT_REST,
            0.0,
            Line::Travel(0.0),
            SCANNING_TEXT,
        ),
        (
            ViewState::AwaitingIntent,
            [LIGHT_BLINK; 6],
            0.0,
            Line::Blink(1.0),
            AWAITING_INTENT_TEXT,
        ),
        (
            ViewState::NotRecognized,
            [LIGHT_SHUT; 6],
            1.0,
            Line::Warn,
            NOT_RECOGNIZED_TEXT,
        ),
        (ViewState::Idle, LIGHT_REST, 0.0, Line::Rest, ""),
    ] {
        s.update(v(state, 1), 100);
        for t in (100..PENDING_LOOP_MAX_MS + 200).step_by(97) {
            let f = s.frame(t);
            assert_still(&f, levels, refusal, line, words);
            assert_eq!((f.label, f.fade), (words, 1.0));
        }
    }
}

#[test]
fn test_lka3_unavailable_draws_exactly_like_idle() {
    let mut a = Scene::new(FULL, 0);
    let mut b = Scene::new(FULL, 0);
    for (t, view) in [
        (100, v(ViewState::Scanning, 1)),
        (3340, v(ViewState::NotRecognized, 2)),
    ] {
        a.update(view, t);
        b.update(view, t);
    }
    a.update(LockView::UNAVAILABLE, 7000);
    b.update(v(ViewState::Idle, 2), 7000);
    for t in (7000..9000).step_by(11) {
        assert_eq!(a.frame(t), b.frame(t), "{t}");
    }
    // A different idle sequence is no new state either.
    b.update(v(ViewState::Idle, 9), 9100);
    a.update(v(ViewState::Idle, 3), 9100);
    assert_eq!(a.frame(9100), b.frame(9100));
    assert!(!a.frame(9100).animating);
}

#[test]
fn test_lka8_unchanged_view_is_a_no_op_and_clock_skew_is_safe() {
    let mut s = Scene::new(FULL, 5000);
    s.update(v(ViewState::Scanning, 1), 5000);
    let before = s.frame(5600);
    s.update(v(ViewState::Scanning, 1), 5500);
    assert_eq!(s.frame(5600), before);
    // Frames asked for before the last update never panic and stay in range.
    for t in [0, u64::MAX] {
        let f = s.frame(t);
        assert!(f.levels.iter().all(|l| (0.0..=1.0).contains(l)), "{t}");
        assert!((0.0..=1.0).contains(&f.fade));
    }
}

#[test]
fn test_lka8_scan_seen_again_after_a_transient_error_keeps_its_start() {
    // A transient poll error reads Idle, as does the daemon's neutral answer (sequence 0); then
    // the same scan (same sequence) is seen again.
    for between in [LockView::UNAVAILABLE, v(ViewState::Idle, 0)] {
        let mut s = Scene::new(FULL, 0);
        s.update(v(ViewState::Scanning, 1), 0);
        s.update(between, 4000);
        s.update(v(ViewState::Scanning, 1), 4400);
        for t in (PENDING_LOOP_MAX_MS..PENDING_LOOP_MAX_MS + 6000).step_by(13) {
            let f = s.frame(t);
            assert_still(
                &f,
                LIGHT_REST,
                0.0,
                Line::Travel(0.0),
                "the scan had its beats",
            );
        }
        // A new scan (new sequence) moves again.
        s.update(v(ViewState::NotRecognized, 2), 12_000);
        s.update(v(ViewState::Scanning, 3), 13_000);
        assert!(s.frame(13_600).animating);
    }
}

#[test]
fn test_lka8_daemon_restart_epoch_moves_a_reused_sequence() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::Scanning, 1), 0);
    s.update(v(ViewState::NotRecognized, 2), 3240);
    // The daemon restarts: its counter starts again, and the same numbers recur.
    s.update(v(ViewState::Idle, 0), 8000);
    s.update(v(ViewState::Scanning, 1), 9000);
    assert!(
        s.frame(9000 + T_MEDIUM_MS + 100).animating,
        "a scan of the new epoch moves"
    );
}

/// RVI6 (GitHub #763): the remote view line follows the polled flag at once, alone (no motion, no
/// change of the design or of the words), on every scan state, also under reduced motion; an
/// unavailable poll clears it.
#[test]
fn test_rvi_scene_shows_the_remote_view_line() {
    for prefs in [FULL, REDUCED] {
        let mut scene = Scene::new(prefs, 0);
        let idle = scene.frame(0);
        assert_eq!(idle.remote_label, "");
        let remote = |state, sequence| LockView {
            remote_view: true,
            ..v(state, sequence)
        };
        scene.update(remote(ViewState::Idle, 2), 100);
        let f = scene.frame(100);
        assert_eq!(f.remote_label, REMOTE_VIEW_TEXT);
        assert_eq!(
            FrameSpec {
                remote_label: "",
                ..f
            },
            idle,
            "the line alone never animates"
        );

        // The words come and go at once around a notice that the banner itself was showing.
        scene.update(remote(ViewState::NotRecognized, 3), 200);
        let f = scene.frame(200);
        assert_eq!(
            (f.remote_label, f.label, f.fade),
            (REMOTE_VIEW_TEXT, NOT_RECOGNIZED_TEXT, 1.0)
        );

        // The flag clears while the scan state stays the same.
        scene.update(v(ViewState::NotRecognized, 3), 300);
        assert_eq!(scene.frame(300).remote_label, "");
        assert_eq!(scene.frame(300).label, NOT_RECOGNIZED_TEXT);

        scene.update(remote(ViewState::Scanning, 4), 400);
        assert_eq!(scene.frame(400).remote_label, REMOTE_VIEW_TEXT);
        assert_eq!(scene.frame(400).label, SCANNING_TEXT);
        scene.update(LockView::UNAVAILABLE, 500);
        assert_eq!(scene.frame(500).remote_label, "");
    }
}

/// DBI22 (GitHub #680): the intent prompt has its own words and its own movement, never the one of
/// Scanning; the wait shares the beats of the scan it belongs to.
#[test]
fn test_dbi22_intent_prompt_has_its_own_movement() {
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::AwaitingIntent, 1), 0);
    assert_eq!(s.frame(0).label, AWAITING_INTENT_TEXT);
    // The light of every band goes down twice together in the odd beats.
    for t in [
        T_PENDING_MS + 200,
        T_PENDING_MS + 600,
        3 * T_PENDING_MS + 200,
    ] {
        assert!(
            s.frame(t)
                .levels
                .iter()
                .all(|l| (l - LIGHT_SHUT).abs() < 0.001),
            "{t}"
        );
    }
    for t in [T_PENDING_MS - 1, T_PENDING_MS + 400, T_PENDING_MS + 900] {
        assert!(
            s.frame(t)
                .levels
                .iter()
                .all(|l| (l - LIGHT_BLINK).abs() < 0.001),
            "{t}"
        );
    }
    // The two segments close twice in every beat.
    for beat in 0..4 {
        for t in [200, 600] {
            let line = s.frame(beat * T_PENDING_MS + t).line;
            assert!(
                matches!(line, Line::Blink(open) if open < 0.001),
                "{beat} {t}: {line:?}"
            );
        }
        assert_eq!(s.frame(beat * T_PENDING_MS + 900).line, Line::Blink(1.0));
    }
    // The same scan that starts to wait for the gesture gets no second round of beats.
    let mut s = Scene::new(FULL, 0);
    s.update(v(ViewState::Scanning, 1), 0);
    s.update(v(ViewState::AwaitingIntent, 1), 3000);
    assert!(s.frame(PENDING_LOOP_MAX_MS - 1).animating);
    assert!(!s.frame(PENDING_LOOP_MAX_MS).animating);
}
