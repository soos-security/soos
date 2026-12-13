//! The D-Bus wire subset (spec §5.2 "Wire rules"; D-Bus specification, little-endian
//! sender): the method-call marshaller (five calls, `NO_AUTO_START`), the bounded defensive
//! reader (classification from the fixed header, replies parsed under their bounds,
//! unsolicited messages discarded by streaming), and the deadline-bounded write.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Instant;

use crate::{
    BacklightPath, KbdError, DISCARD_BUFFER_BYTES, KBD_IFACE, MAX_BACKLIGHTS,
    MAX_HEADER_FIELDS_BYTES, MAX_LEVEL, MAX_MESSAGE_BYTES, MAX_NAME_BYTES, MAX_SKIPPED_BYTES,
    UPOWER_IFACE, UPOWER_NAME, UPOWER_PATH,
};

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

/// The bus daemon (the `Hello` call).
const DBUS_NAME: &str = "org.freedesktop.DBus";
/// The bus daemon object.
const DBUS_PATH: &str = "/org/freedesktop/DBus";
/// Size of the fixed header.
const FIXED_HEADER_BYTES: u64 = 16;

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
    serial.checked_add(1).unwrap_or(1).max(1)
}

/// Pads `b` with zero bytes to a multiple of 8.
fn pad8(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(8) {
        b.push(0);
    }
}

/// One header field of signature `s` or `o` (`ty`): 8-aligned, code, the variant signature,
/// the `u32` length, the bytes, a NUL.
fn push_string_field(b: &mut Vec<u8>, code: u8, ty: u8, value: &str) -> Result<(), KbdError> {
    let len = u32::try_from(value.len()).map_err(|_| KbdError::Protocol)?;
    pad8(b);
    b.extend_from_slice(&[code, 1, ty, 0]);
    b.extend_from_slice(&len.to_le_bytes());
    b.extend_from_slice(value.as_bytes());
    b.push(0);
    Ok(())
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
    let (path, interface, member, destination, arg) = match call {
        Call::Hello => (DBUS_PATH, DBUS_NAME, "Hello", DBUS_NAME, None),
        Call::EnumerateKbdBacklights => (
            UPOWER_PATH,
            UPOWER_IFACE,
            "EnumerateKbdBacklights",
            UPOWER_NAME,
            None,
        ),
        Call::GetMaxBrightness(p) => (p.as_str(), KBD_IFACE, "GetMaxBrightness", UPOWER_NAME, None),
        Call::GetBrightness(p) => (p.as_str(), KBD_IFACE, "GetBrightness", UPOWER_NAME, None),
        Call::SetBrightness(p, level) => {
            if !(0..=MAX_LEVEL).contains(level) {
                return Err(KbdError::Protocol);
            }
            (
                p.as_str(),
                KBD_IFACE,
                "SetBrightness",
                UPOWER_NAME,
                Some(*level),
            )
        }
    };
    let body_len: u32 = if arg.is_some() { 4 } else { 0 };
    let mut b = vec![b'l', MSG_METHOD_CALL, FLAG_NO_AUTO_START, 1];
    b.extend_from_slice(&body_len.to_le_bytes());
    b.extend_from_slice(&serial.to_le_bytes());
    // Offset 12: the header-field array length, patched below.
    b.extend_from_slice(&[0, 0, 0, 0]);
    push_string_field(&mut b, FIELD_PATH, b'o', path)?;
    push_string_field(&mut b, FIELD_INTERFACE, b's', interface)?;
    push_string_field(&mut b, FIELD_MEMBER, b's', member)?;
    push_string_field(&mut b, FIELD_DESTINATION, b's', destination)?;
    if arg.is_some() {
        pad8(&mut b);
        b.extend_from_slice(&[FIELD_SIGNATURE, 1, b'g', 0, 1, b'i', 0]);
    }
    let fields_len = b
        .len()
        .checked_sub(16)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(KbdError::Protocol)?;
    let slot = b.get_mut(12..16).ok_or(KbdError::Protocol)?;
    slot.copy_from_slice(&fields_len.to_le_bytes());
    pad8(&mut b);
    if let Some(v) = arg {
        b.extend_from_slice(&v.to_le_bytes());
    }
    Ok(b)
}

/// Maps an I/O error of the reader: a timeout is `Timeout`, anything else `Closed`.
fn io_error(e: &std::io::Error) -> KbdError {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => KbdError::Timeout,
        _ => KbdError::Closed,
    }
}

