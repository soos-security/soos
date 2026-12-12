//! Synthetic controller descriptions modelled on the OpenRGB 1.0rc3 drivers of the owner's
//! devices (spec §3.0, §3.11 test 1): the Lenovo Legion 7 Gen 10 `048d:c197`
//! (`RGBController_Lenovo_Gen7_8.cpp`: Static and Direct are both per-LED, brightness 0..9,
//! zones Keyboard (matrix), Neon, Logo, Vents), a Logitech G502 X PLUS (Direct per-LED, Static
//! mode-specific), a Wooting 60HE v2 (Direct only, matrix) and a Lightspeed receiver (no LED).
//! The captured fixtures of the owner's server (Part 3b §3b.0, redacted: serial and location
//! empty) are loaded by [`capture_legion`], [`capture_receiver`], [`capture_g502`] and
//! [`capture_wooting`] from `tests/fixtures/openrgb-1.0rc3/` (bytes never edited).

use soos_lights::sdk::codec::{
    parse_controller, Controller, Led, Matrix, Mode, Segment, Zone, MODE_COLORS_MODE_SPECIFIC,
    MODE_COLORS_PER_LED, MODE_FLAG_AUTOMATIC_SAVE, MODE_FLAG_HAS_BRIGHTNESS,
    MODE_FLAG_HAS_MODE_SPECIFIC_COLOR, MODE_FLAG_HAS_PER_LED_COLOR,
};

pub const MODE_FLAG_HAS_SPEED: u32 = 1 << 0;
pub const MODE_FLAG_HAS_DIRECTION_LR: u32 = 1 << 1;
pub const MODE_FLAG_HAS_RANDOM_COLOR: u32 = 1 << 7;
pub const MODE_COLORS_NONE: u32 = 0;
pub const MODE_COLORS_RANDOM: u32 = 3;
pub const ZONE_TYPE_SINGLE: i32 = 0;
pub const ZONE_TYPE_LINEAR: i32 = 1;
pub const ZONE_TYPE_MATRIX: i32 = 2;
pub const DEVICE_TYPE_MOUSE: i32 = 2;
pub const DEVICE_TYPE_KEYBOARD: i32 = 5;
pub const DEVICE_TYPE_UNKNOWN: i32 = 99;

/// Index of `Static` in [`legion`].
pub const LEGION_STATIC: usize = 3;
/// Index of `Direct` in [`legion`].
pub const LEGION_DIRECT: usize = 5;
/// Index of `Direct` in [`g502`].
pub const G502_DIRECT: usize = 1;
/// Index of `Static` in [`g502`].
pub const G502_STATIC: usize = 2;
/// Index of `Static` in [`static_only`].
pub const STATIC_ONLY_STATIC: usize = 1;

/// Index of `Static` (auto-saving, per-LED, active) in [`capture_legion`].
pub const CAPTURE_LEGION_STATIC: usize = 10;
/// Index of `Direct` (non-saving, per-LED) in [`capture_legion`].
pub const CAPTURE_LEGION_DIRECT: usize = 12;
/// Index of `Off` (active) in [`capture_receiver`].
pub const CAPTURE_RECEIVER_OFF: usize = 0;
/// Index of `Direct` in [`capture_receiver`].
pub const CAPTURE_RECEIVER_DIRECT: usize = 1;
/// Index of `Direct` (active) in [`capture_g502`] and [`capture_wooting`].
pub const CAPTURE_DIRECT: usize = 0;

const CAPTURE_0: &[u8] = include_bytes!("../fixtures/openrgb-1.0rc3/controller-0-v4.bin");
const CAPTURE_1: &[u8] = include_bytes!("../fixtures/openrgb-1.0rc3/controller-1-v4.bin");
const CAPTURE_2: &[u8] = include_bytes!("../fixtures/openrgb-1.0rc3/controller-2-v4.bin");
const CAPTURE_3: &[u8] = include_bytes!("../fixtures/openrgb-1.0rc3/controller-3-v4.bin");

/// Capture 0: the Lenovo Legion 7 Gen 10 (`Static` auto-saving active, all white).
pub fn capture_legion() -> Controller {
    parse_controller(CAPTURE_0, 4).unwrap()
}

