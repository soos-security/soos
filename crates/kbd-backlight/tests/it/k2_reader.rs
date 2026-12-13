//! K2 reader (spec §5.2 "Reader", "Matching", "Error mapping"; §5.9 K2; matrix ITA55): the
//! replies `i`, `s`, `ao` in both endiannesses; 9 paths refused; every error name mapped;
//! the strict checks that apply **to a `METHOD_RETURN` or `ERROR` only** (revision 3, F12);
//! an endianness byte other than `l`/`B`; property tests (never a panic, never a buffer
//! request above the bound, mutated replies refused, generated replies round-trip).

use proptest::prelude::*;

use soos_kbd_backlight::wire::{read_reply, Body, Expect};
use soos_kbd_backlight::{KbdError, MAX_MESSAGE_BYTES};

use crate::dbus::{
    self, body_i32, body_paths, body_str, error_reply, method_return, Counting, Field, Msg,
};

const SERIAL: u32 = 7;

fn read(bytes: &[u8], expect: Expect) -> Result<Body, KbdError> {
    read_reply(&mut Counting::new(bytes), SERIAL, expect)
}

fn path(k: usize) -> String {
    format!("/org/freedesktop/UPower/KbdBacklight/kbd_{k}")
}

/// ITA55 (K2): an `i` reply in both endiannesses.
#[test]
fn test_ita55_k2_int_reply_both_endiannesses() {
    for be in [false, true] {
        for v in [0, 1, 255, 65_535] {
            let bytes = method_return(be, 900, SERIAL, "i", body_i32(be, v)).encode();
            assert_eq!(read(&bytes, Expect::Int), Ok(Body::Int(v)), "be={be} v={v}");
        }
    }
}

/// ITA55 (K2): an `s` reply in both endiannesses (the `Hello` answer).
#[test]
fn test_ita55_k2_string_reply_both_endiannesses() {
    for be in [false, true] {
        let bytes = method_return(be, 900, SERIAL, "s", body_str(be, ":1.42")).encode();
        assert_eq!(
            read(&bytes, Expect::Str),
            Ok(Body::Str(":1.42".to_owned())),
            "be={be}"
        );
    }
}

/// ITA55 (K2): an empty reply (the `SetBrightness` answer) in both endiannesses.
#[test]
fn test_ita55_k2_empty_reply_both_endiannesses() {
    for be in [false, true] {
        let bytes = method_return(be, 900, SERIAL, "", Vec::new()).encode();
        assert_eq!(read(&bytes, Expect::Empty), Ok(Body::Empty), "be={be}");
    }
}

/// ITA55 (K2): `ao` replies with 0, 1 and 8 paths in both endiannesses; 9 paths are refused
/// as a whole.
#[test]
fn test_ita55_k2_paths_reply_zero_one_eight_and_nine() {
    for be in [false, true] {
        for n in [0usize, 1, 8] {
            let owned: Vec<String> = (0..n).map(path).collect();
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            let bytes = method_return(be, 900, SERIAL, "ao", body_paths(be, &refs)).encode();
            assert_eq!(
                read(&bytes, Expect::Paths),
                Ok(Body::Paths(owned.clone())),
                "be={be} n={n}"
            );
        }
        let owned: Vec<String> = (0..9).map(path).collect();
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let bytes = method_return(be, 900, SERIAL, "ao", body_paths(be, &refs)).encode();
        assert_eq!(
            read(&bytes, Expect::Paths),
            Err(KbdError::Protocol),
            "be={be} n=9"
        );
    }
}

