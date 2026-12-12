//! Contract of the OpenRGB SDK codec of `soos-lights` (GitHub #743 part 3, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3.3; test contract §3.11 tests 1 to 3; matrix
//! ITA36): byte-exact requests (the leading size field of `UPDATELEDS` and `UPDATEMODE` equals
//! the header's `data_size`, `NetworkServer.cpp:727-743`, `:833-850`), the v3 and v4
//! controller blobs of the synthetic devices, byte-identical mode records, every bound at N
//! accepted and N+1 refused, the `matrix_len` rule, and property tests against a hostile
//! server.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use common::blob;
use common::fixtures::{self, mode};
use proptest::prelude::*;
use soos_lights::sdk::codec::{
    encode_controller, encode_mode_record, encode_request_controller_count,
    encode_request_controller_data, encode_request_protocol_version, encode_set_client_name,
    encode_set_custom_mode, encode_update_leds, encode_update_mode, negotiate_version,
    parse_controller, parse_controller_count, parse_mode_record, parse_u32_reply, CodecError,
    Controller, Header, Led, Matrix, Mode, Segment, Zone, BLACK, CLIENT_NAME, CLIENT_PROTOCOL_MAX,
    CLIENT_PROTOCOL_MIN, HEADER_LEN, MAGIC, MAX_COLORS, MAX_CONTROLLERS, MAX_LEDS,
    MAX_MATRIX_CELLS, MAX_MODES, MAX_PACKET_BYTES, MAX_SEGMENTS, MAX_STRING_BYTES, MAX_ZONES,
    MODE_COLORS_PER_LED, MODE_FLAG_HAS_PER_LED_COLOR, PKT_DEVICE_LIST_UPDATED,
    PKT_REQUEST_CONTROLLER_COUNT, PKT_REQUEST_CONTROLLER_DATA, PKT_REQUEST_PROTOCOL_VERSION,
    PKT_SETCUSTOMMODE, PKT_SET_CLIENT_NAME, PKT_UPDATELEDS, PKT_UPDATEMODE, RED,
};

fn all_fixtures(protocol: u32) -> Vec<Controller> {
    vec![
        fixtures::legion(protocol),
        fixtures::g502(),
        fixtures::wooting(),
        fixtures::receiver(),
        fixtures::static_only(),
        fixtures::no_qualifying_mode(),
    ]
}

/// A minimal valid device (one per-LED mode, one LED) for the bound tests.
fn minimal() -> Controller {
    Controller {
        device_type: 0,
        name: b"d".to_vec(),
        modes: vec![mode(
            "Direct",
            MODE_FLAG_HAS_PER_LED_COLOR,
            MODE_COLORS_PER_LED,
        )],
        active_mode: 0,
        zones: vec![Zone {
            name: b"z".to_vec(),
            leds_count: 1,
            leds_min: 1,
            leds_max: 1,
            ..Zone::default()
        }],
        leds: vec![Led {
            name: b"l".to_vec(),
            value: 0,
        }],
        colors: vec![0],
        ..Controller::default()
    }
}

