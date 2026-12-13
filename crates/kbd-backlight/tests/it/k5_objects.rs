//! K5 objects (spec §5.2 `BacklightPath`, `KbdBus::backlights`, "Values"; §5.9 K5; matrix
//! ITA55): the path rules; `UnknownMethod` on the enumeration falls back to the legacy path
//! only when its `GetMaxBrightness` answers; an empty `ao` is empty with no legacy call;
//! `ServiceUnknown` is `ServiceUnavailable`; levels outside the bounds are `Protocol`;
//! `set_brightness(-1)` and `(65_536)` send nothing. Against the scripted fake bus.

use std::time::Duration;

use soos_kbd_backlight::fake_bus::{Enumerate, FakeBacklight, FakeBus, FakeUpower};
use soos_kbd_backlight::{
    BacklightPath, KbdBus, KbdError, UPowerKbd, CONNECT_TIMEOUT_MS, KBD_PATH_PREFIX, MAX_NAME_BYTES,
};

fn connect(bus: &FakeBus) -> UPowerKbd {
    UPowerKbd::connect(
        &bus.socket(),
        1000,
        Duration::from_millis(CONNECT_TIMEOUT_MS),
    )
    .expect("connected to the fake bus")
}

fn members(bus: &FakeBus) -> Vec<String> {
    bus.calls().into_iter().map(|c| c.member).collect()
}

/// ITA55 (K5): accepted paths: the prefix itself, and one element of `[A-Za-z0-9_]+`.
#[test]
fn test_ita55_k5_backlight_path_accepts_prefix_and_one_element() {
    let legacy = BacklightPath::parse(KBD_PATH_PREFIX).unwrap();
    assert_eq!(legacy.as_str(), KBD_PATH_PREFIX);
    assert_eq!(legacy.suffix(), "");
    let p =
        BacklightPath::parse("/org/freedesktop/UPower/KbdBacklight/asus__kbd_backlight9").unwrap();
    assert_eq!(p.suffix(), "asus__kbd_backlight9");
    assert_eq!(
        p.as_str(),
        "/org/freedesktop/UPower/KbdBacklight/asus__kbd_backlight9"
    );
}

/// ITA55 (K5): 255 bytes accepted, 256 refused.
#[test]
fn test_ita55_k5_backlight_path_length_bound() {
    let base = format!("{KBD_PATH_PREFIX}/");
    let at = format!("{base}{}", "a".repeat(MAX_NAME_BYTES - base.len()));
    assert_eq!(at.len(), 255);
    assert!(BacklightPath::parse(&at).is_ok(), "255 bytes");
    let over = format!("{at}a");
    assert_eq!(
        BacklightPath::parse(&over),
        Err(KbdError::Protocol),
        "256 bytes"
    );
}

/// ITA55 (K5): refused shapes: `//`, a trailing `/`, two elements, a character outside
/// `[A-Za-z0-9_]`, another prefix, a prefix look-alike, empty.
#[test]
fn test_ita55_k5_backlight_path_refusals() {
    for bad in [
        "",
        "/",
        "/org/freedesktop/UPower/KbdBacklight/",
        "/org/freedesktop/UPower/KbdBacklight//kbd",
        "/org/freedesktop/UPower/KbdBacklight/a/b",
        "/org/freedesktop/UPower/KbdBacklight/kbd-backlight",
        "/org/freedesktop/UPower/KbdBacklight/kbd.backlight",
        "/org/freedesktop/UPower/KbdBacklight/kbd\u{e9}",
        "/org/freedesktop/UPower/KbdBacklightX",
        "/org/freedesktop/UPower/KbdBacklightX/kbd",
        "/org/freedesktop/UPower",
        "/org/freedesktop/UPower/devices/kbd",
        "org/freedesktop/UPower/KbdBacklight/kbd",
        "/org/freedesktop/UPower/KbdBacklight/kbd\0",
    ] {
        assert_eq!(
            BacklightPath::parse(bad),
            Err(KbdError::Protocol),
            "{bad:?}"
        );
    }
}

/// ITA55 (K5): the enumeration lists every backlight path in order.
#[test]
fn test_ita55_k5_enumerate_lists_paths() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            backlights: vec![
                FakeBacklight::new("kbd_a", 3, 1),
                FakeBacklight::new("kbd_b", 255, 0),
            ],
            ..FakeUpower::default()
        },
    );
    let mut c = connect(&bus);
    let got = c.backlights().unwrap();
    let suffixes: Vec<&str> = got.iter().map(BacklightPath::suffix).collect();
    assert_eq!(suffixes, vec!["kbd_a", "kbd_b"]);
}

/// ITA55 (K5): `UnknownMethod` on the enumeration → the legacy path when its
/// `GetMaxBrightness` answers.
#[test]
fn test_ita55_k5_unknown_method_falls_back_to_legacy_path() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            enumerate: Enumerate::UnknownMethod,
            backlights: vec![FakeBacklight::new("", 3, 2)],
            ..FakeUpower::default()
        },
    );
    let mut c = connect(&bus);
    let got = c.backlights().unwrap();
    assert_eq!(got, vec![BacklightPath::parse(KBD_PATH_PREFIX).unwrap()]);
    assert_eq!(
        members(&bus),
        vec!["Hello", "EnumerateKbdBacklights", "GetMaxBrightness"]
    );
    assert_eq!(bus.calls()[2].path, KBD_PATH_PREFIX);
}

