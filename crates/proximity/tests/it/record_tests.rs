//! PXY16: the pairing record codec (one canonical text form, bounded, strict).

use proptest::prelude::*;
use soos_proximity::{
    decode_record, encode_record, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice,
    RecordError, DEVICE_ID_LEN, MAX_RECORD_LEN, PUBLIC_KEY_LEN, RECORD_HEADER,
};

fn device() -> PairedDevice {
    let mut key = [0x5C_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    key[64] = 0xE1;
    PairedDevice::new(
        DeviceId::from_bytes([0x3A; DEVICE_ID_LEN]),
        IdentityAddress::parse("c0:ff:ee:12:34:56").unwrap(),
        DevicePublicKey::from_sec1_uncompressed(&key).unwrap(),
    )
}

/// PXY16: encode then decode gives the same device; the text has the fixed four-line shape.
#[test]
fn test_pxy16_record_roundtrip_and_shape() {
    let text = encode_record(&device());
    assert!(text.len() <= MAX_RECORD_LEN);
    let lines: Vec<&str> = text.split_terminator('\n').collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert_eq!(lines[0], RECORD_HEADER);
    assert_eq!(lines[1], format!("id={}", "3a".repeat(DEVICE_ID_LEN)));
    assert_eq!(lines[2], "address=C0:FF:EE:12:34:56");
    assert!(lines[3].starts_with("public_key=04"));
    assert!(text.ends_with('\n'));
    assert_eq!(decode_record(text.as_bytes()).unwrap(), device());
}

/// PXY16: any deviation from the canonical form is refused.
#[test]
fn test_pxy16_record_refuses_non_canonical_input() {
    let good = encode_record(&device());
    assert_eq!(
        decode_record(&vec![b'a'; MAX_RECORD_LEN + 1]).unwrap_err(),
        RecordError::TooLong {
            actual: MAX_RECORD_LEN + 1
        }
    );
    assert_eq!(decode_record(b"").unwrap_err(), RecordError::Header);
    let cases = [
        good.replacen("v1", "v2", 1),
        good.trim_end_matches('\n').to_string(),
        format!("{good}extra=1\n"),
        good.replacen("id=", "ID=", 1),
        good.replacen("address=", "addr=", 1),
        good.replacen("public_key=04", "public_key=03", 1),
        good.replacen("public_key=04", "public_key=0", 1),
        good.replacen("public_key=04", "public_key=04zz", 1),
        good.replacen("address=C0", "address=00:00:00:00:00:00\naddress=C0", 1),
        good.replacen("address=C0:FF:EE:12:34:56", "address=00:00:00:00:00:00", 1),
        good.replace('\n', "\r\n"),
        good.replacen("id=3a", "id=3A", 1),
    ];
    for case in cases {
        assert!(
            decode_record(case.as_bytes()).is_err(),
            "non-canonical record accepted: {case:?}"
        );
    }
    let mut not_utf8 = good.into_bytes();
    not_utf8[30] = 0xFF;
    assert!(decode_record(&not_utf8).is_err());
}

/// PXY16: `RecordError` never echoes an address or key byte.
#[test]
fn test_pxy16_record_error_display_has_no_payload() {
    let text = encode_record(&device()).replacen("public_key=04", "public_key=03", 1);
    let err = decode_record(text.as_bytes()).unwrap_err();
    let shown = format!("{err} {err:?}");
    assert!(
        !shown.contains("C0:FF") && !shown.to_lowercase().contains("5c5c"),
        "{shown}"
    );
}

proptest! {
    /// PXY16: decoding arbitrary bytes never panics.
    #[test]
    fn test_pxy16_record_decode_arbitrary_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..700)) {
        let _ = decode_record(&bytes);
    }
}

// ---------------------------------------------------------------------------------------------
// PXY33: record v2 with the calibrated thresholds (GitHub #682, ADR 2026-12-12 "Proximity
// Pairing, Calibration and the Phone Contract")
// ---------------------------------------------------------------------------------------------