fn u16_at(blob: &mut [u8], at: usize, v: u16) {
    blob[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn read_u16(blob: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([blob[at], blob[at + 1]])
}

// ---------------------------------------------------------------------------------------
// Test 1 — constants, header and byte-exact requests
// ---------------------------------------------------------------------------------------

/// ITA36 (test 1): the packet ids and constants of `NetworkProtocol.h:57-89`.
#[test]
fn test_ita36_packet_ids_and_constants() {
    assert_eq!(MAGIC, *b"ORGB");
    assert_eq!(HEADER_LEN, 16);
    assert_eq!(
        [
            PKT_REQUEST_CONTROLLER_COUNT,
            PKT_REQUEST_CONTROLLER_DATA,
            PKT_REQUEST_PROTOCOL_VERSION,
            PKT_SET_CLIENT_NAME,
            PKT_DEVICE_LIST_UPDATED,
            PKT_UPDATELEDS,
            PKT_SETCUSTOMMODE,
            PKT_UPDATEMODE,
        ],
        [0, 1, 40, 50, 100, 1050, 1100, 1101]
    );
    assert_eq!((CLIENT_PROTOCOL_MIN, CLIENT_PROTOCOL_MAX), (3, 4));
    assert_eq!(CLIENT_NAME, "soos-lights");
    assert_eq!((RED, BLACK), (0x0000_00FF, 0));
    assert_eq!(MAX_PACKET_BYTES, 1024 * 1024);
    assert_eq!(MAX_CONTROLLERS, 32);
    assert_eq!(MAX_STRING_BYTES, 1024);
    assert_eq!(MAX_MODES, 128);
    assert_eq!(MAX_ZONES, 64);
    assert_eq!(MAX_SEGMENTS, 64);
    assert_eq!(MAX_MATRIX_CELLS, 16_381);
    assert_eq!(MAX_MATRIX_CELLS, (65_535 - 8) / 4);
    assert_eq!(MAX_LEDS, 4096);
    assert_eq!(MAX_COLORS, 4096);
}

/// ITA36 (test 1): the header encodes little-endian after the magic and round-trips.
#[test]
fn test_ita36_header_round_trip() {
    let header = Header {
        device_index: 1,
        packet_id: 1050,
        data_size: 10,
    };
    let wire: [u8; 16] = *b"ORGB\x01\0\0\0\x1a\x04\0\0\x0a\0\0\0";
    assert_eq!(header.encode(), wire);
    assert_eq!(Header::decode(&wire), Ok(header));
    for h in [
        Header {
            device_index: 0,
            packet_id: 0,
            data_size: 0,
        },
        Header {
            device_index: u32::MAX,
            packet_id: 1101,
            data_size: MAX_PACKET_BYTES,
        },
    ] {
        assert_eq!(Header::decode(&h.encode()), Ok(h));
    }
}

/// ITA36 (test 1): a header without the magic is refused.
#[test]
fn test_ita36_header_bad_magic_refused() {
    let mut wire = blob::header(0, 0, 0);
    wire[0] = b'X';
    let wire: [u8; 16] = wire.try_into().unwrap();
    assert_eq!(Header::decode(&wire), Err(CodecError::BadMagic));
}

/// ITA36 (test 3): `data_size` of exactly 1 MiB is accepted, 1 MiB + 1 refused at the header.
#[test]
fn test_ita36_header_data_size_bound() {
    let ok: [u8; 16] = blob::header(0, 1, MAX_PACKET_BYTES).try_into().unwrap();
    assert!(Header::decode(&ok).is_ok());
    let big: [u8; 16] = blob::header(0, 1, MAX_PACKET_BYTES + 1).try_into().unwrap();
    assert_eq!(Header::decode(&big), Err(CodecError::TooLarge));
    let max: [u8; 16] = blob::header(0, 1, u32::MAX).try_into().unwrap();
    assert_eq!(Header::decode(&max), Err(CodecError::TooLarge));
}

/// ITA36 (test 1): `REQUEST_PROTOCOL_VERSION` carries the client maximum 4.
#[test]
fn test_ita36_encode_request_protocol_version_byte_exact() {
    let expected = b"ORGB\0\0\0\0\x28\0\0\0\x04\0\0\0\x04\0\0\0".to_vec();
    assert_eq!(encode_request_protocol_version(4), expected);
}

/// ITA36 (test 1): `SET_CLIENT_NAME` is the NUL-terminated `soos-lights` (12 bytes).
#[test]
fn test_ita36_encode_set_client_name_byte_exact() {
    let mut expected = b"ORGB\0\0\0\0\x32\0\0\0\x0c\0\0\0".to_vec();
    expected.extend_from_slice(b"soos-lights\0");
    assert_eq!(encode_set_client_name(), expected);
}

/// ITA36 (test 1): `REQUEST_CONTROLLER_COUNT` has no data.
#[test]
fn test_ita36_encode_request_controller_count_byte_exact() {
    assert_eq!(
        encode_request_controller_count(),
        b"ORGB\0\0\0\0\0\0\0\0\0\0\0\0".to_vec()
    );
}

/// ITA36 (test 1): `REQUEST_CONTROLLER_DATA` carries the protocol version as its data.
#[test]
fn test_ita36_encode_request_controller_data_byte_exact() {
    assert_eq!(
        encode_request_controller_data(3, 4),
        b"ORGB\x03\0\0\0\x01\0\0\0\x04\0\0\0\x04\0\0\0".to_vec()
    );
    assert_eq!(
        encode_request_controller_data(0, 3),
        b"ORGB\0\0\0\0\x01\0\0\0\x04\0\0\0\x03\0\0\0".to_vec()
    );
}

/// ITA36 (test 1): `SETCUSTOMMODE` has no data.
#[test]
fn test_ita36_encode_set_custom_mode_byte_exact() {
    assert_eq!(
        encode_set_custom_mode(2),
        b"ORGB\x02\0\0\0\x4c\x04\0\0\0\0\0\0".to_vec()
    );
}

/// ITA36 (test 1): `UPDATELEDS` is `u32` size, `u16` count, `count × u32` colours `(r,g,b,0)`;
/// the size field equals the header's `data_size`.
#[test]
fn test_ita36_encode_update_leds_byte_exact() {
    let mut expected = b"ORGB\x02\0\0\0\x1a\x04\0\0\x0e\0\0\0".to_vec();
    expected.extend_from_slice(b"\x0e\0\0\0\x02\0\xff\0\0\0\0\0\0\0");
    let got = encode_update_leds(2, &[RED, BLACK]).unwrap();
    assert_eq!(got, expected);
    assert_eq!(got[16..20], got[12..16], "size field equals data_size");
}

/// ITA36 (test 1): `UPDATELEDS` of the Legion's 105 LEDs matches the test-side writer and its
/// size field equals the header's `data_size`.
#[test]
fn test_ita36_encode_update_leds_size_field_equals_data_size() {
    for n in [0usize, 1, 105, MAX_LEDS] {
        let colors = vec![RED; n];
        let got = encode_update_leds(7, &colors).unwrap();
        assert_eq!(got, blob::packet(7, 1050, &blob::update_leds_data(&colors)));
        assert_eq!(got[16..20], got[12..16], "n = {n}");
    }
}

/// ITA36 (test 3): more than `MAX_LEDS` colours are refused.
#[test]
fn test_ita36_encode_update_leds_above_bound_refused() {
    assert_eq!(
        encode_update_leds(0, &vec![RED; MAX_LEDS + 1]),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 1): `UPDATEMODE` of a tiny v3 mode, written out by hand from
/// `GetModeDescription` (size, index, name, value, flags, speed min/max, brightness min/max,
/// colours min/max, speed, brightness, direction, colour mode, colours).
#[test]
fn test_ita36_encode_update_mode_v3_byte_exact() {
    let m = Mode {
        name: b"D".to_vec(),
        value: 14,
        flags: 0x30,
        speed_min: 1,
        speed_max: 2,
        brightness_min: 3,
        brightness_max: 9,
        colors_min: 4,
        colors_max: 5,
        speed: 6,
        brightness: 7,
        direction: 8,
        color_mode: 1,
        colors: vec![RED],
    };
    let mut data = Vec::new();
    data.extend_from_slice(&[66, 0, 0, 0]); // size = 4 + 4 + 4 + 48 + 2 + 4
    data.extend_from_slice(&[5, 0, 0, 0]); // mode index
    data.extend_from_slice(&[2, 0, b'D', 0]); // name
    for v in [14u32, 0x30, 1, 2, 3, 9, 4, 5, 6, 7, 8, 1] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    data.extend_from_slice(&[1, 0, 0xff, 0, 0, 0]); // one colour
    assert_eq!(data.len(), 66);
    let mut expected = b"ORGB\x01\0\0\0\x4d\x04\0\0\x42\0\0\0".to_vec();
    expected.extend_from_slice(&data);
    let got = encode_update_mode(1, 5, &m, 3).unwrap();
    assert_eq!(got, expected);
    assert_eq!(got[16..20], got[12..16], "size field equals data_size");
}

/// ITA36 (test 1): in v4 every mode of every device encodes like the test-side writer, with
/// the size field equal to `data_size`.
#[test]
fn test_ita36_encode_update_mode_matches_wire_writer() {
    for protocol in [3, 4] {
        for (d, c) in all_fixtures(protocol).iter().enumerate() {
            for (i, m) in c.modes.iter().enumerate() {
                let got = encode_update_mode(d as u32, i as i32, m, protocol).unwrap();
                let data = blob::update_mode_data(i as i32, m, protocol);
                assert_eq!(got, blob::packet(d as u32, 1101, &data));
                assert_eq!(got[16..20], got[12..16]);
            }
        }
    }
}

/// ITA36 (test 1): the mode record alone matches the writer and re-encodes byte-identically
/// after a parse.
#[test]
fn test_ita36_mode_record_reencodes_byte_identically() {
    for protocol in [3, 4] {
        for c in all_fixtures(protocol) {
            for m in &c.modes {
                let wire = blob::mode_record(m, protocol);
                assert_eq!(encode_mode_record(m, protocol).unwrap(), wire);
                let parsed = parse_mode_record(&wire, protocol).unwrap();
                assert_eq!(encode_mode_record(&parsed, protocol).unwrap(), wire);
            }
        }
    }
}

/// ITA36 (test 1): a mode record with a trailing byte or truncated is refused.
#[test]
fn test_ita36_mode_record_trailing_or_truncated_refused() {
    let m = &fixtures::legion(4).modes[fixtures::LEGION_DIRECT];
    let wire = blob::mode_record(m, 4);
    let mut longer = wire.clone();
    longer.push(0);
    assert_eq!(
        parse_mode_record(&longer, 4),
        Err(CodecError::TrailingBytes)
    );
    for k in 0..wire.len() {
        assert!(parse_mode_record(&wire[..k], 4).is_err(), "prefix {k}");
    }
}

// ---------------------------------------------------------------------------------------
// Test 1 — controller blobs v3 and v4
// ---------------------------------------------------------------------------------------

/// ITA36 (test 1): the synthetic Legion-like device (4 zones, a 6×22 matrix, Static and
/// Direct, a v4 segment) parses in v3 and v4.
#[test]
fn test_ita36_parse_legion_like_v3_and_v4() {
    for protocol in [3, 4] {
        let c = fixtures::legion(protocol);
        let parsed = parse_controller(&blob::controller(&c, protocol), protocol).unwrap();
        assert_eq!(parsed, c, "protocol {protocol}");
        assert_eq!(parsed.zones.len(), 4);
        assert_eq!(
            parsed
                .zones
                .iter()
                .map(|z| z.name.clone())
                .collect::<Vec<_>>(),
            [
                b"Keyboard".to_vec(),
                b"Neon".to_vec(),
                b"Logo".to_vec(),
                b"Vents".to_vec()
            ]
        );
        let matrix = parsed.zones[0].matrix.as_ref().unwrap();
        assert_eq!(
            (matrix.height, matrix.width, matrix.cells.len()),
            (6, 22, 132)
        );
        assert_eq!(parsed.modes[fixtures::LEGION_DIRECT].name, b"Direct");
        assert_eq!(parsed.modes[fixtures::LEGION_STATIC].name, b"Static");
        assert_eq!(parsed.active_mode, fixtures::LEGION_STATIC);
        assert_eq!(parsed.leds.len(), 105);
        assert_eq!(parsed.colors.len(), 105);
        assert_eq!(parsed.zones[1].segments.len(), usize::from(protocol >= 4));
    }
}

/// ITA36 (test 1): every synthetic device parses in v3 and v4 and re-encodes byte-exactly.
#[test]
fn test_ita36_every_fixture_parses_and_reencodes() {
    for protocol in [3, 4] {
        for c in all_fixtures(protocol) {
            let wire = blob::controller(&c, protocol);
            assert_eq!(parse_controller(&wire, protocol).unwrap(), c);
            assert_eq!(encode_controller(&c, protocol).unwrap(), wire);
        }
    }
}

/// ITA36 (test 1): v3 has no segments on the wire, so a v4 blob does not parse as v3.
#[test]
fn test_ita36_v4_blob_is_not_v3() {
    let wire = blob::controller(&fixtures::legion(4), 4);
    assert!(parse_controller(&wire, 3).is_err());
}

/// ITA36 (test 1): only protocols 3 and 4 are parsed or encoded.
#[test]
fn test_ita36_protocol_outside_3_to_4_refused() {
    let c = fixtures::g502();
    for protocol in [0, 1, 2, 5] {
        assert_eq!(
            parse_controller(&blob::controller(&c, 4), protocol),
            Err(CodecError::UnsupportedProtocol)
        );
        assert_eq!(
            encode_controller(&c, protocol),
            Err(CodecError::UnsupportedProtocol)
        );
    }
}

/// ITA36 (test 1): the negotiation is `min(server, 4)`, refused below 3.
#[test]
fn test_ita36_negotiate_version() {
    assert_eq!(negotiate_version(5), Ok(4));
    assert_eq!(negotiate_version(4), Ok(4));
    assert_eq!(negotiate_version(3), Ok(3));
    assert_eq!(negotiate_version(u32::MAX), Ok(4));
    for v in [0, 1, 2] {
        assert_eq!(negotiate_version(v), Err(CodecError::UnsupportedProtocol));
    }
}

/// ITA36 (test 3): `u32` replies are exactly four bytes; the controller count is bounded by
/// 32 accepted, 33 refused.
#[test]
fn test_ita36_u32_replies_and_controller_count_bound() {
    assert_eq!(parse_u32_reply(&5u32.to_le_bytes()), Ok(5));
    assert_eq!(parse_u32_reply(&[1, 0, 0]), Err(CodecError::Truncated));
    assert_eq!(
        parse_u32_reply(&[1, 0, 0, 0, 0]),
        Err(CodecError::TrailingBytes)
    );
    assert_eq!(parse_controller_count(&32u32.to_le_bytes()), Ok(32));
    assert_eq!(parse_controller_count(&0u32.to_le_bytes()), Ok(0));
    assert_eq!(
        parse_controller_count(&33u32.to_le_bytes()),
        Err(CodecError::Bound)
    );
    assert_eq!(
        parse_controller_count(&u32::MAX.to_le_bytes()),
        Err(CodecError::Bound)
    );
}

// ---------------------------------------------------------------------------------------
// Test 1/3 — refusals of a blob
// ---------------------------------------------------------------------------------------

/// ITA36 (test 3): a blob whose internal `u32` size disagrees with its length is refused.
#[test]
fn test_ita36_blob_size_field_mismatch_refused() {
    let mut wire = blob::controller(&fixtures::g502(), 4);
    let size = u32::from_le_bytes(wire[0..4].try_into().unwrap());
    wire[0..4].copy_from_slice(&(size + 1).to_le_bytes());
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::SizeMismatch));
    wire[0..4].copy_from_slice(&(size - 1).to_le_bytes());
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::SizeMismatch));
}