/// Capture 1: the Logitech Lightspeed receiver (`Off` active, 1 LED).
pub fn capture_receiver() -> Controller {
    parse_controller(CAPTURE_1, 4).unwrap()
}

/// Capture 2: the G502 X PLUS (`Direct` active, 8 LEDs all black: unreadable).
pub fn capture_g502() -> Controller {
    parse_controller(CAPTURE_2, 4).unwrap()
}

/// Capture 3: the Wooting 60HE v2 (`Direct` only, 67 LEDs all black: unreadable).
pub fn capture_wooting() -> Controller {
    parse_controller(CAPTURE_3, 4).unwrap()
}

/// The four captures in server order (Legion, receiver, G502, Wooting).
pub fn captures() -> Vec<Controller> {
    vec![
        capture_legion(),
        capture_receiver(),
        capture_g502(),
        capture_wooting(),
    ]
}

pub fn mode(name: &str, flags: u32, color_mode: u32) -> Mode {
    Mode {
        name: name.as_bytes().to_vec(),
        value: 0,
        flags,
        color_mode,
        ..Mode::default()
    }
}

fn leds(prefix: &str, n: usize) -> Vec<Led> {
    (0..n)
        .map(|i| Led {
            name: format!("{prefix} {i}").into_bytes(),
            value: u32::try_from(i).unwrap(),
        })
        .collect()
}

fn colors(n: usize, seed: u32) -> Vec<u32> {
    (0..n)
        .map(|i| {
            seed.wrapping_add(u32::try_from(i).unwrap().wrapping_mul(0x0001_0203)) & 0x00FF_FFFF
        })
        .collect()
}

fn linear(name: &str, n: u32) -> Zone {
    Zone {
        name: name.as_bytes().to_vec(),
        zone_type: ZONE_TYPE_LINEAR,
        leds_min: n,
        leds_max: n,
        leds_count: n,
        matrix: None,
        segments: Vec::new(),
    }
}

/// The Legion-like device: 13 modes like the Gen 7/8 driver (shortened to 6), Static active,
/// Direct last; Keyboard 6×22 matrix with 96 keys, Neon 4 (one segment in v4), Logo 1,
/// Vents 4.
pub fn legion(protocol: u32) -> Controller {
    let rich = |name: &str, color_mode: u32| Mode {
        value: 1,
        speed_min: 1,
        speed_max: 4,
        speed: 2,
        brightness_min: 0,
        brightness_max: 9,
        brightness: 5,
        colors_min: 0,
        colors_max: 4,
        ..mode(
            name,
            MODE_FLAG_HAS_SPEED
                | MODE_FLAG_HAS_DIRECTION_LR
                | MODE_FLAG_HAS_BRIGHTNESS
                | MODE_FLAG_HAS_RANDOM_COLOR,
            color_mode,
        )
    };
    let static_mode = Mode {
        value: 0x0B,
        brightness_min: 0,
        brightness_max: 9,
        brightness: 5,
        ..mode(
            "Static",
            MODE_FLAG_HAS_PER_LED_COLOR
                | MODE_FLAG_HAS_RANDOM_COLOR
                | MODE_FLAG_HAS_BRIGHTNESS
                | MODE_FLAG_AUTOMATIC_SAVE,
            MODE_COLORS_PER_LED,
        )
    };
    let direct = Mode {
        value: 0x0E,
        brightness_min: 0,
        brightness_max: 9,
        brightness: 5,
        ..mode(
            "Direct",
            MODE_FLAG_HAS_PER_LED_COLOR | MODE_FLAG_HAS_BRIGHTNESS,
            MODE_COLORS_PER_LED,
        )
    };
    let mut cells = Vec::new();
    for row in 0..6u32 {
        for col in 0..22u32 {
            let i = row * 22 + col;
            cells.push(if i < 96 { i } else { 0xFFFF_FFFF });
        }
    }
    let keyboard = Zone {
        name: b"Keyboard".to_vec(),
        zone_type: ZONE_TYPE_MATRIX,
        leds_min: 96,
        leds_max: 96,
        leds_count: 96,
        matrix: Some(Matrix {
            height: 6,
            width: 22,
            cells,
        }),
        segments: Vec::new(),
    };
    let mut neon = linear("Neon", 4);
    if protocol >= 4 {
        neon.segments.push(Segment {
            name: b"Neon Strip".to_vec(),
            segment_type: ZONE_TYPE_LINEAR,
            start_idx: 0,
            leds_count: 4,
        });
    }
    let mut logo = linear("Logo", 1);
    logo.zone_type = ZONE_TYPE_SINGLE;
    let mut all_leds = leds("Key", 96);
    all_leds.extend(leds("Neon", 4));
    all_leds.extend(leds("Logo", 1));
    all_leds.extend(leds("Vent", 4));
    Controller {
        device_type: DEVICE_TYPE_KEYBOARD,
        name: b"Lenovo Legion 7 Gen 10".to_vec(),
        vendor: b"Lenovo".to_vec(),
        description: b"Lenovo Gen 7/8 USB Controller".to_vec(),
        version: b"1.0".to_vec(),
        serial: Vec::new(),
        location: b"HID: /dev/hidraw3".to_vec(),
        modes: vec![
            rich("Screw Rainbow", MODE_COLORS_NONE),
            rich("Rainbow Wave", MODE_COLORS_NONE),
            rich("Color Change", MODE_COLORS_RANDOM),
            static_mode,
            rich("Type Lighting", MODE_COLORS_RANDOM),
            direct,
        ],
        active_mode: LEGION_STATIC,
        zones: vec![keyboard, neon, logo, linear("Vents", 4)],
        leds: all_leds,
        colors: colors(105, 0x0010_2030),
    }
}

