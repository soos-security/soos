//! PXY1, PXY2: bounded paired-device types; addresses and keys never appear in `Debug`.

use soos_proximity::{
    DeviceError, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, DEVICE_ID_LEN,
    PUBLIC_KEY_LEN,
};

fn key_bytes() -> [u8; PUBLIC_KEY_LEN] {
    let mut key = [0xA7_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    key
}

/// PXY1: the device id is exactly 16 bytes and round-trips through 32 lowercase hex digits.
#[test]
fn test_pxy1_device_id_hex_roundtrip_and_bounds() {
    let id = DeviceId::from_bytes([0x0F; DEVICE_ID_LEN]);
    let hex = id.to_hex();
    assert_eq!(hex, "0f".repeat(DEVICE_ID_LEN));
    assert_eq!(DeviceId::parse_hex(&hex).unwrap(), id);
    assert_eq!(
        DeviceId::parse_hex("0f0f").unwrap_err(),
        DeviceError::DeviceIdLength
    );
    assert_eq!(
        DeviceId::parse_hex(&"0F".repeat(DEVICE_ID_LEN)).unwrap_err(),
        DeviceError::DeviceIdNotHex,
        "uppercase hex is refused: one canonical spelling"
    );
    assert_eq!(
        DeviceId::parse_hex(&"zz".repeat(DEVICE_ID_LEN)).unwrap_err(),
        DeviceError::DeviceIdNotHex
    );
    let long = "0".repeat(10 * 1024);
    assert_eq!(
        DeviceId::parse_hex(&long).unwrap_err(),
        DeviceError::DeviceIdLength
    );
}

/// PXY1: identity addresses parse only as `XX:XX:XX:XX:XX:XX`; all-zero and broadcast refused.
#[test]
fn test_pxy1_identity_address_parsing_is_strict() {
    let addr = IdentityAddress::parse("a0:b1:C2:d3:E4:f5").unwrap();
    assert_eq!(addr.to_bluez_string(), "A0:B1:C2:D3:E4:F5");
    assert_eq!(addr.as_bytes(), &[0xA0, 0xB1, 0xC2, 0xD3, 0xE4, 0xF5]);
    for bad in [
        "",
        "A0:B1:C2:D3:E4",
        "A0:B1:C2:D3:E4:F5:00",
        "A0-B1-C2-D3-E4-F5",
        "A0:B1:C2:D3:E4:G5",
        "A0:B1:C2:D3:E4:F",
        " A0:B1:C2:D3:E4:F5",
        "A0B1C2D3E4F5",
    ] {
        assert_eq!(
            IdentityAddress::parse(bad).unwrap_err(),
            DeviceError::AddressFormat,
            "{bad:?} must be refused"
        );
    }
    for reserved in ["00:00:00:00:00:00", "FF:FF:FF:FF:FF:FF"] {
        assert_eq!(
            IdentityAddress::parse(reserved).unwrap_err(),
            DeviceError::AddressReserved
        );
    }
}

/// PXY1: the device public key is an uncompressed SEC1 P-256 point (65 bytes, prefix 0x04).
#[test]
fn test_pxy1_public_key_is_uncompressed_p256_point() {
    let key = DevicePublicKey::from_sec1_uncompressed(&key_bytes()).unwrap();
    assert_eq!(key.as_bytes(), &key_bytes());
    assert_eq!(
        DevicePublicKey::from_sec1_uncompressed(&key_bytes()[..64]).unwrap_err(),
        DeviceError::PublicKeyLength { actual: 64 }
    );
    let mut too_long = key_bytes().to_vec();
    too_long.push(0);
    assert_eq!(
        DevicePublicKey::from_sec1_uncompressed(&too_long).unwrap_err(),
        DeviceError::PublicKeyLength { actual: 66 }
    );
    let mut compressed = key_bytes();
    compressed[0] = 0x02;
    assert_eq!(
        DevicePublicKey::from_sec1_uncompressed(&compressed).unwrap_err(),
        DeviceError::PublicKeyNotUncompressed
    );
}

/// PXY2: `Debug` of an address, a key and a paired device never shows the address or key bytes.
#[test]
fn test_pxy2_debug_redacts_address_and_key() {
    let addr = IdentityAddress::parse("A0:B1:C2:D3:E4:F5").unwrap();
    let key = DevicePublicKey::from_sec1_uncompressed(&key_bytes()).unwrap();
    let device = PairedDevice::new(DeviceId::from_bytes([0x11; DEVICE_ID_LEN]), addr, key);
    assert_eq!(device.identity_address(), &addr);
    assert_eq!(device.public_key(), &key);
    assert_eq!(device.id(), &DeviceId::from_bytes([0x11; DEVICE_ID_LEN]));
    for text in [
        format!("{addr:?}"),
        format!("{key:?}"),
        format!("{device:?}"),
        format!("{device:#?}"),
    ] {
        let upper = text.to_ascii_uppercase();
        for needle in ["A0", "B1", "C2:D3", "E4", "F5", "A7", "167"] {
            assert!(
                !upper.contains(needle),
                "Debug output leaks `{needle}`: {text}"
            );
        }
        assert!(text.contains("redacted"), "{text}");
    }
}

/// PXY1: device errors have specific English messages.
#[test]
fn test_pxy1_device_error_messages_are_english() {
    for (err, needle) in [
        (DeviceError::DeviceIdLength, "device id"),
        (DeviceError::DeviceIdNotHex, "hex"),
        (DeviceError::AddressFormat, "address"),
        (DeviceError::AddressReserved, "reserved"),
        (DeviceError::PublicKeyLength { actual: 3 }, "65"),
        (DeviceError::PublicKeyNotUncompressed, "uncompressed"),
    ] {
        let text = err.to_string();
        assert!(text.contains(needle), "{text:?} must mention {needle:?}");
        let _: &dyn std::error::Error = &err;
    }
}