/// ITA36 (test 3): trailing bytes after the colours are refused.
#[test]
fn test_ita36_blob_trailing_bytes_refused() {
    let mut wire = blob::controller(&fixtures::g502(), 4);
    wire.extend_from_slice(&[0, 0]);
    blob::fix_size(&mut wire);
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::TrailingBytes));
}

/// ITA36 (test 3): a string whose last byte is not NUL, or an empty length, is refused.
#[test]
fn test_ita36_string_without_nul_refused() {
    let c = fixtures::g502();
    let (mut wire, o) = blob::controller_with_offsets(&c, 4);
    let name_end = o.name_len + 2 + c.name.len();
    assert_eq!(wire[name_end], 0);
    wire[name_end] = b'x';
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::MissingNul));

    let (mut wire, o) = blob::controller_with_offsets(&c, 4);
    // An empty length field: drop the name bytes and its NUL.
    let name_len = usize::from(read_u16(&wire, o.name_len));
    wire.drain(o.name_len + 2..o.name_len + 2 + name_len);
    u16_at(&mut wire, o.name_len, 0);
    blob::fix_size(&mut wire);
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::MissingNul));
}

/// ITA36 (test 3): invalid UTF-8 is not a refusal: the raw bytes are kept (identity uses
/// them; display is lossy).
#[test]
fn test_ita36_invalid_utf8_kept_raw() {
    let mut c = fixtures::g502();
    c.name = vec![0xC3, 0x28, b'G', 0xFF];
    c.serial = vec![0xFE, 0x01];
    let parsed = parse_controller(&blob::controller(&c, 4), 4).unwrap();
    assert_eq!(parsed.name, c.name);
    assert_eq!(parsed.serial, c.serial);
}