/// The G502-like mouse: Off, Direct (per-LED), Static (mode-specific, one colour, active),
/// Cycle, Breathing; 8 LEDs.
pub fn g502() -> Controller {
    let static_mode = Mode {
        brightness_min: 0,
        brightness_max: 100,
        brightness: 60,
        colors_min: 1,
        colors_max: 1,
        colors: vec![0x00C0_4000],
        ..mode(
            "Static",
            MODE_FLAG_HAS_MODE_SPECIFIC_COLOR | MODE_FLAG_HAS_BRIGHTNESS,
            MODE_COLORS_MODE_SPECIFIC,
        )
    };
    Controller {
        device_type: DEVICE_TYPE_MOUSE,
        name: b"G502 X PLUS".to_vec(),
        vendor: b"Logitech".to_vec(),
        description: b"Logitech HID++ 2.0 device".to_vec(),
        version: b"".to_vec(),
        serial: b"ABCD1234".to_vec(),
        location: b"HID: /dev/hidraw5".to_vec(),
        modes: vec![
            mode("Off", 0, MODE_COLORS_NONE),
            mode("Direct", MODE_FLAG_HAS_PER_LED_COLOR, MODE_COLORS_PER_LED),
            static_mode,
            Mode {
                speed_min: 1000,
                speed_max: 20000,
                speed: 5000,
                ..mode("Cycle", MODE_FLAG_HAS_SPEED, MODE_COLORS_NONE)
            },
            Mode {
                colors_min: 1,
                colors_max: 1,
                colors: vec![0x0000_00FF],
                ..mode(
                    "Breathing",
                    MODE_FLAG_HAS_SPEED | MODE_FLAG_HAS_MODE_SPECIFIC_COLOR,
                    MODE_COLORS_MODE_SPECIFIC,
                )
            },
        ],
        active_mode: G502_STATIC,
        zones: vec![linear("Primary", 8)],
        leds: leds("LED", 8),
        colors: colors(8, 0x0000_4080),
    }
}

