//! Listener-owner check (spec §3.3 "Server owner check", Revision 9): every LISTEN entry on
//! the port in `/proc/net/tcp` and `/proc/net/tcp6` must belong to the expected uid, and at
//! least one of them must be on an accepted local address (loopback or the wildcard, in the
//! forms the kernel prints).

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

/// Most lines read from one file.
pub const MAX_PROC_LINES: usize = 4096;
/// Longest accepted line.
pub const MAX_PROC_LINE_BYTES: usize = 512;
/// Most LISTEN entries on the port kept across both tables (GitHub #743 part 4, R-1).
pub const MAX_PORT_LISTENERS: usize = 64;
/// The default expected owner of the server (root).
pub const DEFAULT_SERVER_UID: u32 = 0;

/// A refusal of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OwnerError {
    /// A LISTEN entry on the port belongs to another uid.
    #[error("openrgb server not owned by the expected user")]
    NotOwned,
    /// No LISTEN entry on an accepted address.
    #[error("openrgb server not listening")]
    NoListener,
    /// A line that is not a socket entry.
    #[error("openrgb listener table malformed")]
    Malformed,
    /// Too many lines or a line too long.
    #[error("openrgb listener table too long")]
    TooLong,
    /// The table could not be read.
    #[error("openrgb listener table unreadable")]
    Io,
}

/// The `tcp` local addresses accepted for the address match: `127.0.0.1` and `0.0.0.0`.
const ACCEPTED_V4: [&str; 2] = ["0100007F", "00000000"];
/// The `tcp6` local addresses accepted for the address match (host-order 32-bit words):
/// `::1`, `::`, `::ffff:127.0.0.1` and `::ffff:0.0.0.0`.
const ACCEPTED_V6: [&str; 4] = [
    "00000000000000000000000001000000",
    "00000000000000000000000000000000",
    "0000000000000000FFFF00000100007F",
    "0000000000000000FFFF000000000000",
];
/// The kernel's `TCP_LISTEN` state.
const STATE_LISTEN: &str = "0A";

/// One parsed socket entry.
struct Entry<'a> {
    address: &'a str,
    port: &'a str,
    state: &'a str,
    uid: u32,
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Splits `ADDR:PORT` (the port is the 4 hex digits after the last `:`).
fn split_endpoint(field: &str, address_len: usize) -> Result<(&str, &str), OwnerError> {
    let (address, port) = field.rsplit_once(':').ok_or(OwnerError::Malformed)?;
    if address.len() != address_len || !is_hex(address) || port.len() != 4 || !is_hex(port) {
        return Err(OwnerError::Malformed);
    }
    Ok((address, port))
}

/// Parses one socket line: `sl: local remote st tx:rx tr:when retrnsmt uid …`.
fn parse_entry(line: &str, address_len: usize) -> Result<Entry<'_>, OwnerError> {
    let mut fields = line.split_ascii_whitespace();
    let mut next = || fields.next().ok_or(OwnerError::Malformed);
    let slot = next()?;
    let digits = slot.strip_suffix(':').ok_or(OwnerError::Malformed)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(OwnerError::Malformed);
    }
    let (address, port) = split_endpoint(next()?, address_len)?;
    split_endpoint(next()?, address_len)?;
    let state = next()?;
    if state.len() != 2 || !is_hex(state) {
        return Err(OwnerError::Malformed);
    }
    next()?;
    next()?;
    next()?;
    let uid_field = next()?;
    if !uid_field.bytes().all(|b| b.is_ascii_digit()) {
        return Err(OwnerError::Malformed);
    }
    let uid = uid_field
        .parse::<u32>()
        .map_err(|_| OwnerError::Malformed)?;
    Ok(Entry {
        address,
        port,
        state,
        uid,
    })
}

