//! Contract tests of `RequestKind::TapUnlockNotice` and `TapUnlockNoticeResponse` (GitHub #684,
//! the activity notice of a proximity tap unlock; ADR 2026-12-19 "Proximity Tap Unlock: Signed
//! Challenge From the Paired Phone" item (14); spec
//! `AI/architect_spec_tap_unlock_activity_notice.md` section 3; matrix PTN1 and PTN2).
//!
//! - wire index: `RequestKind::TapUnlockNotice` is 7, after `LockStateFace` 6, and the earlier
//!   indices are unchanged;
//! - layout: version, the 32 request id bytes, then three varints (`sequence`, `last_unix_ms`,
//!   `phone`);
//! - bound: a payload never exceeds `TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD` (58 bytes, tight);
//! - exclusivity: the answer never decodes as a `Response`, a `LockStateResponse`, a
//!   `LockStateFaceResponse` or a `StatusResponse`, and none of them decodes as it.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contract tests use assertions, unwrap and slicing"
)]

use proptest::prelude::*;
use soos_protocol::codec::{decode, encode, CodecError};
use soos_protocol::message::{decode_client_message, encode_request, ClientMessage};
use soos_protocol::types::{
    LockStateFaceResponse, LockStateResponse, LockWidgetState, ReasonClass, Request, RequestKind,
    Response, StatusResponse, TapUnlockNoticeResponse, Verdict, CURRENT_VERSION,
    LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD, MAX_MESSAGE_SIZE, REQUEST_ID_LEN,
    TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD,
};

fn notice_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::TapUnlockNotice,
        request_id: [0x7E; REQUEST_ID_LEN],
        uid_hint: uid,
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn notice(sequence: u64, last_unix_ms: u64, phone: u32) -> TapUnlockNoticeResponse {
    TapUnlockNoticeResponse {
        version: CURRENT_VERSION,
        request_id: [0x7E; REQUEST_ID_LEN],
        sequence,
        last_unix_ms,
        phone,
    }
}

fn frame_of(payload: &[u8]) -> Vec<u8> {
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(payload);
    frame
}

fn arb_notice() -> impl Strategy<Value = TapUnlockNoticeResponse> {
    (
        proptest::array::uniform32(any::<u8>()),
        any::<u64>(),
        any::<u64>(),
        any::<u32>(),
    )
        .prop_map(
            |(request_id, sequence, last_unix_ms, phone)| TapUnlockNoticeResponse {
                version: CURRENT_VERSION,
                request_id,
                sequence,
                last_unix_ms,
                phone,
            },
        )
}

fn arb_response() -> impl Strategy<Value = Response> {
    (
        proptest::array::uniform32(any::<u8>()),
        prop_oneof![
            Just(Verdict::Allow),
            Just(Verdict::Deny),
            Just(Verdict::Unavailable),
            Just(Verdict::ProtocolError)
        ],
        prop_oneof![
            Just(ReasonClass::FaceMatch),
            Just(ReasonClass::RateLimited),
            Just(ReasonClass::UidMismatch),
            Just(ReasonClass::MalformedRequest),
            Just(ReasonClass::InternalError),
            Just(ReasonClass::PolicyRefused)
        ],
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(request_id, verdict, reason_class, issued, expires)| Response {
                version: CURRENT_VERSION,
                request_id,
                verdict,
                reason_class,
                issued_monotonic_ns: issued,
                expires_monotonic_ns: expires,
            },
        )
}

/// PTN1: the new kind is wire value 7 and no earlier index moved.
#[test]
fn test_ptn1_request_kind_tap_unlock_notice_is_wire_value_7() {
    assert_eq!(RequestKind::Auth as u8, 0);
    assert_eq!(RequestKind::Status as u8, 1);
    assert_eq!(RequestKind::PreviewFrame as u8, 2);
    assert_eq!(RequestKind::LockState as u8, 3);
    assert_eq!(RequestKind::LostMode as u8, 4);
    assert_eq!(RequestKind::RemoteUnlockPermit as u8, 5);
    assert_eq!(RequestKind::LockStateFace as u8, 6);
    assert_eq!(RequestKind::TapUnlockNotice as u8, 7);
    let frame = encode_request(&notice_request(1000)).expect("encode");
    assert_eq!(frame[4], CURRENT_VERSION);
    assert_eq!(frame[5], 7, "TapUnlockNotice travels as discriminant 7");
}

