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

/// 128-bit UUID of the tap-unlock challenge characteristic of the same service (GitHub #684,
/// ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone"); lowercase.
/// Write with response over the encrypted (bonded) link: the PC writes one 71-byte
/// [`crate::ProximityChallenge`] while the owner's session is locked and the phone is `Near`,
/// and only while `[proximity] tap_unlock` is on (off by default: the PC never touches it).
pub const TAP_CHALLENGE_CHARACTERISTIC_UUID: &str = "56db3068-b0d3-4b45-96b9-1d28c70d815e";
/// 128-bit UUID of the tap-unlock response characteristic (GitHub #684); lowercase. Read over
/// the encrypted link: after the owner's tap it holds one [`crate::TapResponse`]
/// ([`crate::RESPONSE_LEN`] bytes) for at most one read, and reads empty otherwise.
pub const TAP_RESPONSE_CHARACTERISTIC_UUID: &str = "abb16876-2c5a-4de4-a08e-e292901e3b3e";