/// ITA55 (K2, §5.2 "Error mapping"): every error name maps to its variant, in both
/// endiannesses and whatever the expected reply.
#[test]
fn test_ita55_k2_error_names_map_to_their_variant() {
    let table = [
        (
            "org.freedesktop.DBus.Error.ServiceUnknown",
            KbdError::ServiceUnavailable,
        ),
        (
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            KbdError::ServiceUnavailable,
        ),
        (
            "org.freedesktop.DBus.Error.UnknownObject",
            KbdError::NoSuchObject,
        ),
        (
            "org.freedesktop.DBus.Error.UnknownMethod",
            KbdError::NoSuchObject,
        ),
        (
            "org.freedesktop.DBus.Error.UnknownInterface",
            KbdError::NoSuchObject,
        ),
        ("org.freedesktop.DBus.Error.AccessDenied", KbdError::Denied),
        ("org.freedesktop.DBus.Error.AuthFailed", KbdError::Denied),
        (
            "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired",
            KbdError::Denied,
        ),
        ("org.freedesktop.DBus.Error.Failed", KbdError::Failed),
        ("org.freedesktop.UPower.GeneralError", KbdError::Failed),
        ("com.example.Anything", KbdError::Failed),
    ];
    for be in [false, true] {
        for (name, want) in table {
            let bytes = error_reply(be, 900, SERIAL, name).encode();
            for expect in [Expect::Int, Expect::Empty, Expect::Paths, Expect::Str] {
                assert_eq!(read(&bytes, expect), Err(want), "{name} be={be} {expect:?}");
            }
        }
    }
}

fn assert_protocol(bytes: &[u8], expect: Expect, case: &str) {
    assert_eq!(read(bytes, expect), Err(KbdError::Protocol), "{case}");
}

/// ITA55 (K2): a reply whose `SIGNATURE` differs from the expected one is `Protocol` (`s`
/// for an `i`, `i` for the empty `SetBrightness` reply, none for an `i`, `as` for `ao`).
#[test]
fn test_ita55_k2_reply_wrong_signature_is_protocol() {
    let s = method_return(false, 900, SERIAL, "s", body_str(false, "x")).encode();
    assert_protocol(&s, Expect::Int, "s for i");
    let i = method_return(false, 900, SERIAL, "i", body_i32(false, 1)).encode();
    assert_protocol(&i, Expect::Empty, "i for empty");
    let none = method_return(false, 900, SERIAL, "", Vec::new()).encode();
    assert_protocol(&none, Expect::Int, "none for i");
    let as_ = method_return(false, 900, SERIAL, "as", body_paths(false, &[])).encode();
    assert_protocol(&as_, Expect::Paths, "as for ao");
}

/// ITA55 (K2): a `UNIX_FDS` field in a reply is `Protocol` (no fd passing).
#[test]
fn test_ita55_k2_reply_unix_fds_is_protocol() {
    let bytes = method_return(false, 900, SERIAL, "i", body_i32(false, 1))
        .field(9, Field::U32(1))
        .encode();
    assert_protocol(&bytes, Expect::Int, "UNIX_FDS");
}

/// ITA55 (K2): an unknown header field is skipped when its variant signature is one basic
/// type, and `Protocol` when it is a container (`a{sv}`).
#[test]
fn test_ita55_k2_reply_unknown_field_basic_skipped_container_refused() {
    let basic = method_return(false, 900, SERIAL, "i", body_i32(false, 4))
        .field(20, Field::U32(77))
        .encode();
    assert_eq!(read(&basic, Expect::Int), Ok(Body::Int(4)), "basic skipped");
    let container = method_return(false, 900, SERIAL, "i", body_i32(false, 4))
        .field(
            20,
            Field::Raw {
                sig: "a{sv}".to_owned(),
                align: 4,
                bytes: vec![0, 0, 0, 0, 0, 0, 0, 0],
            },
        )
        .encode();
    assert_protocol(&container, Expect::Int, "a{sv} field");
}

/// ITA55 (K2): a reply body shorter than its signature (`i` in 2 bytes) is `Protocol`.
#[test]
fn test_ita55_k2_reply_truncated_body_is_protocol() {
    let bytes = method_return(false, 900, SERIAL, "i", vec![1, 0]).encode();
    assert_protocol(&bytes, Expect::Int, "i in 2 bytes");
}

/// ITA55 (K2): a reply whose header-field array is over `MAX_HEADER_FIELDS_BYTES` (4096) is
/// `Protocol`, before the array is read.
#[test]
fn test_ita55_k2_reply_field_array_over_4096_is_protocol() {
    let mut m = method_return(false, 900, SERIAL, "i", body_i32(false, 1));
    for _ in 0..520 {
        m = m.field(20, Field::U32(0));
    }
    let bytes = m.encode();
    let declared = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    assert!(declared > 4096, "the array is {declared} bytes");
    let mut r = Counting::new(&bytes);
    assert_eq!(
        read_reply(&mut r, SERIAL, Expect::Int),
        Err(KbdError::Protocol)
    );
    assert!(
        r.max_request <= 4096,
        "no buffer for the array: {}",
        r.max_request
    );
}

