//! Contract tests of `RequestKind::RemoteUnlockPermit` (GitHub #817, owner decision of
//! 2026-12-19: a security key mode that requires the key refuses the companion's remote unlock
//! too; matrix HWK42).
//!
//! - wire index: `RequestKind::RemoteUnlockPermit` is 5, after `LostMode` 4, and the earlier
//!   indices are unchanged;
//! - strict codec: a tagged permit request round-trips through `decode_client_message` as a
//!   `Request`, never as an `Event`.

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

fn permit_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::RemoteUnlockPermit,
        request_id: [0x6D; REQUEST_ID_LEN],
        uid_hint: uid,
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

#[test]
fn test_hwk42_remote_unlock_permit_is_wire_value_5() {
    assert_eq!(RequestKind::Auth as u8, 0);
    assert_eq!(RequestKind::Status as u8, 1);
    assert_eq!(RequestKind::PreviewFrame as u8, 2);
    assert_eq!(RequestKind::LockState as u8, 3);
    assert_eq!(RequestKind::LostMode as u8, 4);
    assert_eq!(RequestKind::RemoteUnlockPermit as u8, 5);
    let frame = encode(&permit_request(1000)).expect("encode");
    // payload: version (1 raw byte) then the kind discriminant varint.
    assert_eq!(frame[4], CURRENT_VERSION);
    assert_eq!(frame[5], 5, "RemoteUnlockPermit travels as discriminant 5");
}

#[test]
fn test_hwk42_tagged_permit_request_decodes_as_a_request() {
    let request = permit_request(1000);
    let frame = encode_request(&request).expect("encode");
    let (message, _) = decode_client_message(&frame[4..]).expect("decode");
    let ClientMessage::Request(decoded) = message else {
        panic!("a permit request must decode as a Request");
    };
    assert_eq!(decoded, request);
    decoded
        .validate()
        .expect("a permit request passes wire validation");
}
