//! Contract tests of `RequestKind::LockStateFace` and `LockStateFaceResponse` (GitHub #840, owner
//! decisions of 2026-12-20, spec `AI/architect_spec_lock_eyes_face_signal.md` §1; matrix LEF1).
//!
//! - wire index: `RequestKind::LockStateFace` is 6, after `RemoteUnlockPermit` 5, and the
//!   earlier indices are unchanged;
//! - layout: the four `LockStateResponse` fields, then `face_in_view` as one raw byte `0`/`1`;
//!   any other byte is a decode error;
//! - bound: a payload never exceeds `LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD` (14 bytes, tight);
//! - exclusivity: a face answer never decodes as a `LockStateResponse` or a `Response`, and a
//!   `LockStateResponse` (the answer of an older daemon) never decodes as a face answer.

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
use soos_protocol::codec::{decode, decode_preview, encode, CodecError};
use soos_protocol::message::{decode_client_message, encode_request, ClientMessage};
use soos_protocol::types::{
    LockStateFaceResponse, LockStateResponse, LockWidgetState, PreviewResponse, ReasonClass,
    Request, RequestKind, Response, StatusResponse, Verdict, CURRENT_VERSION,
    LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD, LOCK_STATE_RESPONSE_MAX_PAYLOAD, MAX_MESSAGE_SIZE,
    REQUEST_ID_LEN,
};

const ALL_STATES: [LockWidgetState; 4] = [
    LockWidgetState::Idle,
    LockWidgetState::Scanning,
    LockWidgetState::NotRecognized,
    LockWidgetState::AwaitingIntent,
];

fn arb_state() -> impl Strategy<Value = LockWidgetState> {
    prop_oneof![
        Just(LockWidgetState::Idle),
        Just(LockWidgetState::Scanning),
        Just(LockWidgetState::NotRecognized),
        Just(LockWidgetState::AwaitingIntent),
    ]
}

fn arb_face_state() -> impl Strategy<Value = LockStateFaceResponse> {
    (arb_state(), any::<u64>(), any::<bool>(), any::<bool>()).prop_map(
        |(state, sequence, remote_view, face_in_view)| LockStateFaceResponse {
            version: CURRENT_VERSION,
            state,
            sequence,
            remote_view,
            face_in_view,
        },
    )
}

fn face_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::LockStateFace,
        request_id: [0x5D; REQUEST_ID_LEN],
        uid_hint: uid,
        service: "soos-lockstatus".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn frame_of(payload: &[u8]) -> Vec<u8> {
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(payload);
    frame
}

#[test]
fn test_lef1_request_kind_lock_state_face_is_wire_value_6() {
    assert_eq!(RequestKind::Auth as u8, 0);
    assert_eq!(RequestKind::Status as u8, 1);
    assert_eq!(RequestKind::PreviewFrame as u8, 2);
    assert_eq!(RequestKind::LockState as u8, 3);
    assert_eq!(RequestKind::LostMode as u8, 4);
    assert_eq!(RequestKind::RemoteUnlockPermit as u8, 5);
    assert_eq!(RequestKind::LockStateFace as u8, 6);
    let frame = encode_request(&face_request(1000)).expect("encode");
    assert_eq!(frame[4], CURRENT_VERSION);
    assert_eq!(frame[5], 6, "LockStateFace travels as discriminant 6");
}

#[test]
fn test_lef1_face_request_is_a_valid_tagged_client_request() {
    let req = face_request(4242);
    let frame = encode_request(&req).expect("encode");
    let (msg, _) = decode_client_message(&frame[4..]).expect("classifies");
    assert_eq!(msg, ClientMessage::Request(req.clone()));
    assert!(req.validate().is_ok());
}

#[test]
fn test_lef1_face_byte_is_the_last_strict_bool() {
    for face_in_view in [false, true] {
        for remote_view in [false, true] {
            let resp = LockStateFaceResponse {
                version: CURRENT_VERSION,
                state: LockWidgetState::Scanning,
                sequence: 5,
                remote_view,
                face_in_view,
            };
            let frame = encode(&resp).expect("encode");
            assert_eq!(
                &frame[4..],
                &[
                    CURRENT_VERSION,
                    1,
                    5,
                    u8::from(remote_view),
                    u8::from(face_in_view)
                ],
                "version, state, sequence, remote_view, face_in_view"
            );
            assert_eq!(
                decode::<LockStateFaceResponse>(&frame).expect("decode"),
                resp
            );
        }
    }
    for byte in 2u8..=255 {
        let payload = [CURRENT_VERSION, 1, 5, 0, byte];
        assert!(
            decode::<LockStateFaceResponse>(&frame_of(&payload)).is_err(),
            "face byte {byte} must never decode"
        );
    }
}

