//! K1 encoding (spec §5.2 "Method call", §5.9 K1; matrix ITA55): byte-exact fixtures for the
//! five calls, written field by field with the offsets commented; `NO_AUTO_START` (0x02) on
//! every call; serials 1, 2, 3 …, wrapping to 1 and never 0; 8-byte padding before the body;
//! `SIGNATURE` present iff a body exists.
//!
//! Field order (the contract): `PATH` (1, `o`), `INTERFACE` (2, `s`), `MEMBER` (3, `s`),
//! `DESTINATION` (6, `s`), then `SIGNATURE` (8, `g`) only with a body.

use std::time::Duration;

use soos_kbd_backlight::wire::{encode_call, next_serial, Call, FLAG_NO_AUTO_START};
use soos_kbd_backlight::{
    BacklightPath, KbdBus, KbdError, UPowerKbd, KBD_IFACE, KBD_PATH_PREFIX, UPOWER_IFACE,
    UPOWER_NAME, UPOWER_PATH,
};

use crate::dbus;
use crate::rawbus::{answer_int, RawBus, Sasl};

const BACKLIGHT: &str = "/org/freedesktop/UPower/KbdBacklight/kbd_backlight";

fn pad8(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(8) {
        b.push(0);
    }
}

/// One header field of signature `s` or `o`: 8-aligned struct start, code, the variant
/// signature (length 1, the type, NUL; 4 bytes, so the value is already 4-aligned), the
/// `u32` length, the bytes, a NUL.
fn push_string_field(b: &mut Vec<u8>, code: u8, ty: u8, value: &str) {
    pad8(b);
    b.extend_from_slice(&[code, 1, ty, 0]);
    b.extend_from_slice(&u32::try_from(value.len()).unwrap().to_le_bytes());
    b.extend_from_slice(value.as_bytes());
    b.push(0);
}

