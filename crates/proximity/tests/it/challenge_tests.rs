//! PXY10, PXY11: the signed challenge wire format of sub-issue C (#684), fixed now.

use proptest::prelude::*;
use soos_proximity::{
    ChallengeError, ChallengeSignature, PcId, ProximityChallenge, CHALLENGE_LEN, CHALLENGE_MAGIC,
    CHALLENGE_VERSION, MAX_CHALLENGE_LIFETIME_MS, NONCE_LEN, PC_ID_LEN, SIGNATURE_LEN,
    SIGNING_DOMAIN,
};

fn challenge() -> ProximityChallenge {
    ProximityChallenge::new(
        [0x5A; NONCE_LEN],
        PcId::from_bytes([0x3C; PC_ID_LEN]),
        1_000_000,
        1_000_000 + MAX_CHALLENGE_LIFETIME_MS,
    )
    .unwrap()
}

/// PXY10: the encoding is fixed: magic, version, nonce, PC id, issue and expiry times
/// (big-endian milliseconds), 71 bytes, and it round-trips.
#[test]
fn test_pxy10_fixed_layout_and_roundtrip() {
    assert_eq!(CHALLENGE_LEN, 6 + 1 + NONCE_LEN + PC_ID_LEN + 8 + 8);
    assert_eq!(CHALLENGE_LEN, 71);
    assert_eq!(&CHALLENGE_MAGIC, b"SOOSPX");
    assert_eq!(CHALLENGE_VERSION, 1);
    let c = challenge();
    let bytes = c.encode();
    assert_eq!(&bytes[..6], b"SOOSPX");
    assert_eq!(bytes[6], 1);
    assert_eq!(&bytes[7..39], &[0x5A; NONCE_LEN]);
    assert_eq!(&bytes[39..55], &[0x3C; PC_ID_LEN]);
    assert_eq!(&bytes[55..63], &1_000_000_u64.to_be_bytes());
    assert_eq!(
        &bytes[63..71],
        &(1_000_000 + MAX_CHALLENGE_LIFETIME_MS).to_be_bytes()
    );
    let back = ProximityChallenge::decode(&bytes).unwrap();
    assert_eq!(back, c);
    assert_eq!(back.nonce(), &[0x5A; NONCE_LEN]);
    assert_eq!(back.pc_id(), &PcId::from_bytes([0x3C; PC_ID_LEN]));
    assert_eq!(back.issued_at_ms(), 1_000_000);
    assert_eq!(back.expires_at_ms(), 1_000_000 + MAX_CHALLENGE_LIFETIME_MS);
}

/// PXY10: the signed bytes are the domain string followed by the encoding.
#[test]
fn test_pxy10_signing_input_is_domain_separated() {
    assert_eq!(SIGNING_DOMAIN, b"soos-proximity-challenge-v1\0");
    let c = challenge();
    let input = c.signing_input();
    assert_eq!(&input[..SIGNING_DOMAIN.len()], SIGNING_DOMAIN);
    assert_eq!(&input[SIGNING_DOMAIN.len()..], &c.encode());
}

/// PXY11: malformed challenges are refused with a specific error.
#[test]
fn test_pxy11_decode_refuses_malformed_input() {
    let good = challenge().encode();
    assert_eq!(
        ProximityChallenge::decode(&good[..70]).unwrap_err(),
        ChallengeError::WrongLength {
            expected: 71,
            actual: 70
        }
    );
    let mut long = good.to_vec();
    long.push(0);
    assert_eq!(
        ProximityChallenge::decode(&long).unwrap_err(),
        ChallengeError::WrongLength {
            expected: 71,
            actual: 72
        }
    );
    let mut bad = good;
    bad[0] = b'X';
    assert_eq!(
        ProximityChallenge::decode(&bad).unwrap_err(),
        ChallengeError::BadMagic
    );
    let mut bad = good;
    bad[6] = 2;
    assert_eq!(
        ProximityChallenge::decode(&bad).unwrap_err(),
        ChallengeError::UnsupportedVersion(2)
    );
    let mut bad = good;
    bad[7..39].copy_from_slice(&[0; NONCE_LEN]);
    assert_eq!(
        ProximityChallenge::decode(&bad).unwrap_err(),
        ChallengeError::ZeroNonce
    );
    let mut bad = good;
    bad[63..71].copy_from_slice(&1_000_000_u64.to_be_bytes());
    assert_eq!(
        ProximityChallenge::decode(&bad).unwrap_err(),
        ChallengeError::ExpiryNotAfterIssue
    );
    let mut bad = good;
    bad[63..71].copy_from_slice(&(1_000_001 + MAX_CHALLENGE_LIFETIME_MS).to_be_bytes());
    assert_eq!(
        ProximityChallenge::decode(&bad).unwrap_err(),
        ChallengeError::LifetimeTooLong
    );
    assert_eq!(
        ProximityChallenge::new(
            [1; NONCE_LEN],
            PcId::from_bytes([1; PC_ID_LEN]),
            u64::MAX,
            0
        )
        .unwrap_err(),
        ChallengeError::ExpiryNotAfterIssue
    );
    for e in [
        ChallengeError::WrongLength {
            expected: 71,
            actual: 0,
        },
        ChallengeError::BadMagic,
        ChallengeError::UnsupportedVersion(9),
        ChallengeError::ZeroNonce,
        ChallengeError::ExpiryNotAfterIssue,
        ChallengeError::LifetimeTooLong,
    ] {
        assert!(e.to_string().contains("challenge"), "{e}");
    }
}

/// PXY11: a challenge is live only in `[issued_at, expires_at)`.
#[test]
fn test_pxy11_liveness_window() {
    let c = challenge();
    assert!(!c.is_live_at(999_999));
    assert!(c.is_live_at(1_000_000));
    assert!(c.is_live_at(1_000_000 + MAX_CHALLENGE_LIFETIME_MS - 1));
    assert!(!c.is_live_at(1_000_000 + MAX_CHALLENGE_LIFETIME_MS));
    const {
        assert!(
            MAX_CHALLENGE_LIFETIME_MS <= 10_000,
            "short lifetime against relays"
        )
    };
}

/// PXY11: the response is a raw 64-byte P-256 `r || s` signature, exact length only.
#[test]
fn test_pxy11_signature_has_exact_length() {
    assert_eq!(SIGNATURE_LEN, 64);
    let sig = ChallengeSignature::from_slice(&[7; SIGNATURE_LEN]).unwrap();
    assert_eq!(sig.as_bytes(), &[7; SIGNATURE_LEN]);
    for len in [0, 63, 65, 72] {
        assert_eq!(
            ChallengeSignature::from_slice(&vec![7; len]).unwrap_err(),
            ChallengeError::WrongLength {
                expected: 64,
                actual: len
            }
        );
    }
}

proptest! {
    /// PXY11: decoding arbitrary bytes never panics, and whatever decodes re-encodes identically.
    #[test]
    fn prop_pxy11_decode_is_total(bytes in proptest::collection::vec(any::<u8>(), 0..160)) {
        if let Ok(c) = ProximityChallenge::decode(&bytes) {
            prop_assert_eq!(c.encode().to_vec(), bytes);
        }
    }
}