/// ITA55 (K2): a matched reply over `MAX_MESSAGE_BYTES` (65 536) is `Protocol`, refused
/// before its body is read.
#[test]
fn test_ita55_k2_reply_total_over_65536_is_refused_before_the_body() {
    let bytes = method_return(false, 900, SERIAL, "ay", vec![0u8; 70_000]).encode();
    let mut r = Counting::new(&bytes);
    assert_eq!(
        read_reply(&mut r, SERIAL, Expect::Int),
        Err(KbdError::Protocol)
    );
    assert!(r.pos < 1024, "the body was read: {} bytes consumed", r.pos);
}

/// ITA55 (K2): a string field without its NUL, with invalid UTF-8, or over
/// `MAX_NAME_BYTES` in a reply is `Protocol`; 255 bytes are accepted.
#[test]
fn test_ita55_k2_reply_bad_strings_are_protocol() {
    let no_nul = method_return(false, 900, SERIAL, "i", body_i32(false, 1))
        .field(21, Field::StrNoNul("abc".to_owned()))
        .encode();
    assert_protocol(&no_nul, Expect::Int, "no NUL");
    let bad_utf8 = method_return(false, 900, SERIAL, "i", body_i32(false, 1))
        .field(21, Field::StrBytes(vec![0xFF, 0xFE, 0x80]))
        .encode();
    assert_protocol(&bad_utf8, Expect::Int, "invalid UTF-8");
    let long = method_return(false, 900, SERIAL, "i", body_i32(false, 1))
        .field(21, Field::Str("a".repeat(256)))
        .encode();
    assert_protocol(&long, Expect::Int, "256-byte string");
    let max = method_return(false, 900, SERIAL, "i", body_i32(false, 1))
        .field(21, Field::Str("a".repeat(255)))
        .encode();
    assert_eq!(read(&max, Expect::Int), Ok(Body::Int(1)), "255-byte string");
    let bad_error_name = Msg::new(false, dbus::ERROR, 900)
        .field(4, Field::StrBytes(vec![0xC3, 0x28]))
        .field(5, Field::U32(SERIAL))
        .encode();
    assert_protocol(&bad_error_name, Expect::Int, "invalid UTF-8 error name");
}

/// ITA55 (K2): a reply with a version byte other than 1 is `Protocol`.
#[test]
fn test_ita55_k2_reply_version_other_than_one_is_protocol() {
    for version in [0u8, 2, 255] {
        let mut m = method_return(false, 900, SERIAL, "i", body_i32(false, 1));
        m.version = version;
        assert_protocol(&m.encode(), Expect::Int, &format!("version {version}"));
        let mut e = error_reply(false, 900, SERIAL, "org.freedesktop.DBus.Error.Failed");
        e.version = version;
        assert_protocol(
            &e.encode(),
            Expect::Int,
            &format!("error version {version}"),
        );
    }
}

/// ITA55 (K2): a fixed header with an endianness byte other than `l` or `B` is `Protocol`,
/// whatever the message type.
#[test]
fn test_ita55_k2_bad_endianness_byte_is_protocol() {
    for byte in [0u8, b'L', b'b', b'x', 0xFF] {
        let mut m = method_return(false, 900, SERIAL, "i", body_i32(false, 1));
        m.endian_override = Some(byte);
        assert_protocol(
            &m.encode(),
            Expect::Int,
            &format!("reply endianness {byte:#x}"),
        );
        let mut s = dbus::signal(false, 901);
        s.endian_override = Some(byte);
        let mut bytes = s.encode();
        bytes.extend(method_return(false, 902, SERIAL, "i", body_i32(false, 1)).encode());
        assert_protocol(&bytes, Expect::Int, &format!("signal endianness {byte:#x}"));
    }
}

/// ITA55 (K2): end of stream before a reply is `Closed`.
#[test]
fn test_ita55_k2_eof_before_reply_is_closed() {
    assert_eq!(read(&[], Expect::Int), Err(KbdError::Closed));
}

