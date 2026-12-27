//! # soos-protocol
//!
//! Bounded IPC schemas and codec v1 for communication between the PAM module
//! (`pam_soos.so`) and the background daemon (`soos-daemon`).
//!
//! ## Design Principles
//!
//! - **Zero I/O**: This crate contains zero file, socket, or network dependencies.
//! - **Strictly Bounded**: Maximum serialized payload is constrained to [`MAX_MESSAGE_SIZE`] bytes.
//! - **Versioned**: Every message payload includes an explicit `version` field.
//! - **Memory Safe**: `#![forbid(unsafe_code)]` is strictly enforced.
//!
//! ## Protocol v1 Frame Layout
//!
//! Every frame is a 4-byte Big-Endian `u32` payload length followed by a `postcard`
//! payload. Postcard writes the struct fields in declaration order with no tags: `u8` is
//! one raw byte, `[u8; 32]` is 32 raw bytes, every other integer (`u32`, `u64`) and every
//! enum discriminant is an unsigned LEB128 varint, a `String` is a varint length followed
//! by UTF-8 bytes, and an `Option` is a one-byte tag (0 = None, 1 = Some) followed by the
//! value. Field widths therefore vary with the values (`uid_hint = 1` takes one byte,
//! `uid_hint = 1000` two).
//!
//! ```text
//! Frame:       payload_len (u32 BE, <= MAX_MESSAGE_SIZE) | payload
//! Request v1:  version (u8) | kind (varint) | request_id ([u8; 32]) | uid_hint (varint) |
//!              service (varint len + <= 64 bytes) | deadline_monotonic_ns (varint)
//! Response v1: version (u8) | request_id ([u8; 32]) | verdict (varint) |
//!              reason_class (varint) | issued_monotonic_ns (varint) |
//!              expires_monotonic_ns (varint)
//! ```
//!
//! Decoding is strict: the declared payload must be consumed exactly
//! ([`codec::CodecError::TrailingBytes`] otherwise). Client-to-daemon frames (`Request`,
//! `Event`) carry a one-byte message tag trailer (GitHub #204); see [`message`] and
//! `Docs/IPC_PROTOCOL.md`. The PIN blind relay of a physical security key unlock (GitHub #817)
//! adds four fixed-size tagged messages on the `Auth` connection; see [`key_relay`]. The
//! experimental sonar (GitHub #819 PR 3) adds one fixed-size, one-way tagged report; see
//! [`sonar`].

#![forbid(unsafe_code)]
#![deny(clippy::all, clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    reason = "Idiomatic protocol type naming"
)]

pub mod codec;
pub mod key_relay;
pub mod message;
pub mod service;
pub mod sonar;
pub mod types;

pub use codec::{decode, encode};
pub use key_relay::{
    decode_daemon_reply, decode_key_pin_hash, decode_key_pin_param, DaemonReply, KeyPinChallenge,
    KeyPinHash, KeyPinParam, KeyPinToken, KEY_RELAY_PIN_PROTOCOL,
};
pub use message::{
    decode_client_message, encode_event, encode_request, ClientMessage, FrameFormat, MessageError,
    MESSAGE_TAG_EVENT, MESSAGE_TAG_REQUEST,
};
pub use sonar::{
    decode_sonar_report, SonarReport, SonarReportError, SonarUnknownCause, SonarVerdict,
    MESSAGE_TAG_SONAR_REPORT,
};
pub use types::{
    lost_mode_contact_char_is_allowed, lost_mode_contact_is_valid, Event, EventKind,
    LastUnlockResponse, LockStateFaceResponse, LockStateResponse, LockWidgetState,
    LostModeSignResponse, ReasonClass, Request, RequestKind, Response, ResponseFreshnessError,
    StatusResponse, TapUnlockNoticeResponse, UnlockGrant, UnlockMethod, Verdict, CURRENT_VERSION,
    LAST_UNLOCK_MARKER, LAST_UNLOCK_RESPONSE_MAX_PAYLOAD, LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD,
    LOCK_STATE_RESPONSE_MAX_PAYLOAD, LOST_MODE_SIGN_MARKER, LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD,
    MAX_LOST_MODE_CONTACT_BYTES, MAX_LOST_MODE_CONTACT_CHARS, MAX_MESSAGE_SIZE,
    MAX_RESPONSE_FUTURE_SKEW_NS, MAX_SERVICE_LEN, REQUEST_ID_LEN,
    TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD,
};