/// Fills `buf` from `r`; end of stream is `Closed`.
fn fill<R: Read + ?Sized>(r: &mut R, buf: &mut [u8]) -> Result<(), KbdError> {
    let mut done = 0usize;
    while let Some(rest) = buf.get_mut(done..) {
        if rest.is_empty() {
            break;
        }
        match r.read(rest) {
            Ok(0) => return Err(KbdError::Closed),
            Ok(n) => done = done.saturating_add(n),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(io_error(&e)),
        }
    }
    Ok(())
}

/// Reads and drops `n` bytes through one fixed stack buffer (never allocated).
fn discard<R: Read + ?Sized>(r: &mut R, mut n: u64) -> Result<(), KbdError> {
    let mut buf = [0u8; DISCARD_BUFFER_BYTES];
    while n > 0 {
        let chunk =
            usize::try_from(n).map_or(DISCARD_BUFFER_BYTES, |n| n.min(DISCARD_BUFFER_BYTES));
        let slot = buf.get_mut(..chunk).ok_or(KbdError::Protocol)?;
        fill(r, slot)?;
        n = n.saturating_sub(u64::try_from(chunk).unwrap_or(u64::MAX));
    }
    Ok(())
}

/// `x` rounded up to a multiple of 8.
fn up8(x: u64) -> Option<u64> {
    x.checked_add(7).map(|v| v & !7)
}