/// ITA36 (test 3): a negative or out-of-range active mode is refused.
#[test]
fn test_ita36_active_mode_out_of_range_refused() {
    let c = fixtures::g502();
    let (wire, o) = blob::controller_with_offsets(&c, 4);
    for bad in [-1i32, i32::MIN, c.modes.len() as i32, i32::MAX] {
        let mut w = wire.clone();
        w[o.active_mode..o.active_mode + 4].copy_from_slice(&bad.to_le_bytes());
        assert_eq!(
            parse_controller(&w, 4),
            Err(CodecError::BadActiveMode),
            "active mode {bad}"
        );
    }
    let last = c.modes.len() as i32 - 1;
    let mut w = wire;
    w[o.active_mode..o.active_mode + 4].copy_from_slice(&last.to_le_bytes());
    assert_eq!(parse_controller(&w, 4).unwrap().active_mode, last as usize);
}

/// ITA36 (test 3): a device with no mode has no valid active mode and is refused.
#[test]
fn test_ita36_no_mode_refused() {
    let mut c = fixtures::receiver();
    c.modes.clear();
    c.active_mode = 0;
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::BadActiveMode)
    );
}

/// ITA36 (test 3): a colour count different from the LED count is refused.
#[test]
fn test_ita36_color_count_mismatch_refused() {
    for delta in [-1i64, 1] {
        let mut c = fixtures::g502();
        if delta < 0 {
            c.colors.pop();
        } else {
            c.colors.push(0);
        }
        assert_eq!(
            parse_controller(&blob::controller(&c, 4), 4),
            Err(CodecError::ColorCountMismatch)
        );
    }
}

