//! Contract of the base-off of saving modes (GitHub #743 Part 3b, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3b.3, §3b.5; test contract §3b.7 test 4; matrix
//! ITA50): a device whose active mode auto-saves and is not the plan's mode gets its base set
//! to black once at the alarm start (per-LED: black `UPDATELEDS` then `UPDATEMODE`;
//! mode-specific: `UPDATEMODE` with black colours), never when already black or when the
//! colour mode cannot be blackened.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use common::fixtures::{
    self, capture_g502, capture_legion, capture_receiver, capture_wooting, CAPTURE_LEGION_STATIC,
    G502_STATIC, LEGION_STATIC, STATIC_ONLY_STATIC,
};
use soos_lights::base::{base_off, BaseOff, BASE_COPY_FILE_NAME, BASE_OFF_SETTLE_MS};
use soos_lights::driver::{choose_plan, Plan};
use soos_lights::sdk::codec::{Controller, MODE_FLAG_AUTOMATIC_SAVE};

fn base_off_of(c: &Controller) -> Option<BaseOff> {
    base_off(c, &choose_plan(c))
}

/// ITA50/ITA54 (§3b.3, §3b.3a): the settle and the base copy name.
#[test]
fn test_ita50_base_off_constants() {
    assert_eq!(BASE_OFF_SETTLE_MS, 300);
    assert_eq!(BASE_COPY_FILE_NAME, "lights-base.json");
}

/// ITA50 (§3b.7 test 4): the Legion capture (active `Static` saving, per-LED, white) and the
/// synthetic `legion(4)` get a base-off: the active index, the mode as read, one black
/// `UPDATELEDS` of every LED.
#[test]
fn test_ita50_base_off_for_the_legion() {
    let c = capture_legion();
    assert_eq!(
        base_off_of(&c),
        Some(BaseOff {
            mode_index: CAPTURE_LEGION_STATIC,
            mode: c.modes[CAPTURE_LEGION_STATIC].clone(),
            black_leds: Some(c.leds.len()),
        })
    );
    let c = fixtures::legion(4);
    assert_eq!(
        base_off_of(&c),
        Some(BaseOff {
            mode_index: LEGION_STATIC,
            mode: c.modes[LEGION_STATIC].clone(),
            black_leds: Some(105),
        })
    );
}

/// ITA50 (§3b.7 test 4): no base-off for the G502, Wooting and receiver captures, the
/// synthetic `g502()` (non-saving `Static`), and an auto-saving `static_only` (the plan is on
/// the active mode: C11 steady, no base-off).
#[test]
fn test_ita50_no_base_off_without_a_saving_base() {
    for c in [
        capture_g502(),
        capture_wooting(),
        capture_receiver(),
        fixtures::g502(),
    ] {
        assert_eq!(
            base_off_of(&c),
            None,
            "{:?}",
            String::from_utf8_lossy(&c.name)
        );
    }
    let mut strip = fixtures::static_only();
    strip.modes[STATIC_ONLY_STATIC].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    assert!(matches!(
        choose_plan(&strip),
        Plan::ModeColor { mode_index, .. } if mode_index == STATIC_ONLY_STATIC
    ));
    assert_eq!(base_off_of(&strip), None);
}

/// ITA50 (§3b.7 test 4): a saving mode-specific active mode gets an `UPDATEMODE` with its
/// colours set to 0 and no `UPDATELEDS`; already black, it gets nothing.
#[test]
fn test_ita50_base_off_for_a_saving_mode_specific_base() {
    let mut c = fixtures::g502();
    c.modes[G502_STATIC].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    assert_ne!(c.modes[G502_STATIC].colors, [0]);
    let mut black = c.modes[G502_STATIC].clone();
    black.colors = vec![0; black.colors.len()];
    assert_eq!(
        base_off_of(&c),
        Some(BaseOff {
            mode_index: G502_STATIC,
            mode: black,
            black_leds: None,
        })
    );
    let mut already = c.clone();
    already.modes[G502_STATIC].colors = vec![0];
    assert_eq!(base_off_of(&already), None, "already black: no write");
}

/// ITA50 (§3b.7 test 4, §3b.5): a saving per-LED active mode already all black needs no
/// base-off (nothing to change).
#[test]
fn test_ita50_no_base_off_when_already_black() {
    let mut c = capture_legion();
    c.colors = vec![0; c.colors.len()];
    assert_eq!(base_off_of(&c), None);
    let mut c = capture_legion();
    c.colors = vec![0xFF00_0000; c.colors.len()];
    assert_eq!(base_off_of(&c), None, "only the low 24 bits count");
}

/// ITA50 (§3b.7 test 4): a saving active mode whose colour mode is NONE (or RANDOM) cannot
/// be blackened: no base-off (documented limit).
#[test]
fn test_ita50_no_base_off_for_none_or_random_color_mode() {
    for (active, color_mode) in [
        (0usize, fixtures::MODE_COLORS_NONE),
        (2, fixtures::MODE_COLORS_RANDOM),
    ] {
        let mut c = fixtures::legion(4);
        c.active_mode = active;
        assert_eq!(c.modes[active].color_mode, color_mode);
        c.modes[active].flags |= MODE_FLAG_AUTOMATIC_SAVE;
        assert_eq!(base_off_of(&c), None, "color mode {color_mode}");
    }
}

/// ITA50 (§3b.3): no base-off for a custom-mode or skipped plan, nor for an active mode index
/// out of range.
#[test]
fn test_ita50_no_base_off_for_custom_skip_or_bad_active_mode() {
    let mut c = fixtures::no_qualifying_mode();
    c.modes[0].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    assert_eq!(choose_plan(&c), Plan::CustomMode);
    assert_eq!(base_off_of(&c), None);
    let c = fixtures::legion(4);
    assert_eq!(base_off(&c, &Plan::Skip), None);
    assert_eq!(base_off(&c, &Plan::CustomMode), None);
    let mut c = fixtures::legion(4);
    c.active_mode = c.modes.len();
    assert_eq!(base_off_of(&c), None);
}