/// A bounded cursor over a message part whose first byte sits at an 8-aligned offset of the
/// message (the header-field array at 16, the body at the padded header end), so alignment
/// relative to the part equals alignment relative to the message.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
    big_endian: bool,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], big_endian: bool) -> Self {
        Self {
            data,
            pos: 0,
            big_endian,
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn align(&mut self, a: usize) -> Result<(), KbdError> {
        let rem = self.pos.checked_rem(a).ok_or(KbdError::Protocol)?;
        if rem != 0 {
            let pad = a.checked_sub(rem).ok_or(KbdError::Protocol)?;
            self.take(pad)?;
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], KbdError> {
        let end = self.pos.checked_add(n).ok_or(KbdError::Protocol)?;
        let s = self.data.get(self.pos..end).ok_or(KbdError::Protocol)?;
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, KbdError> {
        self.take(1)?.first().copied().ok_or(KbdError::Protocol)
    }

    fn u32(&mut self) -> Result<u32, KbdError> {
        self.align(4)?;
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| KbdError::Protocol)?;
        Ok(if self.big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    /// `s` or `o`: length at most `MAX_NAME_BYTES`, a NUL at exactly `len`, no interior NUL,
    /// valid UTF-8.
    fn string(&mut self) -> Result<String, KbdError> {
        let len = usize::try_from(self.u32()?).map_err(|_| KbdError::Protocol)?;
        if len > MAX_NAME_BYTES {
            return Err(KbdError::Protocol);
        }
        let bytes = self.take(len)?;
        if self.u8()? != 0 || bytes.contains(&0) {
            return Err(KbdError::Protocol);
        }
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| KbdError::Protocol)
    }

    /// `g`: one length byte, the bytes, a NUL.
    fn signature(&mut self) -> Result<String, KbdError> {
        let len = usize::from(self.u8()?);
        let bytes = self.take(len)?;
        if self.u8()? != 0 || bytes.contains(&0) {
            return Err(KbdError::Protocol);
        }
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| KbdError::Protocol)
    }

    /// Skips one value of a basic type (`y b n q i u x t d h s o g`).
    fn skip_basic(&mut self, ty: u8) -> Result<(), KbdError> {
        match ty {
            b'y' => self.take(1).map(|_| ()),
            b'n' | b'q' => self.align(2).and_then(|()| self.take(2)).map(|_| ()),
            b'b' | b'i' | b'u' | b'h' => self.u32().map(|_| ()),
            b'x' | b't' | b'd' => self.align(8).and_then(|()| self.take(8)).map(|_| ()),
            b's' | b'o' => self.string().map(|_| ()),
            b'g' => self.signature().map(|_| ()),
            _ => Err(KbdError::Protocol),
        }
    }
}

/// The D-Bus object path syntax: `/`, or `/`-separated non-empty elements of
/// `[A-Za-z0-9_]`, no trailing `/`.
fn is_object_path(s: &str) -> bool {
    if s == "/" {
        return true;
    }
    let Some(rest) = s.strip_prefix('/') else {
        return false;
    };
    rest.split('/')
        .all(|e| !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// The fields of a reply that matter.
#[derive(Default)]
struct ReplyFields {
    reply_serial: Option<u32>,
    error_name: Option<String>,
    signature: Option<String>,
}

/// Parses the header-field array of a reply (auditor constraint 2): known codes
/// type-checked, `UNIX_FDS` refused, unknown codes skipped only with one basic-type
/// signature.
fn parse_fields(data: &[u8], big_endian: bool) -> Result<ReplyFields, KbdError> {
    let mut c = Cursor::new(data, big_endian);
    let mut out = ReplyFields::default();
    while !c.at_end() {
        c.align(8)?;
        let code = c.u8()?;
        let sig = c.signature()?;
        let ty = match sig.as_bytes() {
            [one] => *one,
            _ => return Err(KbdError::Protocol),
        };
        let want = match code {
            FIELD_PATH => Some(b'o'),
            FIELD_INTERFACE | FIELD_MEMBER | FIELD_ERROR_NAME | FIELD_DESTINATION
            | FIELD_SENDER => Some(b's'),
            FIELD_REPLY_SERIAL => Some(b'u'),
            FIELD_SIGNATURE => Some(b'g'),
            FIELD_UNIX_FDS => return Err(KbdError::Protocol),
            _ => None,
        };
        if want.is_some_and(|w| w != ty) {
            return Err(KbdError::Protocol);
        }
        match code {
            FIELD_REPLY_SERIAL => out.reply_serial = Some(c.u32()?),
            FIELD_ERROR_NAME => out.error_name = Some(c.string()?),
            FIELD_SIGNATURE => out.signature = Some(c.signature()?),
            FIELD_PATH => {
                if !is_object_path(&c.string()?) {
                    return Err(KbdError::Protocol);
                }
            }
            _ => c.skip_basic(ty)?,
        }
    }
    Ok(out)
}

/// The error name of an `ERROR` reply mapped to its variant (exact compare).
fn map_error_name(name: &str) -> KbdError {
    match name {
        "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner" => KbdError::ServiceUnavailable,
        "org.freedesktop.DBus.Error.UnknownObject"
        | "org.freedesktop.DBus.Error.UnknownMethod"
        | "org.freedesktop.DBus.Error.UnknownInterface" => KbdError::NoSuchObject,
        "org.freedesktop.DBus.Error.AccessDenied"
        | "org.freedesktop.DBus.Error.AuthFailed"
        | "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" => KbdError::Denied,
        _ => KbdError::Failed,
    }
}

/// Parses a matched `METHOD_RETURN` body against the expected signature; the body must be
/// consumed exactly.
fn parse_body(
    body: &[u8],
    signature: Option<&str>,
    expect: Expect,
    big_endian: bool,
) -> Result<Body, KbdError> {
    let sig = signature.unwrap_or("");
    let mut c = Cursor::new(body, big_endian);
    let parsed = match expect {
        Expect::Empty if sig.is_empty() => Body::Empty,
        Expect::Int if sig == "i" => Body::Int(i32::from_ne_bytes(c.u32()?.to_ne_bytes())),
        Expect::Str if sig == "s" => Body::Str(c.string()?),
        Expect::Paths if sig == "ao" => {
            let len = usize::try_from(c.u32()?).map_err(|_| KbdError::Protocol)?;
            if len > body.len().saturating_sub(c.pos) {
                return Err(KbdError::Protocol);
            }
            // The elements are 4-aligned: the cursor is already at offset 4.
            let end = c.pos.checked_add(len).ok_or(KbdError::Protocol)?;
            let mut paths = Vec::new();
            while c.pos < end {
                if paths.len() >= MAX_BACKLIGHTS {
                    return Err(KbdError::Protocol);
                }
                c.align(4)?;
                let p = c.string()?;
                if !is_object_path(&p) {
                    return Err(KbdError::Protocol);
                }
                paths.push(p);
            }
            if c.pos != end {
                return Err(KbdError::Protocol);
            }
            Body::Paths(paths)
        }
        _ => return Err(KbdError::Protocol),
    };
    if !c.at_end() {
        return Err(KbdError::Protocol);
    }
    Ok(parsed)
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
    let mut skipped: u64 = 0;
    loop {
        // Step 1: classify from the fixed header only.
        let mut head = [0u8; 16];
        fill(r, &mut head)?;
        let big_endian = match head.first() {
            Some(b'l') => false,
            Some(b'B') => true,
            _ => return Err(KbdError::Protocol),
        };
        let word = |at: usize| -> Result<u32, KbdError> {
            let end = at.checked_add(4).ok_or(KbdError::Protocol)?;
            let b: [u8; 4] = head
                .get(at..end)
                .and_then(|s| s.try_into().ok())
                .ok_or(KbdError::Protocol)?;
            Ok(if big_endian {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            })
        };
        let ty = head.get(1).copied().ok_or(KbdError::Protocol)?;
        let version = head.get(3).copied().ok_or(KbdError::Protocol)?;
        let body_len = u64::from(word(4)?);
        let fields_len = u64::from(word(12)?);
        let header_end = FIXED_HEADER_BYTES
            .checked_add(fields_len)
            .and_then(up8)
            .ok_or(KbdError::Protocol)?;
        let total = header_end.checked_add(body_len).ok_or(KbdError::Protocol)?;
        let after_skip = skipped.checked_add(total).ok_or(KbdError::Protocol)?;
        if ty != MSG_METHOD_RETURN && ty != MSG_ERROR {
            // Never parsed: a call to us, a signal, or an unknown type.
            if after_skip > MAX_SKIPPED_BYTES {
                return Err(KbdError::Protocol);
            }
            discard(r, total.saturating_sub(FIXED_HEADER_BYTES))?;
            skipped = after_skip;
            continue;
        }

        // Step 2: a reply, parsed under its bounds.
        if version != 1 {
            return Err(KbdError::Protocol);
        }
        let fields_n = usize::try_from(fields_len).map_err(|_| KbdError::Protocol)?;
        if fields_n > MAX_HEADER_FIELDS_BYTES {
            return Err(KbdError::Protocol);
        }
        let mut field_buf = [0u8; MAX_HEADER_FIELDS_BYTES];
        let fields = field_buf.get_mut(..fields_n).ok_or(KbdError::Protocol)?;
        fill(r, fields)?;
        let parsed = parse_fields(fields, big_endian)?;
        let Some(reply_serial) = parsed.reply_serial else {
            return Err(KbdError::Protocol);
        };
        if ty == MSG_ERROR && parsed.error_name.is_none() {
            return Err(KbdError::Protocol);
        }
        let padding = header_end
            .checked_sub(FIXED_HEADER_BYTES)
            .and_then(|n| n.checked_sub(fields_len))
            .ok_or(KbdError::Protocol)?;

        // Matching: another serial is a stray reply, discarded and counted.
        if reply_serial != serial {
            if after_skip > MAX_SKIPPED_BYTES {
                return Err(KbdError::Protocol);
            }
            discard(r, padding.saturating_add(body_len))?;
            skipped = after_skip;
            continue;
        }
        if total > u64::try_from(MAX_MESSAGE_BYTES).unwrap_or(u64::MAX) {
            return Err(KbdError::Protocol);
        }
        discard(r, padding)?;
        if ty == MSG_ERROR {
            // The error body is discarded unparsed; the name never leaves the crate.
            discard(r, body_len)?;
            let name = parsed.error_name.unwrap_or_default();
            return Err(map_error_name(&name));
        }
        let body_n = usize::try_from(body_len).map_err(|_| KbdError::Protocol)?;
        // Bounded: `total`, and so the body, is at most `MAX_MESSAGE_BYTES` here.
        let mut body = vec![0u8; body_n];
        fill(r, &mut body)?;
        return parse_body(&body, parsed.signature.as_deref(), expect, big_endian);
    }
}

/// Writes all of `bytes` to `stream`, setting the write timeout to the time left before
/// `until` before every write; a zero remaining time or a timed-out write is `Timeout`.
///
/// # Errors
/// [`KbdError::Timeout`], [`KbdError::Closed`].
pub fn write_all_until(stream: &UnixStream, bytes: &[u8], until: Instant) -> Result<(), KbdError> {
    let mut done = 0usize;
    let mut writer = stream;
    while let Some(rest) = bytes.get(done..) {
        if rest.is_empty() {
            break;
        }
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(KbdError::Timeout);
        }
        stream
            .set_write_timeout(Some(remaining))
            .map_err(|_| KbdError::Closed)?;
        match writer.write(rest) {
            Ok(0) => return Err(KbdError::Closed),
            Ok(n) => done = done.saturating_add(n),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(io_error(&e)),
        }
    }
    Ok(())
}