#[test]
fn test_lef1_payload_bound_is_14_and_tight() {
    assert_eq!(LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD, 14);
    assert_eq!(
        LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD,
        LOCK_STATE_RESPONSE_MAX_PAYLOAD + 1,
        "exactly one byte more than the plain answer"
    );
    for state in ALL_STATES {
        for sequence in [0, 1, 127, 128, u64::from(u32::MAX), u64::MAX] {
            let frame = encode(&LockStateFaceResponse {
                version: CURRENT_VERSION,
                state,
                sequence,
                remote_view: true,
                face_in_view: true,
            })
            .expect("encode");
            assert!(frame.len() - 4 <= LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD);
            assert!(frame.len() - 4 <= MAX_MESSAGE_SIZE);
        }
    }
    let max = encode(&LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::NotRecognized,
        sequence: u64::MAX,
        remote_view: true,
        face_in_view: true,
    })
    .expect("encode");
    assert_eq!(max.len() - 4, LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD);
}

#[test]
fn test_lef1_truncated_and_trailing_payloads_are_rejected() {
    let frame = encode(&LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Idle,
        sequence: 300,
        remote_view: false,
        face_in_view: true,
    })
    .expect("encode");
    let payload = &frame[4..];
    for cut in 0..payload.len() {
        assert!(
            decode::<LockStateFaceResponse>(&frame_of(&payload[..cut])).is_err(),
            "truncated at {cut}"
        );
    }
    let mut longer = payload.to_vec();
    longer.push(0);
    assert!(matches!(
        decode::<LockStateFaceResponse>(&frame_of(&longer)),
        Err(CodecError::TrailingBytes { unconsumed: 1 })
    ));
}

#[test]
fn test_lef1_is_current_checks_the_version() {
    let mut resp = LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Scanning,
        sequence: 1,
        remote_view: false,
        face_in_view: true,
    };
    assert!(resp.is_current());
    resp.version = CURRENT_VERSION.wrapping_add(1);
    assert!(!resp.is_current());
}

#[test]
fn test_lef1_plain_answer_of_an_old_daemon_never_decodes_as_a_face_answer() {
    for state in ALL_STATES {
        for remote_view in [false, true] {
            let plain = encode(&LockStateResponse {
                version: CURRENT_VERSION,
                state,
                sequence: 9,
                remote_view,
            })
            .expect("encode");
            assert!(
                decode::<LockStateFaceResponse>(&plain).is_err(),
                "a four-field answer is truncated for the face layout, never read as no face"
            );
            assert!(decode::<LockStateResponse>(&plain).is_ok());
        }
    }
}

#[test]
fn test_lef1_refusal_status_and_preview_never_decode_as_a_face_answer() {
    let refusal = Response {
        version: CURRENT_VERSION,
        request_id: [0; REQUEST_ID_LEN],
        verdict: Verdict::ProtocolError,
        reason_class: ReasonClass::RateLimited,
        issued_monotonic_ns: 1,
        expires_monotonic_ns: 2,
    };
    assert!(decode::<LockStateFaceResponse>(&encode(&refusal).expect("encode")).is_err());
    let status = StatusResponse {
        version: CURRENT_VERSION,
        socket_ready: true,
        camera_ready: false,
        models_verified: true,
        is_healthy: false,
        pid: 1,
        uptime_secs: 0,
        memory_locked: false,
    };
    assert!(decode::<LockStateFaceResponse>(&encode(&status).expect("encode")).is_err());
    let preview = PreviewResponse {
        version: CURRENT_VERSION,
        sequence: 0,
        width: 0,
        height: 0,
        format: 255,
        timestamp_monotonic_ns: 0,
        data: Vec::new(),
    };
    assert!(decode::<LockStateFaceResponse>(&encode(&preview).expect("encode")).is_err());
}

proptest! {
    #[test]
    fn prop_lef1_round_trip(resp in arb_face_state()) {
        let frame = encode(&resp).expect("encode");
        prop_assert!(frame.len() - 4 <= LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD);
        let back: LockStateFaceResponse = decode(&frame).expect("decode");
        prop_assert_eq!(back, resp);
    }

    #[test]
    fn prop_lef1_face_answer_is_never_another_message(resp in arb_face_state()) {
        let frame = encode(&resp).expect("encode");
        prop_assert!(decode::<LockStateResponse>(&frame).is_err());
        prop_assert!(decode::<Response>(&frame).is_err());
        prop_assert!(decode::<StatusResponse>(&frame).is_err());
        prop_assert!(decode_preview::<PreviewResponse>(&frame).is_err());
        prop_assert!(decode::<Request>(&frame).is_err());
    }
}
