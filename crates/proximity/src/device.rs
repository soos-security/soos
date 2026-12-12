//! Bounded paired-device types. Every field is a fixed-size array, so a record has a fixed size.
//! The identity address and the public key are redacted in `Debug` (ADR 2026-12-12: no device
//! address or key is ever logged).

use std::fmt;

/// Length of a [`DeviceId`] in bytes.
pub const DEVICE_ID_LEN: usize = 16;
/// Length of an [`IdentityAddress`] in bytes.
pub const IDENTITY_ADDRESS_LEN: usize = 6;
/// Length of a [`DevicePublicKey`]: an uncompressed SEC1 P-256 point.
pub const PUBLIC_KEY_LEN: usize = 65;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// A refused device value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    /// The device id is not exactly 32 hex digits.
    DeviceIdLength,
    /// The device id has a character outside `0-9a-f`.
    DeviceIdNotHex,
    /// The address is not `XX:XX:XX:XX:XX:XX`.
    AddressFormat,
    /// The address is all-zero or broadcast.
    AddressReserved,
    /// The public key does not have 65 bytes.
    PublicKeyLength {
        /// Length received.
        actual: usize,
    },
    /// The public key is not an uncompressed point (first byte `0x04`).
    PublicKeyNotUncompressed,
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceIdLength => f.write_str("proximity device id must be 32 hex digits"),
            Self::DeviceIdNotHex => {
                f.write_str("proximity device id must use lowercase hex digits only")
            }
            Self::AddressFormat => {
                f.write_str("Bluetooth identity address must be six hex octets separated by ':'")
            }
            Self::AddressReserved => {
                f.write_str("Bluetooth identity address is reserved (all-zero or broadcast)")
            }
            Self::PublicKeyLength { actual } => write!(
                f,
                "proximity device public key must be {PUBLIC_KEY_LEN} bytes, got {actual}"
            ),
            Self::PublicKeyNotUncompressed => {
                f.write_str("proximity device public key must be an uncompressed SEC1 P-256 point")
            }
        }
    }
}

impl std::error::Error for DeviceError {}

/// Random handle of a paired device, chosen by the PC at pairing. Not a hardware identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceId([u8; DEVICE_ID_LEN]);

impl DeviceId {
    /// Wraps raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; DEVICE_ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DEVICE_ID_LEN] {
        &self.0
    }

    /// 32 lowercase hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        let mut out = String::with_capacity(DEVICE_ID_LEN.saturating_mul(2));
        for byte in self.0 {
            out.push(char::from(
                HEX.get(usize::from(byte >> 4)).copied().unwrap_or(b'0'),
            ));
            out.push(char::from(
                HEX.get(usize::from(byte & 0x0F)).copied().unwrap_or(b'0'),
            ));
        }
        out
    }

    /// Parses exactly 32 lowercase hex digits (one canonical spelling).
    pub fn parse_hex(text: &str) -> Result<Self, DeviceError> {
        let bytes = text.as_bytes();
        if bytes.len() != DEVICE_ID_LEN.saturating_mul(2) {
            return Err(DeviceError::DeviceIdLength);
        }
        let mut out = [0_u8; DEVICE_ID_LEN];
        let (pairs, _) = bytes.as_chunks::<2>();
        for (slot, [hi, lo]) in out.iter_mut().zip(pairs) {
            match (lower_hex(*hi), lower_hex(*lo)) {
                (Some(hi), Some(lo)) => *slot = (hi << 4) | lo,
                _ => return Err(DeviceError::DeviceIdNotHex),
            }
        }
        Ok(Self(out))
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

fn lower_hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => c.checked_sub(b'0'),
        b'a'..=b'f' => c.checked_sub(b'a').and_then(|v| v.checked_add(10)),
        _ => None,
    }
}

fn any_hex(c: u8) -> Option<u8> {
    lower_hex(c.to_ascii_lowercase())
}

/// Bluetooth identity address of the bonded device (public or static random; BlueZ resolves the
/// private addresses with the stored IRK). Redacted in `Debug`; no `Display`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentityAddress([u8; IDENTITY_ADDRESS_LEN]);

