//! Text codec of the pairing record stored by the daemon under `/var/lib/soos/proximity/`
//! (ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"). Pure: the file I/O, the
//! `0600` mode and the symlink refusal belong to the daemon's `PairingStore`.
//!
//! One canonical form, four `\n`-terminated lines in this order:
//!
//! ```text
//! soos-proximity-pairing v1
//! id=<32 lowercase hex digits>
//! address=<XX:XX:XX:XX:XX:XX, uppercase>
//! public_key=<130 lowercase hex digits, uncompressed SEC1 P-256>
//! ```
//!
//! Anything else (another order, a missing or extra line, `\r`, another case, a reserved address,
//! a compressed key) is refused. Errors name the faulty field only, never its value.

use std::fmt;

use crate::device::{
    DeviceError, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, PUBLIC_KEY_LEN,
};

/// First line of a record.
pub const RECORD_HEADER: &str = "soos-proximity-pairing v1";
/// Largest record accepted by [`decode_record`] (the canonical form is 230 bytes).
pub const MAX_RECORD_LEN: usize = 512;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// A refused pairing record. Carries no field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// Longer than [`MAX_RECORD_LEN`].
    TooLong {
        /// Length received.
        actual: usize,
    },
    /// Not UTF-8, or the first line is not [`RECORD_HEADER`].
    Header,
    /// A line is missing, out of order, unterminated or malformed.
    Field(&'static str),
    /// A field has the right shape but an invalid value.
    Device(DeviceError),
    /// Content after the last field.
    Trailing,
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong { actual } => write!(
                f,
                "proximity pairing record is {actual} bytes, at most {MAX_RECORD_LEN} allowed"
            ),
            Self::Header => f.write_str("proximity pairing record has no valid header"),
            Self::Field(name) => write!(f, "proximity pairing record field '{name}' is invalid"),
            Self::Device(_) => f.write_str("proximity pairing record holds an invalid device"),
            Self::Trailing => f.write_str("proximity pairing record has trailing content"),
        }
    }
}

impl std::error::Error for RecordError {}

/// Encodes a device in the canonical record form.
#[must_use]
pub fn encode_record(device: &PairedDevice) -> String {
    let mut out = String::with_capacity(256);
    out.push_str(RECORD_HEADER);
    out.push_str("\nid=");
    out.push_str(&device.id().to_hex());
    out.push_str("\naddress=");
    out.push_str(&device.identity_address().to_bluez_string());
    out.push_str("\npublic_key=");
    for byte in device.public_key().as_bytes() {
        out.push(char::from(
            HEX.get(usize::from(byte >> 4)).copied().unwrap_or(b'0'),
        ));
        out.push(char::from(
            HEX.get(usize::from(byte & 0x0F)).copied().unwrap_or(b'0'),
        ));
    }
    out.push('\n');
    out
}

/// Decodes a record; only the canonical form of [`encode_record`] is accepted.
pub fn decode_record(bytes: &[u8]) -> Result<PairedDevice, RecordError> {
    if bytes.len() > MAX_RECORD_LEN {
        return Err(RecordError::TooLong {
            actual: bytes.len(),
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RecordError::Header)?;
    let rest = text
        .strip_prefix(RECORD_HEADER)
        .and_then(|r| r.strip_prefix('\n'))
        .ok_or(RecordError::Header)?;
    let (id, rest) = field(rest, "id")?;
    let (address, rest) = field(rest, "address")?;
    let (key, rest) = field(rest, "public_key")?;
    if !rest.is_empty() {
        return Err(RecordError::Trailing);
    }
    let id = DeviceId::parse_hex(id).map_err(RecordError::Device)?;
    if address != address.to_ascii_uppercase() {
        return Err(RecordError::Field("address"));
    }
    let address = IdentityAddress::parse(address).map_err(RecordError::Device)?;
    let key =
        DevicePublicKey::from_sec1_uncompressed(&decode_key(key)?).map_err(RecordError::Device)?;
    Ok(PairedDevice::new(id, address, key))
}

/// Splits `name=value\n` off the front of `text`.
fn field<'a>(text: &'a str, name: &'static str) -> Result<(&'a str, &'a str), RecordError> {
    let (line, rest) = text.split_once('\n').ok_or(RecordError::Field(name))?;
    let value = line
        .strip_prefix(name)
        .and_then(|l| l.strip_prefix('='))
        .ok_or(RecordError::Field(name))?;
    if value.contains('\r') {
        return Err(RecordError::Field(name));
    }
    Ok((value, rest))
}

/// 130 lowercase hex digits to 65 bytes.
fn decode_key(text: &str) -> Result<[u8; PUBLIC_KEY_LEN], RecordError> {
    let bytes = text.as_bytes();
    if bytes.len() != PUBLIC_KEY_LEN.saturating_mul(2) {
        return Err(RecordError::Field("public_key"));
    }
    let mut out = [0_u8; PUBLIC_KEY_LEN];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, [hi, lo]) in out.iter_mut().zip(pairs) {
        match (lower_hex(*hi), lower_hex(*lo)) {
            (Some(hi), Some(lo)) => *slot = (hi << 4) | lo,
            _ => return Err(RecordError::Field("public_key")),
        }
    }
    Ok(out)
}

fn lower_hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => c.checked_sub(b'0'),
        b'a'..=b'f' => c.checked_sub(b'a').and_then(|v| v.checked_add(10)),
        _ => None,
    }
}
