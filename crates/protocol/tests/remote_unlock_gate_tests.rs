//! Contract tests of `RequestKind::RemoteUnlockGate` (GitHub #684, owner decision of 2026-12-23,
//! option A: the rate limit shared by the tap unlock and the remote unlock; matrix PTS1).
//!
//! - wire index: `RequestKind::RemoteUnlockGate` is 8, after `TapUnlockNotice` 7, and every
//!   earlier index is unchanged (an older daemon fails to decode it, which `soos-remote` treats
//!   as "fall back to `RemoteUnlockPermit`");
//! - strict codec: a tagged gate request round-trips through `decode_client_message` as a
//!   `Request`, never as an `Event`, and passes wire validation.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contract tests use assertions, unwrap and slicing"
)]

use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, encode_request, ClientMessage};
use soos_protocol::types::{Request, RequestKind, CURRENT_VERSION, REQUEST_ID_LEN};

fn gate_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::RemoteUnlockGate,
        request_id: [0x47; REQUEST_ID_LEN],
        uid_hint: uid,
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

#[test]
fn test_pts1_remote_unlock_gate_is_wire_value_8() {
    assert_eq!(RequestKind::Auth as u8, 0);
    assert_eq!(RequestKind::Status as u8, 1);
    assert_eq!(RequestKind::PreviewFrame as u8, 2);
    assert_eq!(RequestKind::LockState as u8, 3);
    assert_eq!(RequestKind::LostMode as u8, 4);
    assert_eq!(RequestKind::RemoteUnlockPermit as u8, 5);
    assert_eq!(RequestKind::LockStateFace as u8, 6);
    assert_eq!(RequestKind::TapUnlockNotice as u8, 7);
    assert_eq!(RequestKind::RemoteUnlockGate as u8, 8);
    let frame = encode(&gate_request(1000)).expect("encode");
    // payload: version (1 raw byte) then the kind discriminant varint.
    assert_eq!(frame[4], CURRENT_VERSION);
    assert_eq!(frame[5], 8, "RemoteUnlockGate travels as discriminant 8");
}

#[test]
fn test_pts1_tagged_gate_request_decodes_as_a_request() {
    let request = gate_request(1000);
    let frame = encode_request(&request).expect("encode");
    let (message, _) = decode_client_message(&frame[4..]).expect("decode");
    let ClientMessage::Request(decoded) = message else {
        panic!("a gate request must decode as a Request");
    };
    assert_eq!(decoded, request);
    decoded
        .validate()
        .expect("a gate request passes wire validation");
}