/// ITA55 (K5): `UnknownMethod` on the enumeration and `UnknownObject` on the legacy path →
/// empty.
#[test]
fn test_ita55_k5_unknown_method_without_legacy_object_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            enumerate: Enumerate::UnknownMethod,
            backlights: Vec::new(),
            ..FakeUpower::default()
        },
    );
    let mut c = connect(&bus);
    assert_eq!(c.backlights(), Ok(Vec::new()));
    assert_eq!(
        members(&bus),
        vec!["Hello", "EnumerateKbdBacklights", "GetMaxBrightness"]
    );
}

/// ITA55 (K5): an empty `ao` is empty, with no legacy call (the owner's host).
#[test]
fn test_ita55_k5_empty_enumeration_is_empty_without_legacy_call() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::start(dir.path());
    let mut c = connect(&bus);
    assert_eq!(c.backlights(), Ok(Vec::new()));
    assert_eq!(members(&bus), vec!["Hello", "EnumerateKbdBacklights"]);
}

/// ITA55 (K5): no UPower on the bus (`ServiceUnknown`) → `ServiceUnavailable` for every call.
#[test]
fn test_ita55_k5_service_unknown_is_service_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            present: false,
            ..FakeUpower::default()
        },
    );
    let mut c = connect(&bus);
    assert_eq!(c.backlights(), Err(KbdError::ServiceUnavailable));
    let p = BacklightPath::parse(KBD_PATH_PREFIX).unwrap();
    assert_eq!(c.max_brightness(&p), Err(KbdError::ServiceUnavailable));
}

/// ITA55 (K5): the levels inside the bounds are returned as they are.
#[test]
fn test_ita55_k5_levels_inside_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            backlights: vec![
                FakeBacklight::new("lo", 1, 0),
                FakeBacklight::new("hi", 65_535, 65_535),
            ],
            ..FakeUpower::default()
        },
    );
    let mut c = connect(&bus);
    let lo = BacklightPath::parse(&format!("{KBD_PATH_PREFIX}/lo")).unwrap();
    let hi = BacklightPath::parse(&format!("{KBD_PATH_PREFIX}/hi")).unwrap();
    assert_eq!(c.max_brightness(&lo), Ok(1));
    assert_eq!(c.brightness(&lo), Ok(0));
    assert_eq!(c.max_brightness(&hi), Ok(65_535));
    assert_eq!(c.brightness(&hi), Ok(65_535));
}

/// ITA55 (K5, §5.2 "Values"): `GetMaxBrightness` outside `1..=MAX_LEVEL` and
/// `GetBrightness` outside `0..=MAX_LEVEL` are `Protocol`.
#[test]
fn test_ita55_k5_levels_outside_bounds_are_protocol() {
    for (max, level, max_ok, level_ok) in [
        (0, 0, false, true),
        (-1, 0, false, true),
        (65_536, 0, false, true),
        (3, -1, true, false),
        (3, 65_536, true, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let bus = FakeBus::with(
            dir.path(),
            FakeUpower {
                backlights: vec![FakeBacklight::new("kbd", max, level)],
                ..FakeUpower::default()
            },
        );
        let p = BacklightPath::parse(&format!("{KBD_PATH_PREFIX}/kbd")).unwrap();
        let mut c = connect(&bus);
        let got_max = c.max_brightness(&p);
        assert_eq!(got_max.is_ok(), max_ok, "max {max}: {got_max:?}");
        if !max_ok {
            assert_eq!(got_max, Err(KbdError::Protocol));
        }
        // A fresh connection: a `Protocol` leaves the first one unusable.
        let mut c = connect(&bus);
        let got_level = c.brightness(&p);
        assert_eq!(got_level.is_ok(), level_ok, "level {level}: {got_level:?}");
        if !level_ok {
            assert_eq!(got_level, Err(KbdError::Protocol));
        }
    }
}

/// ITA55 (K5): `set_brightness(-1)` and `(65_536)` are `Protocol` and send nothing; a valid
/// level is sent.
#[test]
fn test_ita55_k5_out_of_range_set_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::with(
        dir.path(),
        FakeUpower {
            backlights: vec![FakeBacklight::new("kbd", 3, 1)],
            ..FakeUpower::default()
        },
    );
    let p = BacklightPath::parse(&format!("{KBD_PATH_PREFIX}/kbd")).unwrap();
    for level in [-1, 65_536] {
        let mut c = connect(&bus);
        assert_eq!(
            c.set_brightness(&p, level),
            Err(KbdError::Protocol),
            "{level}"
        );
    }
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !members(&bus).iter().any(|m| m == "SetBrightness"),
        "nothing sent: {:?}",
        members(&bus)
    );
    let mut c = connect(&bus);
    assert_eq!(c.set_brightness(&p, 2), Ok(()));
    assert_eq!(bus.level("kbd"), Some(2));
    let sets: Vec<Option<i32>> = bus
        .calls()
        .into_iter()
        .filter(|c| c.member == "SetBrightness")
        .map(|c| c.arg)
        .collect();
    assert_eq!(sets, vec![Some(2)]);
}

/// ITA55 (K5): a backlight path not served by UPower is `NoSuchObject`.
#[test]
fn test_ita55_k5_unknown_object_is_no_such_object() {
    let dir = tempfile::tempdir().unwrap();
    let bus = FakeBus::start(dir.path());
    let p = BacklightPath::parse(&format!("{KBD_PATH_PREFIX}/gone")).unwrap();
    let mut c = connect(&bus);
    assert_eq!(c.brightness(&p), Err(KbdError::NoSuchObject));
}