use soos_proximity::{
    decode_pairing_record, encode_pairing_record, PairingRecord, ProximityConfig, RssiThresholds,
    RECORD_HEADER_V2,
};

fn calibrated() -> PairingRecord {
    PairingRecord::new(device(), Some(RssiThresholds::new(-73, -85).unwrap()))
}

/// PXY33: a calibrated record is v2 with two more canonical lines and round-trips.
#[test]
fn test_pxy33_v2_roundtrip_and_shape() {
    let text = encode_pairing_record(&calibrated());
    assert!(text.len() <= MAX_RECORD_LEN);
    let lines: Vec<&str> = text.split_terminator('\n').collect();
    assert_eq!(lines.len(), 6, "{text}");
    assert_eq!(lines[0], RECORD_HEADER_V2);
    assert_eq!(RECORD_HEADER_V2, "soos-proximity-pairing v2");
    assert_eq!(lines[4], "near_dbm=-73");
    assert_eq!(lines[5], "away_dbm=-85");
    let decoded = decode_pairing_record(text.as_bytes()).unwrap();
    assert_eq!(decoded, calibrated());
    assert_eq!(decoded.device(), &device());
    let config = decoded.proximity_config();
    assert_eq!((config.near_dbm, config.away_dbm), (-73, -85));
    assert_eq!(config.validate(), Ok(()));
}

/// PXY33: a v1 record still decodes (thresholds absent: the default configuration), an
/// uncalibrated record encodes as v1 byte for byte, and `decode_record` accepts v2.
#[test]
fn test_pxy33_v1_compatibility() {
    let v1 = encode_record(&device());
    let record = decode_pairing_record(v1.as_bytes()).unwrap();
    assert_eq!(record.thresholds(), None);
    assert_eq!(record.proximity_config(), ProximityConfig::default());
    assert_eq!(encode_pairing_record(&record), v1);
    let v2 = encode_pairing_record(&calibrated());
    assert_eq!(decode_record(v2.as_bytes()).unwrap(), device());
}

/// PXY33: non-canonical thresholds, thresholds outside the clamps, a missing or extra line and
/// a v1 header over v2 lines are refused.
#[test]
fn test_pxy33_v2_refuses_non_canonical_input() {
    let good = encode_pairing_record(&calibrated());
    let cases = [
        good.replacen("near_dbm=-73", "near_dbm=-073", 1),
        good.replacen("near_dbm=-73", "near_dbm= -73", 1),
        good.replacen("near_dbm=-73", "near_dbm=-73.0", 1),
        good.replacen("away_dbm=-85", "away_dbm=+5", 1),
        good.replacen("away_dbm=-85", "away_dbm=-0", 1),
        good.replacen("away_dbm=-85", "away_dbm=", 1),
        good.replacen("near_dbm=-73", "near_dbm=-30", 1),
        good.replacen("away_dbm=-85", "away_dbm=-120", 1),
        good.replacen("away_dbm=-85", "away_dbm=-70", 1),
        good.replacen("near_dbm=-73\n", "", 1),
        good.replacen("away_dbm=-85\n", "", 1),
        good.replacen("away_dbm=", "far_dbm=", 1),
        format!("{good}extra=1\n"),
        good.replacen("v2", "v1", 1),
        good.replacen("v2", "v3", 1),
    ];
    for case in cases {
        assert!(
            decode_pairing_record(case.as_bytes()).is_err()
                && decode_record(case.as_bytes()).is_err(),
            "non-canonical v2 record accepted: {case:?}"
        );
    }
}

proptest! {
    /// PXY33: decoding arbitrary bytes after a v2 header never panics.
    #[test]
    fn test_pxy33_v2_decode_arbitrary_tail(tail in proptest::collection::vec(any::<u8>(), 0..400)) {
        let mut bytes = format!("{RECORD_HEADER_V2}\n").into_bytes();
        bytes.extend_from_slice(&tail);
        let _ = decode_pairing_record(&bytes);
    }
}