/// The Wooting-like keyboard: Direct only (active), 61 keys in a 5×14 matrix.
pub fn wooting() -> Controller {
    let mut cells = Vec::new();
    for i in 0..70u32 {
        cells.push(if i < 61 { i } else { 0xFFFF_FFFF });
    }
    Controller {
        device_type: DEVICE_TYPE_KEYBOARD,
        name: b"Wooting 60HE v2".to_vec(),
        vendor: b"Wooting".to_vec(),
        description: b"Wooting Keyboard".to_vec(),
        version: b"2.10".to_vec(),
        serial: b"WOOT-0001".to_vec(),
        location: b"HID: /dev/hidraw9".to_vec(),
        modes: vec![mode(
            "Direct",
            MODE_FLAG_HAS_PER_LED_COLOR,
            MODE_COLORS_PER_LED,
        )],
        active_mode: 0,
        zones: vec![Zone {
            name: b"60% Keyboard".to_vec(),
            zone_type: ZONE_TYPE_MATRIX,
            leds_min: 61,
            leds_max: 61,
            leds_count: 61,
            matrix: Some(Matrix {
                height: 5,
                width: 14,
                cells,
            }),
            segments: Vec::new(),
        }],
        leds: leds("Key", 61),
        colors: colors(61, 0x0030_0000),
    }
}

/// The Lightspeed-receiver-like device: a Direct mode but no zone and no LED.
pub fn receiver() -> Controller {
    Controller {
        device_type: DEVICE_TYPE_UNKNOWN,
        name: b"Logitech Lightspeed Receiver".to_vec(),
        vendor: b"Logitech".to_vec(),
        description: b"Logitech Wireless Receiver".to_vec(),
        version: Vec::new(),
        serial: Vec::new(),
        location: b"HID: /dev/hidraw6".to_vec(),
        modes: vec![mode(
            "Direct",
            MODE_FLAG_HAS_PER_LED_COLOR,
            MODE_COLORS_PER_LED,
        )],
        active_mode: 0,
        zones: Vec::new(),
        leds: Vec::new(),
        colors: Vec::new(),
    }
}

/// A Static-only strip (owner QL1: pulses at 1 Hz): Rainbow (no colour) and Static
/// (mode-specific, active), 3 LEDs.
pub fn static_only() -> Controller {
    Controller {
        device_type: DEVICE_TYPE_UNKNOWN,
        name: b"Static Strip".to_vec(),
        vendor: b"Synthetic".to_vec(),
        description: Vec::new(),
        version: Vec::new(),
        serial: b"SS-1".to_vec(),
        location: b"HID: /dev/hidraw11".to_vec(),
        modes: vec![
            mode("Rainbow", MODE_FLAG_HAS_SPEED, MODE_COLORS_NONE),
            Mode {
                colors_min: 1,
                colors_max: 1,
                colors: vec![0x0000_FF00],
                ..mode(
                    "Static",
                    MODE_FLAG_HAS_MODE_SPECIFIC_COLOR,
                    MODE_COLORS_MODE_SPECIFIC,
                )
            },
        ],
        active_mode: STATIC_ONLY_STATIC,
        zones: vec![linear("Strip", 3)],
        leds: leds("LED", 3),
        colors: colors(3, 0x0000_1100),
    }
}

/// A device with LEDs but no mode qualifying by flags (`SETCUSTOMMODE` candidate).
pub fn no_qualifying_mode() -> Controller {
    Controller {
        device_type: DEVICE_TYPE_UNKNOWN,
        name: b"Rainbow Only".to_vec(),
        vendor: b"Synthetic".to_vec(),
        description: Vec::new(),
        version: Vec::new(),
        serial: b"RO-1".to_vec(),
        location: b"HID: /dev/hidraw12".to_vec(),
        modes: vec![mode("Rainbow", MODE_FLAG_HAS_SPEED, MODE_COLORS_NONE)],
        active_mode: 0,
        zones: vec![linear("Strip", 4)],
        leds: leds("LED", 4),
        colors: colors(4, 0x0000_0022),
    }
}

/// A device with two per-LED modes, `Custom` first and `direct` (lowercase) second.
pub fn two_per_led_modes() -> Controller {
    let mut c = wooting();
    c.modes = vec![
        mode("Custom", MODE_FLAG_HAS_PER_LED_COLOR, MODE_COLORS_PER_LED),
        mode("direct", MODE_FLAG_HAS_PER_LED_COLOR, MODE_COLORS_PER_LED),
    ];
    c.active_mode = 0;
    c
}
