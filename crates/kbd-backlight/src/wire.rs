//! The D-Bus wire subset (spec §5.2 "Wire rules"; D-Bus specification, little-endian
//! sender): the method-call marshaller (five calls, `NO_AUTO_START`), the bounded defensive
//! reader (classification from the fixed header, replies parsed under their bounds,
//! unsolicited messages discarded by streaming), and the deadline-bounded write.
//!
//! TDD Red phase: every function is a stub with the specified signature.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::time::Instant;

use crate::{BacklightPath, KbdError};

/// Message type `METHOD_CALL`.
pub const MSG_METHOD_CALL: u8 = 1;
/// Message type `METHOD_RETURN`.
pub const MSG_METHOD_RETURN: u8 = 2;
/// Message type `ERROR`.
pub const MSG_ERROR: u8 = 3;
/// Message type `SIGNAL`.
pub const MSG_SIGNAL: u8 = 4;
/// Header flag `NO_AUTO_START`: never start `upowerd` by bus activation.
pub const FLAG_NO_AUTO_START: u8 = 0x02;

/// Header field `PATH` (`o`).
pub const FIELD_PATH: u8 = 1;
/// Header field `INTERFACE` (`s`).
pub const FIELD_INTERFACE: u8 = 2;
/// Header field `MEMBER` (`s`).
pub const FIELD_MEMBER: u8 = 3;
/// Header field `ERROR_NAME` (`s`).
pub const FIELD_ERROR_NAME: u8 = 4;
/// Header field `REPLY_SERIAL` (`u`).
pub const FIELD_REPLY_SERIAL: u8 = 5;
/// Header field `DESTINATION` (`s`).
pub const FIELD_DESTINATION: u8 = 6;
/// Header field `SENDER` (`s`).
pub const FIELD_SENDER: u8 = 7;
/// Header field `SIGNATURE` (`g`).
pub const FIELD_SIGNATURE: u8 = 8;
/// Header field `UNIX_FDS` (`u`): refused in a reply.
pub const FIELD_UNIX_FDS: u8 = 9;

/// The only calls ever encoded (spec §5.2 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call<'a> {
    /// `org.freedesktop.DBus.Hello`; reply `s`.
    Hello,
    /// `org.freedesktop.UPower.EnumerateKbdBacklights`; reply `ao`.
    EnumerateKbdBacklights,
    /// `KbdBacklight.GetMaxBrightness`; reply `i`.
    GetMaxBrightness(&'a BacklightPath),
    /// `KbdBacklight.GetBrightness`; reply `i`.
    GetBrightness(&'a BacklightPath),
    /// `KbdBacklight.SetBrightness(i)`; reply empty.
    SetBrightness(&'a BacklightPath, i32),
}

/// The reply signature a call expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// No body, no `SIGNATURE` field (`SetBrightness`).
    Empty,
    /// `i`.
    Int,
    /// `s` (`Hello`).
    Str,
    /// `ao` (at most `MAX_BACKLIGHTS` paths).
    Paths,
}

/// A parsed reply body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// No body.
    Empty,
    /// One `i`.
    Int(i32),
    /// One `s` (bounded by `MAX_NAME_BYTES`).
    Str(String),
    /// One `ao` (validated object paths, at most `MAX_BACKLIGHTS`).
    Paths(Vec<String>),
}

/// The serial after `serial`: `+1`, wrapping from `u32::MAX` to 1, never 0.
#[must_use]
pub fn next_serial(serial: u32) -> u32 {
    // TDD Red stub.
    let _ = serial;
    0
}

/// Encodes one method call with `serial`: fixed header `l`, type 1, flags `NO_AUTO_START`,
/// version 1, body length, serial; header fields `PATH`, `INTERFACE`, `MEMBER`,
/// `DESTINATION`, then `SIGNATURE` only when the body is non-empty, each 8-aligned; padding
/// to 8; the body.
///
/// # Errors
/// [`KbdError::Protocol`] for a `SetBrightness` level outside `0..=MAX_LEVEL` (nothing to
/// send).
pub fn encode_call(call: &Call<'_>, serial: u32) -> Result<Vec<u8>, KbdError> {
    // TDD Red stub.
    let _ = (call, serial);
    Ok(Vec::new())
}

/// Reads messages from `r` until the reply (`METHOD_RETURN` or `ERROR`) whose
/// `REPLY_SERIAL` is `serial`; every other message is discarded by streaming through a
/// fixed `DISCARD_BUFFER_BYTES` buffer (counted against `MAX_SKIPPED_BYTES`). An error reply
/// maps to its [`KbdError`] variant. The caller bounds the time through `r` (every read of
/// the production reader sets the remaining deadline).
///
/// # Errors
/// [`KbdError`]: `Protocol` for a malformed or oversized reply or skip, `Closed` at EOF,
/// `Timeout` when `r` times out, the mapped variant of an error reply.
pub fn read_reply<R: Read + ?Sized>(
    r: &mut R,
    serial: u32,
    expect: Expect,
) -> Result<Body, KbdError> {
    // TDD Red stub.
    let _ = (r, serial, expect);
    Err(KbdError::Closed)
}

/// Writes all of `bytes` to `stream`, setting the write timeout to the time left before
/// `until` before every write; a zero remaining time or a timed-out write is `Timeout`.
///
/// # Errors
/// [`KbdError::Timeout`], [`KbdError::Closed`].
pub fn write_all_until(stream: &UnixStream, bytes: &[u8], until: Instant) -> Result<(), KbdError> {
    // TDD Red stub.
    let _ = (stream, bytes, until);
    Ok(())
}
