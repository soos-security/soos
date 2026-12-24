//! GitHub #913 finding 3 (matrix THF1): a failed bond is reported by class, with a fixed text
//! and a fixed piece of advice, never with an address, an object path or a bus message.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_bluez_pairing::{bond_error, PairingError};

/// Every class of a failed `Pair`: the BlueZ error name, the variant and its exact text.
const CLASSES: [(&str, PairingError, &str); 5] = [
    (
        "org.bluez.Error.AuthenticationFailed",
        PairingError::BondAuthenticationFailed,
        "bonding failed: authentication failed",
    ),
    (
        "org.bluez.Error.ConnectionAttemptFailed",
        PairingError::BondConnectionFailed,
        "bonding failed: the connection attempt failed",
    ),
    (
        "org.bluez.Error.NotReady",
        PairingError::BondNotReady,
        "bonding failed: the Bluetooth adapter is not ready",
    ),
    (
        "org.bluez.Error.InProgress",
        PairingError::BondInProgress,
        "bonding failed: another pairing is already in progress",
    ),
    (
        "org.bluez.Error.Failed",
        PairingError::BondFailed,
        "bonding failed",
    ),
];

#[test]
fn test_thf1_each_class_has_its_variant_and_fixed_text() {
    for (name, variant, text) in CLASSES {
        assert_eq!(bond_error(name), variant, "{name}");
        assert_eq!(variant.to_string(), text, "{name}");
    }
}

#[test]
fn test_thf1_existing_mappings_are_unchanged() {
    for name in [
        "org.bluez.Error.AuthenticationRejected",
        "org.bluez.Error.AuthenticationCanceled",
        "org.bluez.Error.Canceled",
    ] {
        assert_eq!(bond_error(name), PairingError::Rejected, "{name}");
    }
    assert_eq!(
        bond_error("org.bluez.Error.AlreadyExists"),
        PairingError::AlreadyBonded
    );
    assert_eq!(
        bond_error("org.bluez.Error.AuthenticationTimeout"),
        PairingError::Timeout
    );
}

#[test]
fn test_thf1_any_other_name_is_the_unchanged_other_class() {
    for name in [
        "",
        "org.bluez.Error.InvalidArguments",
        "org.bluez.Error.Failed",
        "org.bluez.Error.authenticationfailed",
        "org.bluez.Error.AuthenticationFailed ",
        "org.freedesktop.DBus.Error.NoReply",
        "AuthenticationFailed",
    ] {
        assert_eq!(bond_error(name), PairingError::BondFailed, "{name:?}");
    }
    assert_eq!(PairingError::BondFailed.to_string(), "bonding failed");
}

#[test]
fn test_thf1_every_bond_class_says_what_to_try() {
    for (name, variant, _) in CLASSES {
        let advice = variant
            .advice()
            .unwrap_or_else(|| panic!("{name} has advice"));
        assert!(
            advice.contains("sudo soos-admin proximity pair"),
            "{name}: the advice names the command to run again"
        );
        assert!(advice.ends_with('.'), "{name}: one full sentence");
    }
    let advices: std::collections::BTreeSet<_> = CLASSES
        .iter()
        .map(|(_, variant, _)| variant.advice().unwrap())
        .collect();
    assert_eq!(
        advices.len(),
        CLASSES.len(),
        "each class has its own advice"
    );
    assert!(PairingError::BondAuthenticationFailed
        .advice()
        .unwrap()
        .contains("remove any old pairing"));
    assert!(PairingError::BondNotReady
        .advice()
        .unwrap()
        .contains("Turn Bluetooth on"));
}

#[test]
fn test_thf1_only_bond_classes_carry_advice() {
    for other in [
        PairingError::BusUnavailable,
        PairingError::Timeout,
        PairingError::AdapterMissing,
        PairingError::AdapterOff,
        PairingError::NoPhoneFound,
        PairingError::SeveralPhones,
        PairingError::AlreadyBonded,
        PairingError::Rejected,
        PairingError::Agent,
        PairingError::ServiceMissing,
        PairingError::CharacteristicMissing,
        PairingError::Malformed,
        PairingError::Call,
        PairingError::DeviceNotFound,
    ] {
        assert_eq!(other.advice(), None, "{other:?}");
    }
}

#[test]
fn test_thf1_no_text_or_advice_carries_device_data() {
    for (_, variant, _) in CLASSES {
        for text in [variant.to_string(), variant.advice().unwrap().to_string()] {
            for forbidden in ["/org/bluez", "dev_", "hci0", "org.bluez.Error", "{", "}"] {
                assert!(!text.contains(forbidden), "{text:?} contains {forbidden}");
            }
            // No Bluetooth address shape (`XX:XX`): no two hex digits on each side of a colon.
            let bytes = text.as_bytes();
            for (i, &b) in bytes.iter().enumerate() {
                if b == b':' && i >= 2 && i + 2 < bytes.len() {
                    let hex = |c: u8| c.is_ascii_hexdigit();
                    assert!(
                        !(hex(bytes[i - 2])
                            && hex(bytes[i - 1])
                            && hex(bytes[i + 1])
                            && hex(bytes[i + 2])),
                        "{text:?} has an address shape"
                    );
                }
            }
        }
    }
}