impl IdentityAddress {
    /// Parses `XX:XX:XX:XX:XX:XX` (hex digits of either case); refuses all-zero and broadcast.
    pub fn parse(text: &str) -> Result<Self, DeviceError> {
        let mut out = [0_u8; IDENTITY_ADDRESS_LEN];
        let mut parts = text.split(':');
        for slot in &mut out {
            let part = parts.next().ok_or(DeviceError::AddressFormat)?;
            *slot = match part.as_bytes() {
                [hi, lo] => match (any_hex(*hi), any_hex(*lo)) {
                    (Some(hi), Some(lo)) => (hi << 4) | lo,
                    _ => return Err(DeviceError::AddressFormat),
                },
                _ => return Err(DeviceError::AddressFormat),
            };
        }
        if parts.next().is_some() {
            return Err(DeviceError::AddressFormat);
        }
        if out == [0; IDENTITY_ADDRESS_LEN] || out == [0xFF; IDENTITY_ADDRESS_LEN] {
            return Err(DeviceError::AddressReserved);
        }
        Ok(Self(out))
    }

    /// Raw bytes, most significant first.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; IDENTITY_ADDRESS_LEN] {
        &self.0
    }

    /// The uppercase form BlueZ uses in object paths and `Address`; for the adapter only, never
    /// for a log line.
    #[must_use]
    pub fn to_bluez_string(&self) -> String {
        const UPPER: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = String::with_capacity(17);
        for (i, byte) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(':');
            }
            out.push(char::from(
                UPPER.get(usize::from(byte >> 4)).copied().unwrap_or(b'0'),
            ));
            out.push(char::from(
                UPPER.get(usize::from(byte & 0x0F)).copied().unwrap_or(b'0'),
            ));
        }
        out
    }
}

impl fmt::Debug for IdentityAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IdentityAddress(<redacted>)")
    }
}

/// App-level public key of the device (Android Keystore, StrongBox when present): an
/// uncompressed SEC1 P-256 point. Not a secret, but identifying: redacted in `Debug`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DevicePublicKey([u8; PUBLIC_KEY_LEN]);

impl DevicePublicKey {
    /// Accepts exactly 65 bytes starting with `0x04`. The curve check belongs to the verifier of
    /// sub-issue C (#684).
    pub fn from_sec1_uncompressed(bytes: &[u8]) -> Result<Self, DeviceError> {
        let array: [u8; PUBLIC_KEY_LEN] =
            bytes.try_into().map_err(|_| DeviceError::PublicKeyLength {
                actual: bytes.len(),
            })?;
        if array.first() != Some(&0x04) {
            return Err(DeviceError::PublicKeyNotUncompressed);
        }
        Ok(Self(array))
    }

    /// Raw SEC1 bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for DevicePublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DevicePublicKey(<redacted>)")
    }
}

/// One paired device: random id, identity address and app public key. Fixed size.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PairedDevice {
    id: DeviceId,
    identity_address: IdentityAddress,
    public_key: DevicePublicKey,
}

impl PairedDevice {
    /// Builds a record from already validated parts.
    #[must_use]
    pub const fn new(
        id: DeviceId,
        identity_address: IdentityAddress,
        public_key: DevicePublicKey,
    ) -> Self {
        Self {
            id,
            identity_address,
            public_key,
        }
    }

    /// Random device handle.
    #[must_use]
    pub const fn id(&self) -> &DeviceId {
        &self.id
    }

    /// Bluetooth identity address.
    #[must_use]
    pub const fn identity_address(&self) -> &IdentityAddress {
        &self.identity_address
    }

    /// App-level public key.
    #[must_use]
    pub const fn public_key(&self) -> &DevicePublicKey {
        &self.public_key
    }
}

impl fmt::Debug for PairedDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairedDevice")
            .field("id", &self.id)
            .field("identity_address", &self.identity_address)
            .field("public_key", &self.public_key)
            .finish()
    }
}
