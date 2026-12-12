//! Contract tests of `soos-ctap-pin` (GitHub #817 PR 3; matrix HWK23).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "test assertions"
)]

use proptest::prelude::*;
use sha2::{Digest, Sha256};
use soos_ctap_pin::{
    aes256_cbc_decrypt, aes256_cbc_encrypt, authenticate, hkdf_sha256_32, relay_pin_hash,
    relay_pin_uv_auth_param, Pin, PinProtocolError, PlatformKey, SharedSecret, PIN_HASH_ENC_LEN,
    TOKEN_ENC_LEN,
};

/// The authenticator side of a relay, as a CTAP 2.1 key computes it.
struct KeySide {
    agreement: PlatformKey,
    token: [u8; 32],
}

impl KeySide {
    fn new() -> Self {
        Self {
            agreement: PlatformKey::from_bytes(&[0x42; 32]).unwrap(),
            token: [0x5a; 32],
        }
    }

    /// Checks `pinHashEnc` and returns the encrypted token, or `None` for a wrong PIN.
    fn pin_token(&self, platform: &[u8], pin_hash_enc: &[u8], pin: &str) -> Option<Vec<u8>> {
        let shared = self.agreement.agree(2, platform).unwrap();
        let hash = shared.decrypt(pin_hash_enc).unwrap();
        if hash.as_slice() != &Sha256::digest(pin.as_bytes())[..16] {
            return None;
        }
        Some(shared.encrypt(&[7; 16], &self.token).unwrap())
    }
}

#[test]
fn test_hwk23_relay_round_trip_yields_the_keys_param() {
    let key = KeySide::new();
    let pin = Pin::from_bytes(b"482913").unwrap();
    let (platform, shared, pin_hash_enc) =
        relay_pin_hash(&[0x11; 32], &[3; 16], &key.agreement.public_sec1(), &pin).unwrap();
    assert_eq!(pin_hash_enc.len(), PIN_HASH_ENC_LEN);
    let token_enc = key.pin_token(&platform, &pin_hash_enc, "482913").unwrap();
    let token_enc: [u8; TOKEN_ENC_LEN] = token_enc.as_slice().try_into().unwrap();
    let cdh = [9u8; 32];
    let param = relay_pin_uv_auth_param(&shared, &token_enc, &cdh).unwrap();
    let expected = authenticate(2, &key.token, &cdh).unwrap();
    assert_eq!(param.as_slice(), expected.as_slice());
}

#[test]
fn test_hwk23_wrong_pin_is_refused_by_the_key_side() {
    let key = KeySide::new();
    let pin = Pin::from_bytes(b"000000").unwrap();
    let (platform, _, pin_hash_enc) =
        relay_pin_hash(&[0x11; 32], &[3; 16], &key.agreement.public_sec1(), &pin).unwrap();
    assert!(key.pin_token(&platform, &pin_hash_enc, "482913").is_none());
}

#[test]
fn test_hwk23_point_off_curve_and_bad_scalar_are_refused() {
    let pin = Pin::from_bytes(b"482913").unwrap();
    let mut bad = [0u8; 65];
    bad[0] = 4;
    bad[1] = 1;
    assert_eq!(
        relay_pin_hash(&[0x11; 32], &[3; 16], &bad, &pin).err(),
        Some(PinProtocolError::Protocol)
    );
    let key = PlatformKey::from_bytes(&[0x42; 32]).unwrap().public_sec1();
    assert!(relay_pin_hash(&[0u8; 32], &[3; 16], &key, &pin).is_err());
    assert!(relay_pin_hash(&[0xff; 32], &[3; 16], &key, &pin).is_err());
}

#[test]
fn test_hwk23_protocol_1_shared_secret_is_not_a_relay_secret() {
    let shared = SharedSecret::derive(1, &[1; 32]).unwrap();
    assert!(relay_pin_uv_auth_param(&shared, &[0; TOKEN_ENC_LEN], &[0; 32]).is_err());
    assert!(SharedSecret::derive(3, &[1; 32]).is_err());
    assert!(authenticate(3, &[0; 32], b"m").is_err());
    assert_eq!(authenticate(1, &[0; 32], b"m").unwrap().len(), 16);
}

#[test]
fn test_hwk23_pin_bounds_and_redaction() {
    assert!(Pin::from_bytes(b"123").is_err());
    assert!(Pin::from_bytes(b"1234").is_ok());
    assert!(Pin::from_bytes(&[b'x'; 63]).is_ok());
    assert!(Pin::from_bytes(&[b'x'; 64]).is_err());
    assert!(Pin::from_bytes(b"12\x0034").is_err());
    assert!(Pin::from_bytes(&[0xff, 0xfe, 0x31, 0x32]).is_err());
    let pin = Pin::from_bytes(b"482913").unwrap();
    assert_eq!(format!("{pin:?}"), "Pin(<redacted>)");
    assert!(!format!("{:?}", SharedSecret::derive(2, &[1; 32]).unwrap()).contains("1, 1"));
    assert_eq!(
        format!("{:?}", PlatformKey::from_bytes(&[0x42; 32]).unwrap()),
        "PlatformKey(<redacted>)"
    );
}

#[test]
fn test_hwk23_hkdf_matches_rfc5869_case_1() {
    let ikm = [0x0b; 22];
    let salt: Vec<u8> = (0x00..=0x0c).collect();
    let info: Vec<u8> = (0xf0..=0xf9).collect();
    let okm = hkdf_sha256_32(&salt, &ikm, &info).unwrap();
    let expected = [
        0x3c, 0xb2, 0x5f, 0x25, 0xfa, 0xac, 0xd5, 0x7a, 0x90, 0x43, 0x4f, 0x64, 0xd0, 0x36, 0x2f,
        0x2a, 0x2d, 0x2d, 0x0a, 0x90, 0xcf, 0x1a, 0x5a, 0x4c, 0x5d, 0xb0, 0x2d, 0x56, 0xec, 0xc4,
        0xc5, 0xbf,
    ];
    assert_eq!(okm.as_slice(), &expected);
}

#[test]
fn test_hwk23_cbc_refuses_partial_blocks() {
    assert!(aes256_cbc_encrypt(&[1; 32], &[2; 16], &[0; 15]).is_err());
    assert!(aes256_cbc_decrypt(&[1; 32], &[2; 16], &[0; 17]).is_err());
}

proptest! {
    #[test]
    fn prop_hwk23_cbc_round_trips(blocks in 0usize..8, seed in any::<u8>(), iv in any::<[u8; 16]>()) {
        let plain: Vec<u8> = (0..blocks * 16).map(|i| seed.wrapping_add(i as u8)).collect();
        let key = [seed; 32];
        let cipher = aes256_cbc_encrypt(&key, &iv, &plain).unwrap();
        let back = aes256_cbc_decrypt(&key, &iv, &cipher).unwrap();
        prop_assert_eq!(back.as_slice(), plain.as_slice());
    }

    #[test]
    fn prop_hwk23_pin_from_bytes_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..80)) {
        let _ = Pin::from_bytes(&bytes);
    }
}