// ---------------------------------------------------------------------------------------
// Test 3 — every bound at N accepted, N + 1 refused
// ---------------------------------------------------------------------------------------

/// ITA36 (test 3): a string length field (NUL included) of `MAX_STRING_BYTES` is accepted,
/// one more refused.
#[test]
fn test_ita36_string_bound() {
    let mut c = minimal();
    c.description = vec![b'a'; MAX_STRING_BYTES - 1];
    assert_eq!(parse_controller(&blob::controller(&c, 4), 4).unwrap(), c);
    c.description = vec![b'a'; MAX_STRING_BYTES];
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): `MAX_MODES` modes accepted, one more refused.
#[test]
fn test_ita36_modes_bound() {
    let mut c = minimal();
    c.modes = vec![c.modes[0].clone(); MAX_MODES];
    assert!(parse_controller(&blob::controller(&c, 4), 4).is_ok());
    c.modes.push(c.modes[0].clone());
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): `MAX_ZONES` zones accepted, one more refused.
#[test]
fn test_ita36_zones_bound() {
    let mut c = minimal();
    c.zones = vec![c.zones[0].clone(); MAX_ZONES];
    assert!(parse_controller(&blob::controller(&c, 4), 4).is_ok());
    c.zones.push(c.zones[0].clone());
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): `MAX_SEGMENTS` segments per zone accepted (v4), one more refused.
#[test]
fn test_ita36_segments_bound() {
    let mut c = minimal();
    let seg = Segment {
        name: b"s".to_vec(),
        segment_type: 1,
        start_idx: 0,
        leds_count: 1,
    };
    c.zones[0].segments = vec![seg.clone(); MAX_SEGMENTS];
    assert!(parse_controller(&blob::controller(&c, 4), 4).is_ok());
    c.zones[0].segments.push(seg);
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): `MAX_LEDS` LEDs (and as many colours) accepted, one more refused.
#[test]
fn test_ita36_leds_bound() {
    let mut c = minimal();
    c.leds = vec![c.leds[0].clone(); MAX_LEDS];
    c.colors = vec![0; MAX_LEDS];
    assert!(parse_controller(&blob::controller(&c, 4), 4).is_ok());
    c.leds.push(c.leds[0].clone());
    c.colors.push(0);
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): a colours count above `MAX_COLORS` is refused (the bound is checked
/// before the LED comparison) and a mode with `MAX_COLORS` colours is accepted, one more
/// refused.
#[test]
fn test_ita36_colors_bound() {
    let c = minimal();
    let (mut wire, o) = blob::controller_with_offsets(&c, 4);
    u16_at(&mut wire, o.colors_count, (MAX_COLORS + 1) as u16);
    wire.truncate(o.colors_count + 2);
    wire.extend(std::iter::repeat_n(0u8, 4 * (MAX_COLORS + 1)));
    blob::fix_size(&mut wire);
    assert_eq!(parse_controller(&wire, 4), Err(CodecError::Bound));

    let mut c = minimal();
    c.modes[0].colors = vec![RED; MAX_COLORS];
    assert!(parse_controller(&blob::controller(&c, 4), 4).is_ok());
    c.modes[0].colors.push(RED);
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4),
        Err(CodecError::Bound)
    );
}

