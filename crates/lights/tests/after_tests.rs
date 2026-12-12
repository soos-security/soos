//! Contract of the white after-state of devices OpenRGB cannot read (GitHub #743 Part 3b,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3b.1, §3b.4, §3b.5; test contract
//! §3b.7 tests 2 and 3 and the capture facts of §3b.0; matrix ITA51): OpenRGB 1.0rc3 reports an
//! unwritten controller as its active per-LED mode with every colour black; such a device is
//! restored to white in a non-saving per-LED mode (`LeftDark` when none exists), a readable
//! device to its snapshot. The four redacted host captures are regression fixtures.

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
    self, capture_g502, capture_legion, capture_receiver, capture_wooting, mode, CAPTURE_DIRECT,
    CAPTURE_LEGION_DIRECT, CAPTURE_LEGION_STATIC, CAPTURE_RECEIVER_OFF,
};
use soos_lights::after::{
    after_state, is_unreadable, snapshot_for_restore, AfterState, AFTER_WHITE,
};
use soos_lights::record::{snapshot, to_hex};
use soos_lights::sdk::codec::{
    encode_mode_record, CodecError, Controller, Led, MAX_LEDS, MODE_COLORS_PER_LED,
    MODE_FLAG_AUTOMATIC_SAVE, MODE_FLAG_HAS_BRIGHTNESS, MODE_FLAG_HAS_PER_LED_COLOR,
};

const MODE_COLORS_NONE: u32 = 0;

fn synthetic_part3() -> Vec<Controller> {
    vec![
        fixtures::legion(4),
        fixtures::legion(3),
        fixtures::g502(),
        fixtures::wooting(),
        fixtures::receiver(),
        fixtures::static_only(),
        fixtures::no_qualifying_mode(),
        fixtures::two_per_led_modes(),
    ]
}

// ---------------------------------------------------------------------------------------
// The captures (§3b.0 table)
// ---------------------------------------------------------------------------------------

/// ITA51 (§3b.0, §3b.7 fixtures): each redacted capture decodes with protocol 4 and carries
/// the facts of the host table; serial and location are empty.
#[test]
fn test_ita51_capture_facts() {
    let legion = capture_legion();
    assert_eq!(legion.name, b"Lenovo Legion 7 Gen 10");
    assert_eq!(legion.active_mode, CAPTURE_LEGION_STATIC);
    let static_mode = &legion.modes[CAPTURE_LEGION_STATIC];
    assert_eq!(static_mode.name, b"Static");
    assert_eq!(static_mode.flags, 0x2b0);
    assert_ne!(static_mode.flags & MODE_FLAG_AUTOMATIC_SAVE, 0);
    assert_eq!(static_mode.color_mode, MODE_COLORS_PER_LED);
    let direct = &legion.modes[CAPTURE_LEGION_DIRECT];
    assert_eq!(direct.name, b"Direct");
    assert_eq!(direct.flags & MODE_FLAG_AUTOMATIC_SAVE, 0);
    assert_eq!(direct.color_mode, MODE_COLORS_PER_LED);
    assert!(!legion.leds.is_empty());
    assert!(legion.colors.iter().all(|c| *c == 0x00FF_FFFF));

    let receiver = capture_receiver();
    assert_eq!(receiver.active_mode, CAPTURE_RECEIVER_OFF);
    assert_eq!(receiver.modes[CAPTURE_RECEIVER_OFF].name, b"Off");
    assert_eq!(
        receiver.modes[CAPTURE_RECEIVER_OFF].color_mode,
        MODE_COLORS_NONE
    );
    assert_eq!(receiver.leds.len(), 1);
    assert_eq!(receiver.colors, [0]);

    let g502 = capture_g502();
    assert_eq!(g502.name, b"G502 X PLUS");
    assert_eq!(g502.active_mode, CAPTURE_DIRECT);
    assert_eq!(g502.modes[CAPTURE_DIRECT].name, b"Direct");
    assert_eq!(g502.modes[CAPTURE_DIRECT].flags, 0x20);
    assert_eq!(g502.leds.len(), 8);
    assert!(g502.colors.iter().all(|c| *c == 0));

    let wooting = capture_wooting();
    assert_eq!(wooting.vendor, b"Wooting");
    assert_eq!(wooting.modes.len(), 1, "Direct is the only mode");
    assert_eq!(wooting.modes[0].name, b"Direct");
    assert_eq!(wooting.active_mode, 0);
    assert_eq!(wooting.leds.len(), 67);
    assert!(wooting.colors.iter().all(|c| *c == 0));

    for c in fixtures::captures() {
        assert!(c.serial.is_empty(), "redacted serial");
        assert!(c.location.is_empty(), "redacted location");
    }
}

