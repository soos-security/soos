//! ACT8 (GitHub #921, spec `AI/architect_spec_phone_activity.md` section 5): the wire shape of
//! `RequestKind::LastUnlock` and its answer, which no other answer can be taken for.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests use direct assertions"
)]

use proptest::prelude::*;
use serde::{de::DeserializeOwned, Serialize};
use soos_protocol::codec::{decode, encode};
use soos_protocol::message::{decode_client_message, encode_request, ClientMessage};
use soos_protocol::types::{
    LastUnlockResponse, LockStateFaceResponse, LockStateResponse, LockWidgetState,
    LostModeSignResponse, ReasonClass, Request, RequestKind, Response, StatusResponse,
    TapUnlockNoticeResponse, UnlockGrant, UnlockMethod, Verdict, CURRENT_VERSION,
    LAST_UNLOCK_MARKER, LAST_UNLOCK_RESPONSE_MAX_PAYLOAD, LOST_MODE_SIGN_MARKER, REQUEST_ID_LEN,
};

const ID: [u8; REQUEST_ID_LEN] = [0x5A; REQUEST_ID_LEN];
const METHODS: [UnlockMethod; 5] = [
    UnlockMethod::Face,
    UnlockMethod::Arrival,
    UnlockMethod::Tap,
    UnlockMethod::SecurityKey,
    UnlockMethod::UsbStick,
];

fn answer(grant: Option<UnlockGrant>) -> LastUnlockResponse {
    LastUnlockResponse {
        version: CURRENT_VERSION,
        request_id: ID,
        marker: LAST_UNLOCK_MARKER,
        grant,
    }
}

/// Whether `frame` is accepted as an answer to `LastUnlock`, the way a client must check it.
fn accepted(frame: &[u8]) -> bool {
    decode::<LastUnlockResponse>(frame).is_ok_and(|a| a.is_current() && a.matches_request(&ID))
}

fn never_accepted<T: Serialize>(other: &T) {
    assert!(!accepted(&encode(other).unwrap()));
}

fn rejects<T: DeserializeOwned + 'static>(frame: &[u8]) -> bool {
    decode::<T>(frame).is_err()
}

#[test]
fn test_act8_wire_shape_and_exclusivity() {
    assert_eq!(RequestKind::LastUnlock as u8, 10);
    assert_eq!(RequestKind::LostModeSign as u8, 9);
    for (index, method) in METHODS.into_iter().enumerate() {
        assert_eq!(method as usize, index);
    }
    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::LastUnlock,
        request_id: ID,
        uid_hint: 1000,
        service: "soos-remote".into(),
        deadline_monotonic_ns: 0,
    };
    let (message, _) = decode_client_message(&encode_request(&request).unwrap()[4..]).unwrap();
    let ClientMessage::Request(back) = message else {
        panic!("a request");
    };
    assert_eq!(back.kind, RequestKind::LastUnlock);

    let grants = METHODS.map(|method| {
        Some(UnlockGrant {
            method,
            boot_ms: u64::MAX,
        })
    });
    let mut longest = 0;
    for grant in grants.into_iter().chain([None]) {
        let frame = encode(&answer(grant)).unwrap();
        longest = longest.max(frame.len() - 4);
        assert_eq!(decode::<LastUnlockResponse>(&frame).unwrap(), answer(grant));
        assert!(accepted(&frame));
        // It is never a verdict, a status, a notice or a lock state, nor a lost-mode sign.
        assert!(rejects::<Response>(&frame));
        assert!(rejects::<StatusResponse>(&frame));
        assert!(rejects::<TapUnlockNoticeResponse>(&frame));
        assert!(rejects::<LockStateResponse>(&frame));
        assert!(rejects::<LockStateFaceResponse>(&frame));
        assert!(!decode::<LostModeSignResponse>(&frame).is_ok_and(|a| a.is_current()));
    }
    assert_eq!(longest, LAST_UNLOCK_RESPONSE_MAX_PAYLOAD);
    assert_eq!(LAST_UNLOCK_RESPONSE_MAX_PAYLOAD, 48);
}

#[test]
fn test_act8_only_a_bound_current_answer_is_accepted() {
    let mut other = answer(None);
    other.marker = LOST_MODE_SIGN_MARKER;
    never_accepted(&other);
    let mut other = answer(None);
    other.version = CURRENT_VERSION.wrapping_add(1);
    never_accepted(&other);
    let mut other = answer(None);
    other.request_id[31] ^= 1;
    never_accepted(&other);
    for (show, contact) in [(false, ""), (true, ""), (true, "a"), (true, "Call me")] {
        never_accepted(&LostModeSignResponse {
            version: CURRENT_VERSION,
            request_id: ID,
            marker: LOST_MODE_SIGN_MARKER,
            show,
            contact: contact.into(),
        });
    }
    // A notice whose count is the marker itself.
    for last_unix_ms in [0, 1, u64::MAX] {
        never_accepted(&TapUnlockNoticeResponse {
            version: CURRENT_VERSION,
            request_id: ID,
            sequence: LAST_UNLOCK_MARKER.into(),
            last_unix_ms,
            phone: 0,
        });
    }
    never_accepted(&LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Idle,
        sequence: u64::MAX,
        face_in_view: true,
        remote_view: true,
    });
    never_accepted(&StatusResponse {
        version: CURRENT_VERSION,
        socket_ready: true,
        camera_ready: true,
        models_verified: true,
        is_healthy: true,
        pid: u32::MAX,
        uptime_secs: u64::MAX,
        memory_locked: true,
    });
    never_accepted(&LockStateResponse {
        version: CURRENT_VERSION,
        state: LockWidgetState::Idle,
        sequence: u64::MAX,
        remote_view: true,
    });
}

proptest! {
    /// No refusal and no notice is ever taken for an answer.
    #[test]
    fn test_act8_no_other_answer_is_accepted(
        verdict in 0_usize..4,
        reason in 0_usize..3,
        a in any::<u64>(),
        b in any::<u64>(),
        phone in any::<u32>(),
    ) {
        let verdict = [Verdict::Allow, Verdict::Deny, Verdict::Unavailable, Verdict::ProtocolError][verdict];
        let reason_class = [ReasonClass::FaceMatch, ReasonClass::RateLimited, ReasonClass::UidMismatch][reason];
        never_accepted(&Response {
            version: CURRENT_VERSION,
            request_id: ID,
            verdict,
            reason_class,
            issued_monotonic_ns: a,
            expires_monotonic_ns: b,
        });
        never_accepted(&TapUnlockNoticeResponse {
            version: CURRENT_VERSION,
            request_id: ID,
            sequence: u32::try_from(a % 1_000).unwrap().into(),
            last_unix_ms: b,
            phone,
        });
    }
}