/// ITA36 (test 3): a 1×16 381 matrix (`matrix_len` 65 532) is accepted; 16 382 cells cannot
/// be framed by the `u16` length, so the encoder refuses them.
#[test]
fn test_ita36_matrix_cells_bound() {
    let mut c = minimal();
    c.zones[0].matrix = Some(Matrix {
        height: 1,
        width: MAX_MATRIX_CELLS as u32,
        cells: vec![0; MAX_MATRIX_CELLS],
    });
    let (wire, o) = blob::controller_with_offsets(&c, 4);
    assert_eq!(read_u16(&wire, o.matrix_len[0]), 65_532);
    assert_eq!(parse_controller(&wire, 4).unwrap(), c);
    assert_eq!(encode_controller(&c, 4).unwrap(), wire);

    c.zones[0].matrix = Some(Matrix {
        height: 1,
        width: MAX_MATRIX_CELLS as u32 + 1,
        cells: vec![0; MAX_MATRIX_CELLS + 1],
    });
    assert!(
        encode_controller(&c, 4).is_err(),
        "16 382 cells are not framable"
    );
}

/// ITA36 (test 3): `matrix_len` 7, 9 and `8 + 4·h·w ± 4` are refused (the rest of the blob is
/// kept aligned so only the matrix rule is broken).
#[test]
fn test_ita36_matrix_len_rule() {
    let c = fixtures::legion(4);
    let (wire, o) = blob::controller_with_offsets(&c, 4);
    let at = o.matrix_len[0];
    let len = usize::from(read_u16(&wire, at));
    assert_eq!(len, 8 + 4 * 6 * 22);
    let cells_end = at + 2 + len;

    // + 4: one extra cell on the wire, h·w unchanged.
    let mut plus = wire.clone();
    u16_at(&mut plus, at, (len + 4) as u16);
    plus.splice(cells_end..cells_end, [0u8; 4]);
    blob::fix_size(&mut plus);
    assert_eq!(parse_controller(&plus, 4), Err(CodecError::BadMatrix));

    // − 4: one cell missing.
    let mut minus = wire.clone();
    u16_at(&mut minus, at, (len - 4) as u16);
    minus.drain(cells_end - 4..cells_end);
    blob::fix_size(&mut minus);
    assert_eq!(parse_controller(&minus, 4), Err(CodecError::BadMatrix));

    // 7 and 9: not framable as `8 + 4·h·w`.
    for odd in [7usize, 9] {
        let mut w = wire.clone();
        u16_at(&mut w, at, odd as u16);
        w.splice(at + 2..cells_end, std::iter::repeat_n(0u8, odd));
        blob::fix_size(&mut w);
        assert_eq!(parse_controller(&w, 4), Err(CodecError::BadMatrix), "{odd}");
    }

    // 8 with h·w overflowing: refused, never a wrapped product.
    let mut w = wire;
    u16_at(&mut w, at, 8);
    let mut hw = Vec::new();
    hw.extend_from_slice(&u32::MAX.to_le_bytes());
    hw.extend_from_slice(&u32::MAX.to_le_bytes());
    w.splice(at + 2..cells_end, hw);
    blob::fix_size(&mut w);
    assert_eq!(parse_controller(&w, 4), Err(CodecError::BadMatrix));
}

