//! `EventKind::PasswordSucceeded` (GitHub #507, owner ruling of 2026-12-03) is a distinct,
//! stable wire value that round-trips through the strict codec.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Event, EventKind, CURRENT_VERSION};

#[test]
fn test_password_succeeded_has_a_distinct_discriminant() {
    assert_eq!(EventKind::PasswordFailed as u8, 0);
    assert_eq!(EventKind::PasswordSucceeded as u8, 1);
}

#[test]
fn test_password_succeeded_event_round_trips() {
    let event = Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordSucceeded,
        request_id: None,
        uid: Some(1000),
        service: "sudo".to_string(),
        timestamp_monotonic_ns: 42,
    };
    let encoded = encode(&event).expect("encode");
    let decoded: Event = decode(&encoded).expect("decode");
    assert_eq!(decoded, event);
}