/// PTN1: the request is an ordinary tagged client request.
#[test]
fn test_ptn1_notice_request_is_a_valid_tagged_client_request() {
    let req = notice_request(4242);
    let frame = encode_request(&req).expect("encode");
    let (msg, _) = decode_client_message(&frame[4..]).expect("classifies");
    assert_eq!(msg, ClientMessage::Request(req.clone()));
    assert!(req.validate().is_ok());
}

/// PTN1: the layout is version, request id, then the three varints in declaration order.
#[test]
fn test_ptn1_layout_is_version_id_and_three_varints() {
    let frame = encode(&notice(3, 300, 0x0102_0304)).expect("encode");
    let payload = &frame[4..];
    assert_eq!(payload[0], CURRENT_VERSION);
    assert_eq!(&payload[1..33], &[0x7E; REQUEST_ID_LEN]);
    assert_eq!(payload[33], 3, "sequence 3 is one varint byte");
    assert_eq!(&payload[34..36], &[0xAC, 0x02], "300 as a varint");
    // 0x0102_0304 = 16_909_060 as a LEB128 varint.
    assert_eq!(&payload[36..], &[0x84, 0x86, 0x88, 0x08]);
    assert_eq!(
        decode::<TapUnlockNoticeResponse>(&frame).expect("decode"),
        notice(3, 300, 0x0102_0304)
    );
    // The neutral answer: nothing was ever recorded.
    let neutral = encode(&notice(0, 0, 0)).expect("encode");
    assert_eq!(&neutral[4 + 33..], &[0, 0, 0]);
}