/// ITA36 (test 3): `matrix_len` 0 is no matrix; `8` with `h = w = 0` is an empty matrix.
#[test]
fn test_ita36_matrix_len_zero_and_empty() {
    let mut c = minimal();
    assert_eq!(
        parse_controller(&blob::controller(&c, 4), 4).unwrap().zones[0].matrix,
        None
    );
    c.zones[0].matrix = Some(Matrix::default());
    let (wire, o) = blob::controller_with_offsets(&c, 4);
    assert_eq!(read_u16(&wire, o.matrix_len[0]), 8);
    assert_eq!(parse_controller(&wire, 4).unwrap(), c);
}

// ---------------------------------------------------------------------------------------
// Test 2 — property tests (hostile server)
// ---------------------------------------------------------------------------------------

fn name_strategy() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(1u8..=255, 0..12)
}

fn mode_strategy(protocol: u32) -> impl Strategy<Value = Mode> {
    (
        name_strategy(),
        any::<i32>(),
        any::<u32>(),
        proptest::array::uniform8(any::<u32>()),
        proptest::array::uniform3(any::<u32>()),
        proptest::collection::vec(any::<u32>(), 0..4),
    )
        .prop_map(move |(name, value, flags, a, b, colors)| Mode {
            name,
            value,
            flags,
            speed_min: a[0],
            speed_max: a[1],
            brightness_min: if protocol >= 3 { a[2] } else { 0 },
            brightness_max: if protocol >= 3 { a[3] } else { 0 },
            colors_min: a[4],
            colors_max: a[5],
            speed: a[6],
            brightness: if protocol >= 3 { a[7] } else { 0 },
            direction: b[0],
            color_mode: b[1],
            colors,
        })
}

fn zone_strategy(protocol: u32) -> impl Strategy<Value = Zone> {
    (
        name_strategy(),
        any::<i32>(),
        proptest::array::uniform3(any::<u32>()),
        proptest::option::of((0u32..4, 0u32..4)),
        proptest::collection::vec(
            (name_strategy(), any::<i32>(), any::<u32>(), any::<u32>()),
            0..3,
        ),
    )
        .prop_map(move |(name, zone_type, n, matrix, segs)| Zone {
            name,
            zone_type,
            leds_min: n[0],
            leds_max: n[1],
            leds_count: n[2],
            matrix: matrix.map(|(h, w)| Matrix {
                height: h,
                width: w,
                cells: (0..h * w).collect(),
            }),
            segments: if protocol >= 4 {
                segs.into_iter()
                    .map(|(name, segment_type, start_idx, leds_count)| Segment {
                        name,
                        segment_type,
                        start_idx,
                        leds_count,
                    })
                    .collect()
            } else {
                Vec::new()
            },
        })
}