// ---------------------------------------------------------------------------------------
// Test 2 — is_unreadable
// ---------------------------------------------------------------------------------------

/// ITA51 (§3b.7 test 2): the G502 and Wooting captures are unreadable (active per-LED mode,
/// LEDs, every colour black); the Legion and receiver captures and every Part 3 synthetic
/// fixture are not.
#[test]
fn test_ita51_is_unreadable_on_captures_and_fixtures() {
    assert!(is_unreadable(&capture_g502()));
    assert!(is_unreadable(&capture_wooting()));
    assert!(!is_unreadable(&capture_legion()));
    assert!(!is_unreadable(&capture_receiver()));
    for c in synthetic_part3() {
        assert!(!is_unreadable(&c), "{:?}", String::from_utf8_lossy(&c.name));
    }
}

/// ITA51 (§3b.7 test 2): one colour `0x0000_0001` makes a device readable; only the low 24
/// bits count, so colours `0xFF00_0000` are black.
#[test]
fn test_ita51_is_unreadable_uses_the_low_24_bits() {
    let mut c = capture_wooting();
    c.colors[3] = 0x0000_0001;
    assert!(!is_unreadable(&c));
    let mut c = capture_wooting();
    c.colors = vec![0xFF00_0000; c.colors.len()];
    assert!(is_unreadable(&c));
}

/// ITA51 (§3b.4): no LED, an active mode that is not per-LED (flag and colour mode), or an
/// active mode index out of range is never unreadable.
#[test]
fn test_ita51_is_unreadable_needs_leds_and_an_active_per_led_mode() {
    let mut c = capture_wooting();
    c.leds.clear();
    c.colors.clear();
    assert!(!is_unreadable(&c), "no LED");
    let mut c = capture_wooting();
    c.modes[0].flags &= !MODE_FLAG_HAS_PER_LED_COLOR;
    assert!(!is_unreadable(&c), "no per-LED flag");
    let mut c = capture_wooting();
    c.modes[0].color_mode = MODE_COLORS_NONE;
    assert!(!is_unreadable(&c), "not the per-LED colour mode");
    let mut c = capture_g502();
    c.active_mode = 1; // Off
    assert!(!is_unreadable(&c), "active Off");
    let mut c = capture_wooting();
    c.active_mode = 7;
    assert!(!is_unreadable(&c), "active mode out of range");
    let mut c = capture_wooting();
    c.colors.clear();
    assert!(is_unreadable(&c), "an empty colour list counts as black");
}

// ---------------------------------------------------------------------------------------
// Test 3 — after_state and snapshot_for_restore
// ---------------------------------------------------------------------------------------

/// The expected white entry of a device: same identities, the white mode as reported (with
/// its brightness at the maximum when it has one), every LED white.
fn white_entry(c: &Controller, mode_index: usize) -> soos_lights::record::RecordDevice {
    let snap = snapshot(c, 4).unwrap();
    let mut m = c.modes[mode_index].clone();
    if m.flags & MODE_FLAG_HAS_BRIGHTNESS != 0 {
        m.brightness = m.brightness_max;
    }
    soos_lights::record::RecordDevice {
        id: snap.id,
        id_stable: snap.id_stable,
        mode_index: u32::try_from(mode_index).unwrap(),
        mode: to_hex(&encode_mode_record(&m, 4).unwrap()),
        colors: vec![AFTER_WHITE; c.leds.len()],
    }
}

