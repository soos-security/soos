//! Text codec of the pairing record stored by the daemon under `/var/lib/soos/proximity/`
//! (ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"). Pure: the file I/O, the
//! `0600` mode and the symlink refusal belong to the daemon's `PairingStore`.
//!
//! One canonical form per version, `\n`-terminated lines in this order:
//!
//! ```text
//! soos-proximity-pairing v1
//! id=<32 lowercase hex digits>
//! address=<XX:XX:XX:XX:XX:XX, uppercase>
//! public_key=<130 lowercase hex digits, uncompressed SEC1 P-256>
//! ```
//!
//! Version 2 (GitHub #682, ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone
//! Contract") has the header `soos-proximity-pairing v2`, the same three fields, then the
//! calibrated thresholds `near_dbm=<decimal>` and `away_dbm=<decimal>` (canonical: `-73`, never
//! `-073`, `+5` or a space), which must pass [`RssiThresholds::new`]. A record without
//! thresholds is always written as v1, so v1 readers keep working with it.
//!
//! Anything else (another order, a missing or extra line, `\r`, another case, a reserved address,
//! a compressed key) is refused. Errors name the faulty field only, never its value.

use std::fmt;

use crate::calibration::RssiThresholds;
use crate::config::ProximityConfig;
use crate::device::{
    DeviceError, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, PUBLIC_KEY_LEN,
};

/// First line of a version 1 record (no calibrated thresholds).
pub const RECORD_HEADER: &str = "soos-proximity-pairing v1";
/// First line of a version 2 record (calibrated thresholds).
pub const RECORD_HEADER_V2: &str = "soos-proximity-pairing v2";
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

/// A stored pairing: the device and, since v2, its calibrated thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingRecord {
    device: PairedDevice,
    thresholds: Option<RssiThresholds>,
}

impl PairingRecord {
    /// A record; `thresholds` is `None` for an uncalibrated (v1) pairing.
    #[must_use]
    pub const fn new(device: PairedDevice, thresholds: Option<RssiThresholds>) -> Self {
        Self { device, thresholds }
    }

    /// The paired device.
    #[must_use]
    pub const fn device(&self) -> &PairedDevice {
        &self.device
    }

    /// The calibrated thresholds, `None` for a v1 record.
    #[must_use]
    pub const fn thresholds(&self) -> Option<RssiThresholds> {
        self.thresholds
    }

    /// The monitor configuration: the defaults with the calibrated thresholds applied.
    #[must_use]
    pub fn proximity_config(&self) -> ProximityConfig {
        let defaults = ProximityConfig::default();
        self.thresholds.map_or(defaults, |t| t.apply(defaults))
    }
}

/// Encodes a device in the canonical v1 record form.
#[must_use]
pub fn encode_record(device: &PairedDevice) -> String {
    encode_with_header(device, RECORD_HEADER)
}

/// Encodes a pairing record: v2 with thresholds, v1 (identical to [`encode_record`]) without.
#[must_use]
pub fn encode_pairing_record(record: &PairingRecord) -> String {
    match record.thresholds {
        None => encode_record(&record.device),
        Some(thresholds) => {
            let mut out = encode_with_header(&record.device, RECORD_HEADER_V2);
            out.push_str("near_dbm=");
            out.push_str(&thresholds.near_dbm().to_string());
            out.push_str("\naway_dbm=");
            out.push_str(&thresholds.away_dbm().to_string());
            out.push('\n');
            out
        }
    }
}

fn encode_with_header(device: &PairedDevice, header: &str) -> String {
    let mut out = String::with_capacity(256);
    out.push_str(header);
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

/// Decodes a v1 or v2 record and returns its device; only the canonical forms of
/// [`encode_record`] and [`encode_pairing_record`] are accepted.
pub fn decode_record(bytes: &[u8]) -> Result<PairedDevice, RecordError> {
    decode_pairing_record(bytes).map(|record| record.device)
}

/// Decodes a v1 record (thresholds `None`) or a v2 record (thresholds checked).
pub fn decode_pairing_record(bytes: &[u8]) -> Result<PairingRecord, RecordError> {
    if bytes.len() > MAX_RECORD_LEN {
        return Err(RecordError::TooLong {
            actual: bytes.len(),
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RecordError::Header)?;
    let (v2, rest) = if let Some(rest) = text.strip_prefix(RECORD_HEADER) {
        (false, rest)
    } else if let Some(rest) = text.strip_prefix(RECORD_HEADER_V2) {
        (true, rest)
    } else {
        return Err(RecordError::Header);
    };
    let rest = rest.strip_prefix('\n').ok_or(RecordError::Header)?;
    let (id, rest) = field(rest, "id")?;
    let (address, rest) = field(rest, "address")?;
    let (key, rest) = field(rest, "public_key")?;
    let (thresholds, rest) = if v2 {
        let (near, rest) = field(rest, "near_dbm")?;
        let (away, rest) = field(rest, "away_dbm")?;
        let near = canonical_dbm(near).ok_or(RecordError::Field("near_dbm"))?;
        let away = canonical_dbm(away).ok_or(RecordError::Field("away_dbm"))?;
        let thresholds = RssiThresholds::new(near, away).ok_or(RecordError::Field("thresholds"))?;
        (Some(thresholds), rest)
    } else {
        (None, rest)
    };
    if !rest.is_empty() {
        return Err(RecordError::Trailing);
    }
    let device = decode_device(id, address, key)?;
    Ok(PairingRecord { device, thresholds })
}

/// A decimal value in its one canonical spelling (`i16::to_string`).
fn canonical_dbm(text: &str) -> Option<i16> {
    let value: i16 = text.parse().ok()?;
    (value.to_string() == text).then_some(value)
}

fn decode_device(id: &str, address: &str, key: &str) -> Result<PairedDevice, RecordError> {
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