fn controller_strategy(protocol: u32) -> impl Strategy<Value = Controller> {
    (
        any::<i32>(),
        proptest::array::uniform6(name_strategy()),
        proptest::collection::vec(mode_strategy(protocol), 1..4),
        any::<proptest::sample::Index>(),
        proptest::collection::vec(zone_strategy(protocol), 0..3),
        proptest::collection::vec((name_strategy(), any::<u32>(), any::<u32>()), 0..6),
    )
        .prop_map(|(device_type, s, modes, active, zones, leds)| {
            let active_mode = active.index(modes.len());
            Controller {
                device_type,
                name: s[0].clone(),
                vendor: s[1].clone(),
                description: s[2].clone(),
                version: s[3].clone(),
                serial: s[4].clone(),
                location: s[5].clone(),
                modes,
                active_mode,
                zones,
                colors: leds.iter().map(|l| l.2).collect(),
                leds: leds
                    .into_iter()
                    .map(|(name, value, _)| Led { name, value })
                    .collect(),
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// ITA36 (test 2): any byte string as a controller reply gives `Ok` or a typed `Err`,
    /// never a panic (and every allocation is bounded before `Vec::with_capacity`).
    #[test]
    fn prop_ita36_parse_controller_never_panics(
        bytes in proptest::collection::vec(any::<u8>(), 0..2048),
        protocol in 0u32..6,
    ) {
        let _ = parse_controller(&bytes, protocol);
    }

    /// ITA36 (test 2): arbitrary bytes with a consistent leading size field (the parser gets
    /// past the first check) never panic either.
    #[test]
    fn prop_ita36_parse_controller_sized_garbage_never_panics(
        mut bytes in proptest::collection::vec(any::<u8>(), 4..4096),
        protocol in 3u32..5,
    ) {
        blob::fix_size(&mut bytes);
        let _ = parse_controller(&bytes, protocol);
    }

    /// ITA36 (test 2): the other decoders never panic on arbitrary bytes.
    #[test]
    fn prop_ita36_other_decoders_never_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        protocol in 0u32..6,
    ) {
        let _ = parse_mode_record(&bytes, protocol);
        let _ = parse_u32_reply(&bytes);
        let _ = parse_controller_count(&bytes);
        if let Ok(h) = <[u8; 16]>::try_from(bytes.get(..16).unwrap_or(&[])) {
            let _ = Header::decode(&h);
        }
    }

    /// ITA36 (test 2): a truncated valid blob is refused, with or without a fixed size field.
    #[test]
    fn prop_ita36_truncated_blob_refused(cut in any::<proptest::sample::Index>(), protocol in 3u32..5) {
        let wire = blob::controller(&fixtures::legion(protocol), protocol);
        let k = cut.index(wire.len());
        prop_assert!(parse_controller(&wire[..k], protocol).is_err());
        let mut fixed = wire[..k.max(4)].to_vec();
        blob::fix_size(&mut fixed);
        prop_assert!(parse_controller(&fixed, protocol).is_err());
    }

    /// ITA36 (test 2): an inflated count or string length is refused.
    #[test]
    fn prop_ita36_inflated_counts_refused(which in 0usize..5, delta in 1u16..6, protocol in 3u32..5) {
        let c = fixtures::legion(protocol);
        let (mut wire, o) = blob::controller_with_offsets(&c, protocol);
        let at = [o.modes_count, o.zones_count, o.leds_count, o.colors_count, o.name_len][which];
        let v = read_u16(&wire, at).saturating_add(delta);
        u16_at(&mut wire, at, v);
        prop_assert!(parse_controller(&wire, protocol).is_err());
    }

    /// ITA36 (test 2): a deflated count is refused (wrong counts leave trailing or misread
    /// bytes).
    #[test]
    fn prop_ita36_deflated_counts_refused(which in 0usize..4, delta in 1u16..4, protocol in 3u32..5) {
        let c = fixtures::legion(protocol);
        let (mut wire, o) = blob::controller_with_offsets(&c, protocol);
        let at = [o.modes_count, o.zones_count, o.leds_count, o.colors_count][which];
        let v = read_u16(&wire, at).saturating_sub(delta);
        u16_at(&mut wire, at, v);
        prop_assert!(parse_controller(&wire, protocol).is_err());
    }

    /// ITA36 (test 2): generated devices within the bounds encode byte-exactly like the wire
    /// writer and round-trip through the parser.
    #[test]
    fn prop_ita36_encode_parse_round_trip_v4(c in controller_strategy(4)) {
        let wire = blob::controller(&c, 4);
        prop_assert_eq!(encode_controller(&c, 4).unwrap(), wire.clone());
        prop_assert_eq!(parse_controller(&wire, 4).unwrap(), c);
    }

    /// ITA36 (test 2): the same in v3 (no segments, brightness fields absent).
    #[test]
    fn prop_ita36_encode_parse_round_trip_v3(c in controller_strategy(3)) {
        let wire = blob::controller(&c, 3);
        prop_assert_eq!(encode_controller(&c, 3).unwrap(), wire.clone());
        prop_assert_eq!(parse_controller(&wire, 3).unwrap(), c);
    }

    /// ITA36 (test 2): every generated mode record re-encodes byte-identically.
    #[test]
    fn prop_ita36_mode_record_round_trip(m in mode_strategy(4), protocol in 3u32..5) {
        let wire = blob::mode_record(&m, protocol);
        let parsed = parse_mode_record(&wire, protocol).unwrap();
        prop_assert_eq!(encode_mode_record(&parsed, protocol).unwrap(), wire);
    }
}
