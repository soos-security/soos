#![no_main]

use libfuzzer_sys::fuzz_target;
use soos_protocol::types::{
    LockStateFaceResponse, LockStateResponse, LockWidgetState, Response,
    LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD, LOCK_STATE_RESPONSE_MAX_PAYLOAD,
};
use soos_protocol::{decode, encode};

// GitHub #380 (PR 1 of #352): the lock-state decoder must never panic, a decoded answer is
// one of the four collapsed states (`AwaitingIntent` since GitHub #680) within the 13-byte bound (12 before the `remote_view` byte
// of GitHub #763), it round-trips, and no frame
// is ever both a `LockStateResponse` and a `Response` (answer vs refusal are unambiguous).
fuzz_target!(|data: &[u8]| {
    if let Ok(resp) = decode::<LockStateResponse>(data) {
        assert!(matches!(
            resp.state,
            LockWidgetState::Idle
                | LockWidgetState::Scanning
                | LockWidgetState::NotRecognized
                | LockWidgetState::AwaitingIntent
        ));
        assert!(decode::<Response>(data).is_err());
        if let Ok(frame) = encode(&resp) {
            assert!(frame.len() - 4 <= LOCK_STATE_RESPONSE_MAX_PAYLOAD);
            assert_eq!(decode::<LockStateResponse>(&frame).ok(), Some(resp));
        }
    }
    // GitHub #840: the face answer of `LockStateFace` never panics, is never also a plain
    // answer or a refusal, stays within its 14-byte bound and round-trips.
    if let Ok(resp) = decode::<LockStateFaceResponse>(data) {
        assert!(decode::<LockStateResponse>(data).is_err());
        assert!(decode::<Response>(data).is_err());
        if let Ok(frame) = encode(&resp) {
            assert!(frame.len() - 4 <= LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD);
            assert_eq!(decode::<LockStateFaceResponse>(&frame).ok(), Some(resp));
        }
    }
});
