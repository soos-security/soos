//! Cross-check of the phone side of tap to unlock (GitHub #684, matrix PTA5): the answer the
//! Android app encodes for a fixed challenge, key and signature (`ProximityTapTest.RESPONSE_HEX`,
//! byte-equal to [`RESPONSE_HEX`], pinned by `soos-invariants::android_tap_unlock_contract`)
//! decodes as a [`TapResponse`] and verifies with the daemon's [`P256Verifier`].

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_daemon::proximity::P256Verifier;
use soos_proximity::{
    ProximityChallenge, SignatureVerifier, TapResponse, CHALLENGE_LEN, RESPONSE_LEN, SIGNING_DOMAIN,
};

/// The 207-byte `SOOSPR` answer produced by the app's `TapAnswer.encode` (JVM test vector).
const RESPONSE_HEX: &str = concat!(
    "534f4f53505201",
    "534f4f535058010102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20",
    "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf0000019b2dcd7c000000019b2dcd8f88",
    "043e963e332ecec08d6a5cbc0ce5bed68b7f0de8c7da540bf5701a7e7077bc7019",
    "ad43398c94df92002078bc8dc9b8107d8a836e379373ed004f8bb78862b7fbd7",
    "182ae12ac3d4fb9586a5f810a6ab5e8c6c2252c42c676e32936228b34b735336",
    "146c8357ba696904a9bdbedbd4fa8b2afe4df142cfb3340fcf704bb1c4c0fbbe",
);

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// PTA5: the app's answer decodes, echoes a valid challenge and verifies with the PC verifier.
#[test]
fn test_pta5_phone_vector_decodes_and_verifies() {
    let bytes = hex(RESPONSE_HEX);
    assert_eq!(bytes.len(), RESPONSE_LEN);
    let response = TapResponse::decode(&bytes).expect("the app's answer decodes");
    assert_eq!(response.encode().as_slice(), bytes.as_slice(), "round trip");

    let challenge = response.challenge();
    assert_eq!(
        ProximityChallenge::decode(&bytes[7..7 + CHALLENGE_LEN]).unwrap(),
        *challenge
    );
    assert_eq!(challenge.nonce()[0], 1);
    assert_eq!(challenge.pc_id().as_bytes()[0], 0xA0);
    assert_eq!(
        challenge.expires_at_ms() - challenge.issued_at_ms(),
        5_000,
        "the vector uses the full 5 s lifetime"
    );

    let message = challenge.signing_input();
    assert!(message.starts_with(SIGNING_DOMAIN));
    assert!(P256Verifier.verify(response.public_key(), &message, response.signature()));
}

/// PTA5: one flipped bit anywhere in the signed part or the signature fails verification.
#[test]
fn test_pta5_phone_vector_tampering_fails() {
    let bytes = hex(RESPONSE_HEX);
    for at in [7 + 10, 7 + 40, 7 + 60, 143, 143 + 40, 206] {
        let mut tampered = bytes.clone();
        tampered[at] ^= 0x01;
        let Ok(response) = TapResponse::decode(&tampered) else {
            continue;
        };
        assert!(
            !P256Verifier.verify(
                response.public_key(),
                &response.challenge().signing_input(),
                response.signature()
            ),
            "byte {at} flipped still verifies"
        );
    }
}