/// PTN1: the payload bound is 58 bytes and tight, far below the message bound.
#[test]
fn test_ptn1_payload_bound_is_58_and_tight() {
    assert_eq!(TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD, 58);
    const { assert!(TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD <= MAX_MESSAGE_SIZE) };
    for sequence in [0, 1, 127, 128, u64::from(u32::MAX), u64::MAX] {
        for last in [0, 1_800_000_000_000, u64::MAX] {
            for phone in [0, 1, u32::MAX] {
                let frame = encode(&notice(sequence, last, phone)).expect("encode");
                assert!(frame.len() - 4 <= TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
            }
        }
    }
    let max = encode(&notice(u64::MAX, u64::MAX, u32::MAX)).expect("encode");
    assert_eq!(max.len() - 4, TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
    let min = encode(&notice(0, 0, 0)).expect("encode");
    assert_eq!(min.len() - 4, 36, "version, id and three one-byte varints");
    assert!(min.len() - 4 > LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD);
}

/// PTN1: the helpers check the version and the request binding.
#[test]
fn test_ptn1_is_current_and_matches_request() {
    let mut answer = notice(1, 2, 3);
    assert!(answer.is_current());
    assert!(answer.matches_request(&[0x7E; REQUEST_ID_LEN]));
    assert!(!answer.matches_request(&[0x7F; REQUEST_ID_LEN]));
    let mut other = [0x7E; REQUEST_ID_LEN];
    other[31] ^= 1;
    assert!(!answer.matches_request(&other), "every byte is compared");
    answer.version = CURRENT_VERSION.wrapping_add(1);
    assert!(!answer.is_current());
}

/// PTN2: a truncated payload and a payload with one more byte never decode.
#[test]
fn test_ptn2_truncated_and_trailing_payloads_are_rejected() {
    let frame = encode(&notice(300, 1_800_000_000_123, 0xDEAD_BEEF)).expect("encode");
    let payload = &frame[4..];
    for cut in 0..payload.len() {
        assert!(
            decode::<TapUnlockNoticeResponse>(&frame_of(&payload[..cut])).is_err(),
            "truncated at {cut}"
        );
    }
    let mut longer = payload.to_vec();
    longer.push(0);
    assert!(matches!(
        decode::<TapUnlockNoticeResponse>(&frame_of(&longer)),
        Err(CodecError::TrailingBytes { unconsumed: 1 })
    ));
}

/// PTN2: the refusal a daemon sends for this kind (a `Response`) and the other small answers
/// never decode as a notice, and a notice never decodes as one of them.
#[test]
fn test_ptn2_never_another_answer() {
    for (verdict, reason) in [
        (Verdict::Deny, ReasonClass::PolicyRefused),
        (Verdict::ProtocolError, ReasonClass::RateLimited),
        (Verdict::ProtocolError, ReasonClass::UidMismatch),
        (Verdict::Unavailable, ReasonClass::InternalError),
        (Verdict::Allow, ReasonClass::PolicyRefused),
    ] {
        // Small stamps on purpose: every field is one varint byte, the closest a `Response`
        // gets to the notice layout.
        for (issued, expires) in [(1, 2), (5, 6), (1_000_000_000, 3_000_000_000)] {
            let refusal = encode(&Response {
                version: CURRENT_VERSION,
                request_id: [0x7E; REQUEST_ID_LEN],
                verdict,
                reason_class: reason,
                issued_monotonic_ns: issued,
                expires_monotonic_ns: expires,
            })
            .expect("encode");
            assert!(
                decode::<TapUnlockNoticeResponse>(&refusal).is_err(),
                "{verdict:?}/{reason:?} is never read as a notice"
            );
        }
    }
    // Small notice values on purpose: `sequence` in the range of a verdict, `last_unix_ms` in the
    // range of a reason class.
    for sequence in 0..=4 {
        for last in 0..=14 {
            for phone in [0, 1, 127, 128, u32::MAX] {
                let frame = encode(&notice(sequence, last, phone)).expect("encode");
                assert!(
                    decode::<Response>(&frame).is_err(),
                    "{sequence} {last} {phone}"
                );
                assert!(decode::<LockStateResponse>(&frame).is_err());
                assert!(decode::<LockStateFaceResponse>(&frame).is_err());
                assert!(decode::<StatusResponse>(&frame).is_err());
            }
        }
    }
    let plain = encode(&LockStateResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Scanning,
        sequence: u64::MAX,
        remote_view: true,
    })
    .expect("encode");
    assert!(decode::<TapUnlockNoticeResponse>(&plain).is_err());
    let face = encode(&LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Scanning,
        sequence: u64::MAX,
        remote_view: true,
        face_in_view: true,
    })
    .expect("encode");
    assert!(decode::<TapUnlockNoticeResponse>(&face).is_err());
    let status = encode(&StatusResponse {
        version: CURRENT_VERSION,
        socket_ready: true,
        camera_ready: true,
        models_verified: true,
        is_healthy: true,
        pid: u32::MAX,
        uptime_secs: u64::MAX,
        memory_locked: true,
    })
    .expect("encode");
    assert!(decode::<TapUnlockNoticeResponse>(&status).is_err());
}

proptest! {
    /// PTN1: every answer round-trips within the bound.
    #[test]
    fn prop_ptn1_round_trip(answer in arb_notice()) {
        let frame = encode(&answer).expect("encode");
        prop_assert!(frame.len() - 4 <= TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
        let back: TapUnlockNoticeResponse = decode(&frame).expect("decode");
        prop_assert_eq!(back, answer);
    }

    /// PTN2: whatever the request id and the values, a notice is never another small answer.
    #[test]
    fn prop_ptn2_notice_is_never_another_answer(answer in arb_notice()) {
        let frame = encode(&answer).expect("encode");
        prop_assert!(decode::<Response>(&frame).is_err());
        prop_assert!(decode::<LockStateResponse>(&frame).is_err());
        prop_assert!(decode::<LockStateFaceResponse>(&frame).is_err());
        prop_assert!(decode::<StatusResponse>(&frame).is_err());
    }

    /// PTN2: whatever its stamps, a `Response` is never a notice.
    #[test]
    fn prop_ptn2_response_is_never_a_notice(response in arb_response()) {
        let frame = encode(&response).expect("encode");
        prop_assert!(decode::<TapUnlockNoticeResponse>(&frame).is_err());
    }

    /// PTN2: arbitrary bytes never panic the decoder and never exceed the bound when accepted.
    #[test]
    fn prop_ptn2_arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..96)) {
        if let Ok(answer) = decode::<TapUnlockNoticeResponse>(&frame_of(&bytes)) {
            prop_assert!(bytes.len() <= TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
            let again = encode(&answer).expect("encode");
            prop_assert!(again.len() - 4 <= TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD);
        }
    }
}
