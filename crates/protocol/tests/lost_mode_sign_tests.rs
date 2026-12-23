//! LMS1–LMS2 (GitHub #908, owner decision 4 of 2026-12-23): the wire contract of the lost-mode
//! sign of the lock screen.
//!
//! - wire index: `RequestKind::LostModeSign` is 9, after `RemoteUnlockGate` 8, earlier indices
//!   unchanged;
//! - bound and exclusivity: a sign answer never exceeds `LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD` and
//!   never decodes as a `Response`, nor a `Response` as it;
//! - contact line: printable, bounded, no control, separator, bidirectional or invisible format
//!   character.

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
use soos_protocol::codec::{decode, encode};
use soos_protocol::message::{decode_client_message, encode_request, ClientMessage};
use soos_protocol::types::{
    lost_mode_contact_is_valid, LostModeSignResponse, ReasonClass, Request, RequestKind, Response,
    Verdict, CURRENT_VERSION, LOST_MODE_SIGN_MARKER, LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD,
    MAX_LOST_MODE_CONTACT_BYTES, MAX_LOST_MODE_CONTACT_CHARS, REQUEST_ID_LEN,
};

fn sign(show: bool, contact: &str) -> LostModeSignResponse {
    LostModeSignResponse {
        version: CURRENT_VERSION,
        request_id: [0x5A; REQUEST_ID_LEN],
        marker: LOST_MODE_SIGN_MARKER,
        show,
        contact: contact.to_owned(),
    }
}

/// LMS1: the wire index and the request round trip.
#[test]
fn test_lms1_kind_is_nine_and_round_trips() {
    assert_eq!(RequestKind::LostModeSign as u8, 9);
    assert_eq!(RequestKind::RemoteUnlockGate as u8, 8);
    assert_eq!(RequestKind::LostMode as u8, 4);
    let request = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::LostModeSign,
        request_id: [0x11; REQUEST_ID_LEN],
        uid_hint: 1000,
        service: "soos-lockstatus".into(),
        deadline_monotonic_ns: 0,
    };
    let frame = encode_request(&request).unwrap();
    let (message, _) = decode_client_message(&frame[4..]).unwrap();
    let ClientMessage::Request(back) = message else {
        panic!("a request");
    };
    assert_eq!(back.kind, RequestKind::LostModeSign);
}

/// LMS1: the answer round trips, stays within its bound, and is disjoint from `Response`.
#[test]
fn test_lms1_answer_is_bounded_and_disjoint_from_response() {
    let longest = "é".repeat(MAX_LOST_MODE_CONTACT_CHARS);
    assert!(longest.len() <= MAX_LOST_MODE_CONTACT_BYTES);
    for answer in [sign(false, ""), sign(true, ""), sign(true, &longest)] {
        let frame = encode(&answer).unwrap();
        assert!(frame.len() - 4 <= LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD);
        let back = decode::<LostModeSignResponse>(&frame).unwrap();
        assert_eq!(back, answer);
        assert!(back.is_current());
        assert!(back.matches_request(&[0x5A; REQUEST_ID_LEN]));
        assert!(decode::<Response>(&frame).is_err(), "never a Response");
    }
    for verdict in [
        Verdict::Allow,
        Verdict::Deny,
        Verdict::Unavailable,
        Verdict::ProtocolError,
    ] {
        for reason in [
            ReasonClass::PolicyRefused,
            ReasonClass::RateLimited,
            ReasonClass::UidMismatch,
        ] {
            let response = Response {
                version: CURRENT_VERSION,
                request_id: [0x5A; REQUEST_ID_LEN],
                verdict,
                reason_class: reason,
                issued_monotonic_ns: 123_456_789,
                expires_monotonic_ns: 2_123_456_789,
            };
            let frame = encode(&response).unwrap();
            assert!(
                decode::<LostModeSignResponse>(&frame).is_err(),
                "never a sign"
            );
        }
    }
}

/// LMS1: an answer with a wrong marker, a contact while hidden, or an invalid contact is not
/// current (the lock screen shows nothing).
#[test]
fn test_lms1_inconsistent_answers_are_not_current() {
    let mut wrong_marker = sign(true, "");
    wrong_marker.marker = 0x4C4E;
    assert!(!wrong_marker.is_current());
    assert!(!sign(false, "call me").is_current());
    assert!(!sign(true, "a\u{202E}b").is_current());
    let mut old = sign(true, "");
    old.version = CURRENT_VERSION.wrapping_add(1);
    assert!(!old.is_current());
}

/// LMS2: the contact line rules.
#[test]
fn test_lms2_contact_line_rules() {
    for ok in [
        "",
        "Call +33 6 00 00 00 00",
        "Reward if found: owner@example.org",
        "Rücksendung bitte",
        "Звоните: +7 900 000 00 00",
        "Récompense 50 €",
        "Ελάτε — \u{201C}merci\u{201D}",
    ] {
        assert!(lost_mode_contact_is_valid(ok), "{ok:?}");
    }
    assert!(lost_mode_contact_is_valid(
        &"x".repeat(MAX_LOST_MODE_CONTACT_CHARS)
    ));
    assert!(!lost_mode_contact_is_valid(
        &"x".repeat(MAX_LOST_MODE_CONTACT_CHARS + 1)
    ));
    for bad in [
        "line\nbreak",
        "tab\there",
        "nul\0",
        "esc\u{1b}[31m",
        "del\u{7f}",
        "bidi\u{202E}txt",
        "isolate\u{2066}x",
        "zero\u{200B}width",
        "bom\u{FEFF}",
        "sep\u{2028}x",
        "c1\u{85}",
        "tag\u{E0041}",
        "cgj\u{034F}",
        "vs\u{FE0F}",
        "combining e\u{0301}",
        "hangul\u{3164}filler",
        "private\u{E000}",
        "markup <b>",
        "amp &amp;",
        "gt >",
        "soft\u{AD}hyphen",
    ] {
        assert!(!lost_mode_contact_is_valid(bad), "{bad:?}");
    }
}

proptest! {
    /// LMS2: whatever the input, a valid contact is bounded and printable, and a valid answer
    /// round trips within its bound.
    #[test]
    fn prop_lms2_valid_contacts_are_bounded(text in "\\PC{0,80}") {
        if lost_mode_contact_is_valid(&text) {
            prop_assert!(text.chars().count() <= MAX_LOST_MODE_CONTACT_CHARS);
            prop_assert!(text.len() <= MAX_LOST_MODE_CONTACT_BYTES);
            prop_assert!(!text.chars().any(char::is_control));
            let frame = encode(&sign(true, &text)).unwrap();
            prop_assert!(frame.len() - 4 <= LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD);
        }
    }
}