/// The expected bytes of one method call (little-endian).
fn fixture(
    serial: u32,
    path: &str,
    interface: &str,
    member: &str,
    destination: &str,
    arg: Option<i32>,
) -> Vec<u8> {
    let body_len: u32 = if arg.is_some() { 4 } else { 0 };
    // 0: endianness 'l', 1: type METHOD_CALL, 2: flags NO_AUTO_START, 3: version 1.
    let mut b = vec![b'l', 1, 0x02, 1];
    // 4..8: body length.
    b.extend_from_slice(&body_len.to_le_bytes());
    // 8..12: serial.
    b.extend_from_slice(&serial.to_le_bytes());
    // 12..16: header-field array length (patched below).
    b.extend_from_slice(&[0, 0, 0, 0]);
    push_string_field(&mut b, 1, b'o', path);
    push_string_field(&mut b, 2, b's', interface);
    push_string_field(&mut b, 3, b's', member);
    push_string_field(&mut b, 6, b's', destination);
    if arg.is_some() {
        // SIGNATURE: code 8, variant signature "g", then the signature "i" (length byte,
        // 'i', NUL).
        pad8(&mut b);
        b.extend_from_slice(&[8, 1, b'g', 0, 1, b'i', 0]);
    }
    let fields_len = u32::try_from(b.len() - 16).unwrap();
    b[12..16].copy_from_slice(&fields_len.to_le_bytes());
    // The body starts 8-aligned.
    pad8(&mut b);
    if let Some(v) = arg {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

fn backlight() -> BacklightPath {
    BacklightPath::parse(BACKLIGHT).expect("a valid backlight path")
}

/// ITA55 (K1): `Hello` with serial 1, every offset of the 128-byte message checked.
#[test]
fn test_ita55_k1_hello_is_byte_exact() {
    let got = encode_call(&Call::Hello, 1).unwrap();
    let want = fixture(
        1,
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "Hello",
        "org.freedesktop.DBus",
        None,
    );
    // Offsets: PATH at 16 (30 bytes, padded to 48), INTERFACE at 48 (29, to 80), MEMBER at
    // 80 (14, to 96), DESTINATION at 96 (29, ends at 125); array length 109; padded to 128;
    // no body and no SIGNATURE field.
    assert_eq!(want.len(), 128);
    assert_eq!(&want[12..16], &109u32.to_le_bytes());
    assert_eq!((want[16], want[48], want[80], want[96]), (1, 2, 3, 6));
    assert_eq!(got, want, "Hello bytes");
}

/// ITA55 (K1): `EnumerateKbdBacklights` on the UPower manager.
#[test]
fn test_ita55_k1_enumerate_is_byte_exact() {
    let got = encode_call(&Call::EnumerateKbdBacklights, 2).unwrap();
    let want = fixture(
        2,
        UPOWER_PATH,
        UPOWER_IFACE,
        "EnumerateKbdBacklights",
        UPOWER_NAME,
        None,
    );
    assert_eq!(got, want);
}

/// ITA55 (K1): `GetMaxBrightness` on a backlight.
#[test]
fn test_ita55_k1_get_max_brightness_is_byte_exact() {
    let p = backlight();
    let got = encode_call(&Call::GetMaxBrightness(&p), 3).unwrap();
    let want = fixture(
        3,
        BACKLIGHT,
        KBD_IFACE,
        "GetMaxBrightness",
        UPOWER_NAME,
        None,
    );
    assert_eq!(got, want);
}

/// ITA55 (K1): `GetBrightness` on the legacy path.
#[test]
fn test_ita55_k1_get_brightness_is_byte_exact() {
    let p = BacklightPath::parse(KBD_PATH_PREFIX).unwrap();
    let got = encode_call(&Call::GetBrightness(&p), 4).unwrap();
    let want = fixture(
        4,
        KBD_PATH_PREFIX,
        KBD_IFACE,
        "GetBrightness",
        UPOWER_NAME,
        None,
    );
    assert_eq!(got, want);
}

/// ITA55 (K1): `SetBrightness(2)`: `SIGNATURE` `i`, the body 8-aligned, body length 4.
#[test]
fn test_ita55_k1_set_brightness_is_byte_exact() {
    let p = backlight();
    let got = encode_call(&Call::SetBrightness(&p, 2), 5).unwrap();
    let want = fixture(
        5,
        BACKLIGHT,
        KBD_IFACE,
        "SetBrightness",
        UPOWER_NAME,
        Some(2),
    );
    assert_eq!(&want[4..8], &4u32.to_le_bytes(), "body length 4");
    assert_eq!((want.len() - 4) % 8, 0, "the body starts 8-aligned");
    assert_eq!(got, want);
}

/// ITA55 (K1): flags 0x02 on every call, and `SIGNATURE` present iff the body is non-empty.
#[test]
fn test_ita55_k1_flags_and_signature_iff_body() {
    let p = backlight();
    let calls = [
        Call::Hello,
        Call::EnumerateKbdBacklights,
        Call::GetMaxBrightness(&p),
        Call::GetBrightness(&p),
        Call::SetBrightness(&p, 0),
    ];
    for (k, call) in calls.iter().enumerate() {
        let raw = encode_call(call, 10 + k as u32).unwrap();
        assert!(raw.len() >= 16, "{call:?}: a full message");
        assert_eq!(raw[2], FLAG_NO_AUTO_START, "{call:?}: NO_AUTO_START only");
        let sent = dbus::parse_call(&raw);
        assert_eq!(sent.serial, 10 + k as u32);
        let has_body = matches!(call, Call::SetBrightness(..));
        assert_eq!(
            sent.signature.is_some(),
            has_body,
            "{call:?}: SIGNATURE iff body"
        );
        assert_eq!(
            dbus::total_len(&raw[..16]),
            raw.len(),
            "{call:?}: lengths agree"
        );
    }
}

/// ITA55 (K1, §5.2 "Values"): a `SetBrightness` level outside `0..=MAX_LEVEL` is never
/// encoded.
#[test]
fn test_ita55_k1_set_brightness_out_of_range_is_not_encoded() {
    let p = backlight();
    for level in [-1, 65_536, i32::MIN, i32::MAX] {
        assert_eq!(
            encode_call(&Call::SetBrightness(&p, level), 1),
            Err(KbdError::Protocol),
            "level {level}"
        );
    }
    assert!(encode_call(&Call::SetBrightness(&p, 65_535), 1).is_ok());
}

/// ITA55 (K1): serials count up from 1, wrap from `u32::MAX` to 1, never 0.
#[test]
fn test_ita55_k1_serial_sequence_wraps_to_one() {
    assert_eq!(next_serial(1), 2);
    assert_eq!(next_serial(2), 3);
    assert_eq!(next_serial(u32::MAX - 1), u32::MAX);
    assert_eq!(next_serial(u32::MAX), 1);
    assert_ne!(next_serial(0), 0);
}

/// ITA55 (K1): on the wire the client numbers its calls 1 (`Hello`), 2, 3 … and sets
/// `NO_AUTO_START` on each.
#[test]
fn test_ita55_k1_client_serials_and_flags_on_the_wire() {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), Sasl::Ok, answer_int(3));
    let mut c = UPowerKbd::connect(&bus.socket, 1000, Duration::from_millis(500)).unwrap();
    let p = backlight();
    assert_eq!(c.max_brightness(&p), Ok(3));
    assert_eq!(c.brightness(&p), Ok(3));
    let calls = bus.calls();
    let serials: Vec<u32> = calls.iter().map(|s| s.serial).collect();
    let members: Vec<&str> = calls.iter().map(|s| s.member.as_str()).collect();
    assert_eq!(serials, vec![1, 2, 3]);
    assert_eq!(members, vec!["Hello", "GetMaxBrightness", "GetBrightness"]);
    assert!(calls.iter().all(|s| s.flags == FLAG_NO_AUTO_START));
    assert_eq!(calls[1].destination, UPOWER_NAME);
    assert_eq!(calls[1].interface, KBD_IFACE);
    assert_eq!(calls[1].path, BACKLIGHT);
}