/// The LISTEN entries on `port_hex` of one table: `(on an accepted address, uid)`.
fn listeners(
    table: &str,
    address_len: usize,
    accepted: &[&str],
    port_hex: &str,
) -> Result<Vec<(bool, u32)>, OwnerError> {
    let mut lines = 0usize;
    for line in table.lines() {
        lines = lines.saturating_add(1);
        if lines > MAX_PROC_LINES || line.len() > MAX_PROC_LINE_BYTES {
            return Err(OwnerError::TooLong);
        }
    }
    let mut out = Vec::new();
    // The first line is the column header.
    for line in table.lines().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let entry = parse_entry(line, address_len)?;
        if entry.state == STATE_LISTEN && entry.port == port_hex {
            out.push((accepted.contains(&entry.address), entry.uid));
        }
    }
    Ok(out)
}

/// Pure check over the two table texts.
///
/// # Errors
/// Every [`OwnerError`] but `Io`.
pub fn check_listeners(
    tcp: &str,
    tcp6: &str,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    let port_hex = format!("{port:04X}");
    let mut all = listeners(tcp, 8, &ACCEPTED_V4, &port_hex)?;
    all.extend(listeners(tcp6, 32, &ACCEPTED_V6, &port_hex)?);
    if all.iter().any(|(_, uid)| *uid != expected_uid) {
        return Err(OwnerError::NotOwned);
    }
    if !all.iter().any(|(accepted, _)| *accepted) {
        return Err(OwnerError::NoListener);
    }
    Ok(())
}

/// Streamed check over the two tables (GitHub #743 part 4, R-1): `tcp6` `None` is an empty
/// table.
///
/// TDD Red phase: deliberately incomplete body.
///
/// # Errors
/// Every [`OwnerError`].
pub fn check_listeners_from<A: std::io::BufRead, B: std::io::BufRead>(
    tcp: A,
    tcp6: Option<B>,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    let _unused = (tcp, tcp6, port, expected_uid);
    Err(OwnerError::Io)
}

/// The most bytes read from one table.
fn max_table_bytes() -> u64 {
    let per_line = MAX_PROC_LINE_BYTES.saturating_add(1);
    u64::try_from(MAX_PROC_LINES.saturating_mul(per_line)).unwrap_or(u64::MAX)
}

/// Reads one table, bounded; `Ok(None)` when the file does not exist.
fn read_table(path: &Path) -> Result<Option<String>, OwnerError> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(OwnerError::Io),
    };
    let limit = max_table_bytes();
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| OwnerError::Io)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > limit {
        return Err(OwnerError::TooLong);
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| OwnerError::Malformed)
}

/// The check over the two tables as read: a missing `tcp6` (IPv6 disabled) is an empty
/// table; a missing `tcp` is an I/O error.
fn check_tables(
    tcp: Option<&str>,
    tcp6: Option<&str>,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    let tcp = tcp.ok_or(OwnerError::Io)?;
    check_listeners(tcp, tcp6.unwrap_or(""), port, expected_uid)
}

/// Reads `/proc/net/tcp` and `/proc/net/tcp6` (bounded) and runs [`check_listeners`].
///
/// # Errors
/// Every [`OwnerError`].
pub fn check_server_owner(port: u16, expected_uid: u32) -> Result<(), OwnerError> {
    let tcp = read_table(Path::new("/proc/net/tcp"))?;
    let tcp6 = read_table(Path::new("/proc/net/tcp6"))?;
    check_tables(tcp.as_deref(), tcp6.as_deref(), port, expected_uid)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "Developer unit test of auditor constraint C10 utilizes direct assertions"
    )]

    use super::{check_tables, OwnerError};

    const LISTEN: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1A56 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 1 1 0000000000000000 100 0 0 10 0\n";

    /// Auditor constraint C10: a missing `/proc/net/tcp6` (IPv6 disabled) is an empty table,
    /// not an I/O error; a missing `/proc/net/tcp` is an I/O error.
    #[test]
    fn test_ita37_missing_tcp6_is_an_empty_table() {
        assert_eq!(check_tables(Some(LISTEN), None, 6742, 0), Ok(()));
        assert_eq!(
            check_tables(Some(LISTEN), None, 6742, 1000),
            Err(OwnerError::NotOwned)
        );
        assert_eq!(check_tables(None, Some(""), 6742, 0), Err(OwnerError::Io));
    }
}
