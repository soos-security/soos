//! The SASL `EXTERNAL` handshake (spec §5.2 "SASL"): one NUL byte, `AUTH EXTERNAL <hex of
//! the ASCII decimal uid>\r\n`, accept only `OK <32 hex>\r\n` (line at most
//! `MAX_SASL_LINE_BYTES`, read byte by byte under the deadline), then `BEGIN\r\n`. No
//! `NEGOTIATE_UNIX_FD`.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::time::Instant;

use crate::client::DeadlineReader;
use crate::wire::write_all_until;
use crate::{KbdError, MAX_SASL_LINE_BYTES};

/// The hex digits of the SASL encoding.
const HEX: &[u8; 16] = b"0123456789abcdef";
/// The length of the server GUID of the `OK` line.
const GUID_HEX_DIGITS: usize = 32;

/// The `AUTH` line: the hex of the ASCII decimal uid (1000 → `31303030`).
fn auth_line(uid: u32) -> Vec<u8> {
    let mut line = b"\0AUTH EXTERNAL ".to_vec();
    for b in uid.to_string().bytes() {
        for nibble in [b >> 4, b & 0x0F] {
            if let Some(d) = HEX.get(usize::from(nibble)) {
                line.push(*d);
            }
        }
    }
    line.extend_from_slice(b"\r\n");
    line
}

/// Reads one CRLF line byte by byte under `until`: a `\n` not preceded by `\r`, an end of
/// stream inside the line, or more than `MAX_SASL_LINE_BYTES` (CRLF included) is `Auth`.
fn read_line(stream: &UnixStream, until: Instant) -> Result<Vec<u8>, KbdError> {
    let mut reader = DeadlineReader::new(stream, until);
    let mut line = Vec::new();
    while line.len() < MAX_SASL_LINE_BYTES {
        let mut b = [0u8; 1];
        match reader.read(&mut b) {
            Ok(0) => return Err(KbdError::Auth),
            Ok(_) => {}
            Err(e) => {
                return Err(match e.kind() {
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                        KbdError::Timeout
                    }
                    _ => KbdError::Closed,
                })
            }
        }
        let [byte] = b;
        if byte == b'\n' {
            if line.last() == Some(&b'\r') {
                line.push(byte);
                return Ok(line);
            }
            return Err(KbdError::Auth);
        }
        line.push(byte);
    }
    Err(KbdError::Auth)
}

/// Whether `line` is exactly `OK <32 hex>\r\n`.
fn is_ok_line(line: &[u8]) -> bool {
    line.strip_prefix(b"OK ")
        .and_then(|rest| rest.strip_suffix(b"\r\n"))
        .is_some_and(|guid| guid.len() == GUID_HEX_DIGITS && guid.iter().all(u8::is_ascii_hexdigit))
}

/// Runs the handshake on `stream` as `uid`, all under `until`.
pub(crate) fn handshake(stream: &UnixStream, uid: u32, until: Instant) -> Result<(), KbdError> {
    write_all_until(stream, &auth_line(uid), until)?;
    let line = read_line(stream, until)?;
    if !is_ok_line(&line) {
        return Err(KbdError::Auth);
    }
    write_all_until(stream, b"BEGIN\r\n", until)
}