fn reply_strategy() -> impl Strategy<Value = (bool, i32)> {
    (any::<bool>(), 0..=65_535i32)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// ITA55 (K2 property): any byte string gives `Ok` or a typed `Err`, never a panic, and
    /// never a buffer request above `MAX_MESSAGE_BYTES`.
    #[test]
    fn prop_ita55_k2_arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut r = Counting::new(&bytes);
        let _ = read_reply(&mut r, SERIAL, Expect::Int);
        prop_assert!(r.max_request <= MAX_MESSAGE_BYTES);
    }

    /// ITA55 (K2 property): arbitrary bytes after a valid fixed header prefix never panic.
    #[test]
    fn prop_ita55_k2_arbitrary_header_lengths_never_panic(
        ty in 0u8..=10,
        body_len in any::<u32>(),
        fields_len in any::<u32>(),
        tail in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let mut bytes = vec![b'l', ty, 0, 1];
        bytes.extend_from_slice(&body_len.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&fields_len.to_le_bytes());
        bytes.extend_from_slice(&tail);
        let mut r = Counting::new(&bytes);
        let got = read_reply(&mut r, SERIAL, Expect::Int);
        prop_assert!(r.max_request <= MAX_MESSAGE_BYTES);
        // Nothing here is a complete matched reply with an `i` body.
        prop_assert!(got.is_err());
    }

    /// ITA55 (K2 property): a valid reply truncated anywhere is an `Err`.
    #[test]
    fn prop_ita55_k2_truncated_reply_is_err((be, v) in reply_strategy(), cut in 0usize..64) {
        let bytes = method_return(be, 900, SERIAL, "i", body_i32(be, v)).encode();
        let cut = cut % bytes.len();
        prop_assert!(read(&bytes[..cut], Expect::Int).is_err());
    }

    /// ITA55 (K2 property): a valid reply whose body or field length is inflated (with no
    /// extra bytes) is an `Err`.
    #[test]
    fn prop_ita55_k2_inflated_lengths_are_err((be, v) in reply_strategy(), extra in 1u32..100_000, which in any::<bool>()) {
        let mut m = method_return(be, 900, SERIAL, "i", body_i32(be, v));
        if which {
            m.body_len_override = Some(4 + extra);
        } else {
            let real = {
                let b = m.encode();
                let w = [b[12], b[13], b[14], b[15]];
                if be { u32::from_be_bytes(w) } else { u32::from_le_bytes(w) }
            };
            m.fields_len_override = Some(real + extra);
        }
        prop_assert!(read(&m.encode(), Expect::Int).is_err());
    }

    /// ITA55 (K2 property): generated `i` replies round-trip in both endiannesses.
    #[test]
    fn prop_ita55_k2_int_replies_round_trip((be, v) in reply_strategy(), serial in 1u32..u32::MAX) {
        let bytes = method_return(be, 900, serial, "i", body_i32(be, v)).encode();
        prop_assert_eq!(read_reply(&mut Counting::new(&bytes), serial, Expect::Int), Ok(Body::Int(v)));
    }

    /// ITA55 (K2 property): generated `ao` replies (0–8 valid backlight paths) round-trip.
    #[test]
    fn prop_ita55_k2_paths_replies_round_trip(
        be in any::<bool>(),
        names in proptest::collection::vec("[A-Za-z0-9_]{1,40}", 0..=8),
    ) {
        let owned: Vec<String> = names
            .iter()
            .map(|n| format!("/org/freedesktop/UPower/KbdBacklight/{n}"))
            .collect();
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let bytes = method_return(be, 900, SERIAL, "ao", body_paths(be, &refs)).encode();
        prop_assert_eq!(read(&bytes, Expect::Paths), Ok(Body::Paths(owned)));
    }

    /// ITA55 (K2 property): generated `s` replies (1–255 bytes) round-trip.
    #[test]
    fn prop_ita55_k2_string_replies_round_trip(be in any::<bool>(), s in "[ -~]{1,255}") {
        let bytes = method_return(be, 900, SERIAL, "s", body_str(be, &s)).encode();
        prop_assert_eq!(read(&bytes, Expect::Str), Ok(Body::Str(s)));
    }
}
