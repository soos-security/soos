//! HWK24: the PIN blind relay messages (GitHub #817 PR 3, `Docs/IPC_PROTOCOL.md` §14) — fixed
//! sizes, strict tagged decoding, no confusion with `Response` or the client messages, redacted
//! `Debug`, and decoders that never panic on arbitrary input.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests use assertions, unwrap and slicing"
)]

use proptest::prelude::*;
use soos_protocol::codec::encode;
use soos_protocol::key_relay::{
    decode_daemon_reply, decode_key_pin_hash, decode_key_pin_param, sec1_point, split_sec1_point,
    DaemonReply, KeyPinChallenge, KeyPinHash, KeyPinParam, KeyPinToken, KEY_RELAY_PIN_PROTOCOL,
    MESSAGE_TAG_KEY_PIN_CHALLENGE, MESSAGE_TAG_KEY_PIN_HASH, MESSAGE_TAG_KEY_PIN_PARAM,
    MESSAGE_TAG_KEY_PIN_TOKEN,
};
use soos_protocol::message::{decode_client_message, MessageError};
use soos_protocol::types::{ReasonClass, Response, Verdict, CURRENT_VERSION};

const RID: [u8; 32] = [0x5a; 32];

fn challenge() -> KeyPinChallenge {
    KeyPinChallenge {
        version: CURRENT_VERSION,
        request_id: RID,
        pin_protocol: KEY_RELAY_PIN_PROTOCOL,
        key_agreement_x: [0x81; 32],
        key_agreement_y: [0x92; 32],
    }
}

fn pin_hash() -> KeyPinHash {
    KeyPinHash {
        version: CURRENT_VERSION,
        request_id: RID,
        platform_x: [0xa1; 32],
        platform_y: [0xb2; 32],
        pin_hash_enc: [0xc3; 32],
    }
}

fn token() -> KeyPinToken {
    KeyPinToken {
        version: CURRENT_VERSION,
        request_id: RID,
        client_data_hash: [0xd4; 32],
        token_iv: [0xe5; 16],
        token_ciphertext: [0xf6; 32],
    }
}

fn param() -> KeyPinParam {
    KeyPinParam {
        version: CURRENT_VERSION,
        request_id: RID,
        pin_uv_auth_param: [0x97; 32],
    }
}

/// The payload of a frame (after the length prefix).
fn payload(frame: &[u8]) -> &[u8] {
    let len = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
    assert_eq!(frame.len(), len + 4);
    &frame[4..]
}

fn response() -> Response {
    Response {
        version: CURRENT_VERSION,
        request_id: RID,
        verdict: Verdict::Deny,
        reason_class: ReasonClass::ScoreBelowThreshold,
        issued_monotonic_ns: 1_000,
        expires_monotonic_ns: 2_000_001,
    }
}

#[test]
fn test_hwk24_round_trips_with_their_tags() {
    let frame = challenge().encode().unwrap();
    assert_eq!(
        *payload(&frame).last().unwrap(),
        MESSAGE_TAG_KEY_PIN_CHALLENGE
    );
    assert_eq!(
        decode_daemon_reply(payload(&frame)).unwrap(),
        DaemonReply::KeyPinChallenge(challenge())
    );
    let frame = token().encode().unwrap();
    assert_eq!(*payload(&frame).last().unwrap(), MESSAGE_TAG_KEY_PIN_TOKEN);
    assert_eq!(
        decode_daemon_reply(payload(&frame)).unwrap(),
        DaemonReply::KeyPinToken(token())
    );
    let frame = pin_hash().encode().unwrap();
    assert_eq!(*payload(&frame).last().unwrap(), MESSAGE_TAG_KEY_PIN_HASH);
    assert_eq!(decode_key_pin_hash(payload(&frame)).unwrap(), pin_hash());
    let frame = param().encode().unwrap();
    assert_eq!(*payload(&frame).last().unwrap(), MESSAGE_TAG_KEY_PIN_PARAM);
    assert_eq!(decode_key_pin_param(payload(&frame)).unwrap(), param());
    // Fixed sizes: version, request id, then fixed arrays (and one protocol byte), plus the tag.
    assert_eq!(
        payload(&challenge().encode().unwrap()).len(),
        1 + 32 + 1 + 64 + 1
    );
    assert_eq!(
        payload(&pin_hash().encode().unwrap()).len(),
        1 + 32 + 96 + 1
    );
    assert_eq!(payload(&token().encode().unwrap()).len(), 1 + 32 + 80 + 1);
    assert_eq!(payload(&param().encode().unwrap()).len(), 1 + 32 + 32 + 1);
}

#[test]
fn test_hwk24_untagged_response_still_decodes_as_the_final_verdict() {
    let frame = encode(&response()).unwrap();
    assert_eq!(
        decode_daemon_reply(payload(&frame)).unwrap(),
        DaemonReply::Response(response())
    );
}