/// ITA51 (§3b.7 test 3): G502 and Wooting → `White` at `Direct`, every LED `AFTER_WHITE`,
/// the mode without `AUTOMATIC_SAVE`; never black.
#[test]
fn test_ita51_unreadable_captures_restore_white_at_direct() {
    assert_eq!(AFTER_WHITE, 0x00FF_FFFF);
    for c in [capture_g502(), capture_wooting()] {
        let expected = AfterState::White {
            mode_index: CAPTURE_DIRECT,
        };
        assert_eq!(after_state(&c), expected);
        let (entry, state) = snapshot_for_restore(&c, 4).unwrap();
        assert_eq!(state, expected);
        assert_eq!(entry, white_entry(&c, CAPTURE_DIRECT));
        assert_eq!(entry.colors.len(), c.leds.len());
        assert!(entry.colors.iter().all(|x| *x == 0x00FF_FFFF));
        assert_eq!(c.modes[CAPTURE_DIRECT].flags & MODE_FLAG_AUTOMATIC_SAVE, 0);
    }
}

/// ITA51 (§3b.7 test 3): the Legion and receiver captures are readable → `Current`, entry
/// equal to `snapshot` (the Legion's real `Static` white base, the receiver's `Off`).
#[test]
fn test_ita51_readable_captures_restore_current() {
    for c in [capture_legion(), capture_receiver()] {
        assert_eq!(after_state(&c), AfterState::Current);
        let (entry, state) = snapshot_for_restore(&c, 4).unwrap();
        assert_eq!(state, AfterState::Current);
        assert_eq!(entry, snapshot(&c, 4).unwrap());
    }
    for c in synthetic_part3() {
        assert_eq!(after_state(&c), AfterState::Current);
    }
}

/// ITA51 (§3b.4): the white mode is chosen by flags among the non-saving per-LED modes:
/// when the first per-LED mode saves and the second does not, `White` is at the second.
#[test]
fn test_ita51_white_mode_skips_a_saving_per_led_mode() {
    let mut c = capture_wooting();
    c.modes[0].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    c.modes.push(mode(
        "Custom",
        MODE_FLAG_HAS_PER_LED_COLOR,
        MODE_COLORS_PER_LED,
    ));
    assert_eq!(after_state(&c), AfterState::White { mode_index: 1 });
    let (entry, _) = snapshot_for_restore(&c, 4).unwrap();
    assert_eq!(entry, white_entry(&c, 1));
}

/// ITA51 (§3b.4, §3b.5): a Legion read with a black base (saving per-LED `Static`, all
/// black) is unreadable; its white mode is the non-saving `Direct`, with the brightness set
/// to `brightness_max`.
#[test]
fn test_ita51_white_mode_brightness_at_maximum() {
    let mut c = capture_legion();
    c.colors = vec![0; c.colors.len()];
    c.modes[CAPTURE_LEGION_DIRECT].brightness = 3;
    assert!(is_unreadable(&c));
    assert_eq!(
        after_state(&c),
        AfterState::White {
            mode_index: CAPTURE_LEGION_DIRECT
        }
    );
    let (entry, _) = snapshot_for_restore(&c, 4).unwrap();
    assert_eq!(entry, white_entry(&c, CAPTURE_LEGION_DIRECT));
    let m = soos_lights::sdk::codec::parse_mode_record(
        &soos_lights::record::from_hex(&entry.mode).unwrap(),
        4,
    )
    .unwrap();
    assert_eq!(m.brightness, m.brightness_max);
    assert_eq!(m.brightness, 9);
}

/// ITA51 (§3b.4): with only a saving per-LED mode, the device is `LeftDark` and its entry is
/// the snapshot as read (the strobe-off frame).
#[test]
fn test_ita51_only_saving_per_led_mode_is_left_dark() {
    let mut c = capture_wooting();
    c.modes[0].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    assert_eq!(after_state(&c), AfterState::LeftDark);
    let (entry, state) = snapshot_for_restore(&c, 4).unwrap();
    assert_eq!(state, AfterState::LeftDark);
    assert_eq!(entry, snapshot(&c, 4).unwrap());
}

/// ITA51 (§3b.10): the white colour vector is bounded by `MAX_LEDS`.
#[test]
fn test_ita51_white_entry_bounded_by_max_leds() {
    let mut c = capture_wooting();
    c.leds = (0..=MAX_LEDS)
        .map(|i| Led {
            name: b"K".to_vec(),
            value: u32::try_from(i).unwrap(),
        })
        .collect();
    c.colors = Vec::new();
    assert!(is_unreadable(&c));
    assert_eq!(snapshot_for_restore(&c, 4).err(), Some(CodecError::Bound));
}
