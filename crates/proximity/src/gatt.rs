//! The phone contract of the proximity token (GitHub #682; ADR 2026-12-12 "Proximity Pairing,
//! Calibration and the Phone Contract"; `Docs/PROXIMITY_PAIRING.md`).
//!
//! The soos Android app advertises [`PROXIMITY_SERVICE_UUID`] from a foreground service and
//! serves it as a GATT primary service with one read-only characteristic,
//! [`PROXIMITY_KEY_CHARACTERISTIC_UUID`], whose value is the app's Keystore public key (65-byte
//! uncompressed SEC1 P-256 point) and which needs an encrypted (bonded) link. Pairing refuses a
//! device without this service.

/// 128-bit UUID of the soos proximity service (advertised and served over GATT); lowercase.
pub const PROXIMITY_SERVICE_UUID: &str = "d9c06436-ec18-47d9-af3f-f640b35b969d";
/// 128-bit UUID of the read-only public-key characteristic of that service; lowercase.
pub const PROXIMITY_KEY_CHARACTERISTIC_UUID: &str = "7f194246-4ca5-4327-88c6-81a2ed39e496";