#[test]
fn test_hwk24_wrong_or_missing_tags_are_refused() {
    let hash = pin_hash().encode().unwrap();
    let param_frame = param().encode().unwrap();
    // A client message is never a daemon reply, and the two client messages never swap.
    assert_eq!(
        decode_daemon_reply(payload(&hash)),
        Err(MessageError::UnknownTag(MESSAGE_TAG_KEY_PIN_HASH))
    );
    assert!(decode_key_pin_param(payload(&hash)).is_err());
    assert!(decode_key_pin_hash(payload(&param_frame)).is_err());
    // Out of sequence on a fresh connection: the client classifier refuses the relay tags.
    assert_eq!(
        decode_client_message(payload(&hash)).err(),
        Some(MessageError::UnknownTag(MESSAGE_TAG_KEY_PIN_HASH))
    );
    assert_eq!(
        decode_client_message(payload(&param_frame)).err(),
        Some(MessageError::UnknownTag(MESSAGE_TAG_KEY_PIN_PARAM))
    );
    // Untagged bodies are refused.
    let body = &payload(&hash)[..payload(&hash).len() - 1];
    assert!(decode_key_pin_hash(body).is_err());
    assert_eq!(decode_key_pin_hash(&[]), Err(MessageError::Empty));
    assert_eq!(decode_daemon_reply(&[]), Err(MessageError::Empty));
    // A doubled tag or a truncated body is malformed.
    let mut doubled = payload(&hash).to_vec();
    doubled.push(MESSAGE_TAG_KEY_PIN_HASH);
    assert!(decode_key_pin_hash(&doubled).is_err());
    let challenge_frame = challenge().encode().unwrap();
    let full = payload(&challenge_frame);
    let mut truncated = full[..full.len() - 2].to_vec();
    truncated.push(MESSAGE_TAG_KEY_PIN_CHALLENGE);
    assert_eq!(
        decode_daemon_reply(&truncated),
        Err(MessageError::Malformed)
    );
}

#[test]
fn test_hwk24_continuation_binds_version_and_request_id() {
    assert!(challenge().continues(&RID));
    assert!(!challenge().continues(&[0; 32]));
    let mut old = token();
    old.version = 0;
    assert!(!old.continues(&RID));
}

#[test]
fn test_hwk24_debug_is_redacted() {
    for text in [
        format!("{:?}", challenge()),
        format!("{:?}", pin_hash()),
        format!("{:?}", token()),
        format!("{:?}", param()),
    ] {
        assert!(text.contains("<redacted>"), "{text}");
        for byte in ["90", "129", "151", "195", "246", "0x"] {
            assert!(!text.contains(byte), "{text}");
        }
    }
}

#[test]
fn test_hwk24_sec1_points() {
    let point = sec1_point(&[1; 32], &[2; 32]);
    assert_eq!(point[0], 4);
    assert_eq!(split_sec1_point(&point), Some(([1; 32], [2; 32])));
    assert_eq!(split_sec1_point(&point[..64]), None);
    let mut compressed = point;
    compressed[0] = 2;
    assert_eq!(split_sec1_point(&compressed), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn prop_hwk24_relay_decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = decode_daemon_reply(&bytes);
        let _ = decode_key_pin_hash(&bytes);
        let _ = decode_key_pin_param(&bytes);
        let _ = decode_client_message(&bytes);
    }

    #[test]
    fn prop_hwk24_mutated_relay_frames_decode_exactly_or_fail(
        which in 0usize..4,
        index in any::<prop::sample::Index>(),
        flip in 1u8..=255,
    ) {
        let frame = match which {
            0 => challenge().encode().unwrap(),
            1 => token().encode().unwrap(),
            2 => pin_hash().encode().unwrap(),
            _ => param().encode().unwrap(),
        };
        let mut body = payload(&frame).to_vec();
        let at = index.index(body.len());
        body[at] ^= flip;
        // A mutated frame either fails or decodes to a message whose re-encoding is exactly the
        // mutated bytes (one interpretation only).
        match which {
            0 | 1 => {
                if let Ok(reply) = decode_daemon_reply(&body) {
                    let again = match reply {
                        DaemonReply::KeyPinChallenge(m) => m.encode().unwrap(),
                        DaemonReply::KeyPinToken(m) => m.encode().unwrap(),
                        DaemonReply::Response(r) => encode(&r).unwrap(),
                    };
                    prop_assert_eq!(payload(&again), body.as_slice());
                }
            }
            2 => {
                if let Ok(m) = decode_key_pin_hash(&body) {
                    let again = m.encode().unwrap();
                    prop_assert_eq!(payload(&again), body.as_slice());
                }
            }
            _ => {
                if let Ok(m) = decode_key_pin_param(&body) {
                    let again = m.encode().unwrap();
                    prop_assert_eq!(payload(&again), body.as_slice());
                }
            }
        }
    }
}
