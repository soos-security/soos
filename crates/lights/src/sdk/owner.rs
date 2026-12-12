//! Listener-owner check (spec §3.3 "Server owner check", Revision 9): every LISTEN entry on
//! the port in `/proc/net/tcp` and `/proc/net/tcp6` must belong to the expected uid, and at
//! least one of them must be on an accepted local address (loopback or the wildcard, in the
//! forms the kernel prints).
//!
//! The tables are streamed (GitHub #743 part 4, R-1): one reused line buffer of at most
//! `MAX_PROC_LINE_BYTES + 1` bytes and at most `MAX_PORT_LISTENERS` kept matches, so one check
//! peaks at about 9 KB whatever the table size (8 KiB reader buffer included).

use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::Path;

/// Most lines read from one file, its header included (GitHub #743 part 4, R-1).
pub const MAX_PROC_LINES: usize = 65_536;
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

/// Capacity of the reader of one `/proc/net` table.
const PROC_READ_BUFFER_BYTES: usize = 8192;

/// The address rules of one table.
struct Table<'a> {
    address_len: usize,
    accepted: &'a [&'a str],
}

const TABLE_V4: Table<'static> = Table {
    address_len: 8,
    accepted: &ACCEPTED_V4,
};
const TABLE_V6: Table<'static> = Table {
    address_len: 32,
    accepted: &ACCEPTED_V6,
};

/// Streams one table and appends its LISTEN entries on `port_hex` to `found`:
/// `(on an accepted address, uid)`.
///
/// Every line counts toward `MAX_PROC_LINES`, the header and blank lines included; the header
/// is counted and length-checked, never parsed. A count or a length past its bound is `TooLong`
/// at once. A parse error is remembered (the first one) and reading continues to EOF with the
/// same bounds, so `TooLong` wins over `Malformed` within the table; the remembered `Malformed`
/// is returned at EOF. More than `MAX_PORT_LISTENERS` matches in `found` is `TooLong`.
fn scan_table<R: BufRead>(
    mut reader: R,
    table: &Table<'_>,
    port_hex: &str,
    found: &mut Vec<(bool, u32)>,
) -> Result<(), OwnerError> {
    let take_limit = u64::try_from(MAX_PROC_LINE_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
    let mut line = Vec::with_capacity(MAX_PROC_LINE_BYTES.saturating_add(1));
    let mut count = 0usize;
    let mut malformed = false;
    loop {
        line.clear();
        let read = (&mut reader)
            .take(take_limit)
            .read_until(b'\n', &mut line)
            .map_err(|_| OwnerError::Io)?;
        if read == 0 {
            break;
        }
        count = count.saturating_add(1);
        if count > MAX_PROC_LINES {
            return Err(OwnerError::TooLong);
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.len() > MAX_PROC_LINE_BYTES {
            return Err(OwnerError::TooLong);
        }
        // The first line is the column header; after a parse error only the bounds matter.
        if count == 1 || malformed {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&line) else {
            malformed = true;
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let Ok(entry) = parse_entry(text, table.address_len) else {
            malformed = true;
            continue;
        };
        if entry.state == STATE_LISTEN && entry.port == port_hex {
            if found.len() >= MAX_PORT_LISTENERS {
                return Err(OwnerError::TooLong);
            }
            found.push((table.accepted.contains(&entry.address), entry.uid));
        }
    }
    if malformed {
        return Err(OwnerError::Malformed);
    }
    Ok(())
}

/// The check over `tcp` and the `tcp6` table that `open_tcp6` opens (`None`: an empty table).
/// `tcp` is read to its end first, and `tcp6` is opened only when `tcp` is within bounds and
/// well formed; ownership and the address match are decided after both tables.
fn check_streams<A: BufRead, B: BufRead>(
    tcp: A,
    open_tcp6: impl FnOnce() -> Result<Option<B>, OwnerError>,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    let port_hex = format!("{port:04X}");
    let mut found = Vec::with_capacity(MAX_PORT_LISTENERS);
    scan_table(tcp, &TABLE_V4, &port_hex, &mut found)?;
    if let Some(tcp6) = open_tcp6()? {
        scan_table(tcp6, &TABLE_V6, &port_hex, &mut found)?;
    }
    if found.iter().any(|(_, uid)| *uid != expected_uid) {
        return Err(OwnerError::NotOwned);
    }
    if !found.iter().any(|(accepted, _)| *accepted) {
        return Err(OwnerError::NoListener);
    }
    Ok(())
}

/// Pure check over the two table texts (through [`check_listeners_from`]).
///
/// # Errors
/// Every [`OwnerError`] but `Io`.
pub fn check_listeners(
    tcp: &str,
    tcp6: &str,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    check_listeners_from(tcp.as_bytes(), Some(tcp6.as_bytes()), port, expected_uid)
}

/// Streamed check over the two tables (GitHub #743 part 4, R-1): `tcp6` `None` is an empty
/// table. `TooLong` wins over `Malformed` per table, `tcp` first: a `Malformed` `tcp` returns
/// before `tcp6` is read.
///
/// # Errors
/// Every [`OwnerError`].
pub fn check_listeners_from<A: BufRead, B: BufRead>(
    tcp: A,
    tcp6: Option<B>,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    check_streams(tcp, || Ok(tcp6), port, expected_uid)
}

/// The check over the two tables as read: a missing `tcp6` (IPv6 disabled) is an empty
/// table; a missing `tcp` is an I/O error. Production streams the files instead
/// ([`check_server_owner`]); this text form keeps the rule testable without `/proc`.
#[cfg(test)]
fn check_tables(
    tcp: Option<&str>,
    tcp6: Option<&str>,
    port: u16,
    expected_uid: u32,
) -> Result<(), OwnerError> {
    let tcp = tcp.ok_or(OwnerError::Io)?;
    check_listeners_from(tcp.as_bytes(), tcp6.map(str::as_bytes), port, expected_uid)
}

/// Opens one table for streaming; `Ok(None)` when the file does not exist.
fn open_table(path: &Path) -> Result<Option<BufReader<File>>, OwnerError> {
    match File::open(path) {
        Ok(file) => Ok(Some(BufReader::with_capacity(PROC_READ_BUFFER_BYTES, file))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(OwnerError::Io),
    }
}

/// Streams `/proc/net/tcp` and `/proc/net/tcp6` (bounded) through the check of
/// [`check_listeners_from`]; a missing `tcp6` is an empty table, a missing `tcp` is `Io`.
///
/// # Errors
/// Every [`OwnerError`].
pub fn check_server_owner(port: u16, expected_uid: u32) -> Result<(), OwnerError> {
    let tcp = open_table(Path::new("/proc/net/tcp"))?.ok_or(OwnerError::Io)?;
    check_streams(
        tcp,
        || open_table(Path::new("/proc/net/tcp6")),
        port,
        expected_uid,
    )
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::print_stdout,
        reason = "Developer unit tests of auditor constraints C10 and C30 utilize direct assertions; the ignored bench prints its timing"
    )]

    use proptest::prelude::*;

    use super::{
        check_listeners, check_tables, parse_entry, OwnerError, ACCEPTED_V4, ACCEPTED_V6,
        MAX_PORT_LISTENERS, MAX_PROC_LINES, MAX_PROC_LINE_BYTES, STATE_LISTEN,
    };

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

    /// Reference copy of the whole-text algorithm of PR #815 (`listeners` before R-1), with
    /// the new line cap and no listener cap (auditor constraint C30).
    fn reference_listeners(
        table: &str,
        address_len: usize,
        accepted: &[&str],
        port_hex: &str,
    ) -> Result<Vec<(bool, u32)>, OwnerError> {
        let mut lines = 0usize;
        for line in table.lines() {
            lines += 1;
            if lines > MAX_PROC_LINES || line.len() > MAX_PROC_LINE_BYTES {
                return Err(OwnerError::TooLong);
            }
        }
        let mut out = Vec::new();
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

    fn reference_check(tcp: &str, tcp6: &str, port: u16, uid: u32) -> Result<(), OwnerError> {
        let port_hex = format!("{port:04X}");
        let mut all = reference_listeners(tcp, 8, &ACCEPTED_V4, &port_hex)?;
        all.extend(reference_listeners(tcp6, 32, &ACCEPTED_V6, &port_hex)?);
        if all.iter().any(|(_, owner)| *owner != uid) {
            return Err(OwnerError::NotOwned);
        }
        if !all.iter().any(|(ok, _)| *ok) {
            return Err(OwnerError::NoListener);
        }
        Ok(())
    }

    const HEADER: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";

    fn entry(v6: bool, sl: usize, addr: &str, port: &str, st: &str, uid: u32) -> String {
        let remote = if v6 {
            "00000000000000000000000000000000:0000"
        } else {
            "00000000:0000"
        };
        format!(
            "{sl:>4}: {addr}:{port} {remote} {st} 00000000:00000000 00:00000000 00000000 {uid:>5}        0 1 1 0000000000000000 100 0 0 10 0"
        )
    }

    fn line_strategy(v6: bool) -> impl Strategy<Value = String> {
        let addresses: Vec<&'static str> = if v6 {
            vec![
                ACCEPTED_V6[0],
                ACCEPTED_V6[1],
                ACCEPTED_V6[2],
                "000080FE00000000FF0000000200000A",
            ]
        } else {
            vec![ACCEPTED_V4[0], ACCEPTED_V4[1], "0101A8C0"]
        };
        let valid = (
            0usize..64,
            proptest::sample::select(addresses),
            proptest::sample::select(vec!["1A56", "0016"]),
            proptest::sample::select(vec!["0A", "01"]),
            proptest::sample::select(vec![0u32, 1000]),
        )
            .prop_map(move |(sl, addr, port, st, uid)| entry(v6, sl, addr, port, st, uid));
        prop_oneof![
            8 => valid,
            1 => proptest::sample::select(vec!["garbage", "   0: 0100007F:1A56", "", "   "])
                .prop_map(str::to_owned),
        ]
    }

    fn table_strategy(v6: bool) -> impl Strategy<Value = String> {
        (
            proptest::collection::vec(line_strategy(v6), 0..40),
            any::<bool>(),
        )
            .prop_map(|(lines, final_newline)| {
                let mut text = std::iter::once(HEADER.to_owned())
                    .chain(lines)
                    .collect::<Vec<_>>()
                    .join("\n");
                if final_newline {
                    text.push('\n');
                }
                text
            })
    }

    /// LISTEN entries on port 6742 of a table (the generator's matches).
    fn matches(table: &str) -> usize {
        table
            .lines()
            .filter(|l| l.contains(":1A56 ") && l.contains(" 0A "))
            .count()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Auditor constraint C30: within the listener cap the streamed check equals the
        /// whole-text algorithm of PR #815, so test 32's equivalence is not only tautological.
        #[test]
        fn test_ita48_streamed_check_equals_the_whole_text_reference(
            four in table_strategy(false),
            six in table_strategy(true),
            uid in proptest::sample::select(vec![0u32, 1000]),
        ) {
            prop_assume!(matches(&four) + matches(&six) <= MAX_PORT_LISTENERS);
            prop_assert_eq!(
                check_listeners(&four, &six, 6742, uid),
                reference_check(&four, &six, 6742, uid)
            );
        }
    }

    /// Parse-time bench of a table at the line cap (spec §4.5.1, not gating): run with
    /// `cargo test -p soos-lights --release --lib -- --ignored --nocapture bench`.
    #[test]
    #[ignore = "timing bench, recorded in the walkthrough"]
    fn bench_ita48_parse_time_at_the_line_cap() {
        let mut text = String::from(HEADER);
        for sl in 0..MAX_PROC_LINES - 1 {
            text.push('\n');
            text.push_str(&entry(
                true,
                sl,
                "000080FE00000000FF0000000200000A",
                "0016",
                "01",
                1000,
            ));
        }
        text.push('\n');
        let listen = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1A56 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 1 1 0000000000000000 100 0 0 10 0\n";
        let start = std::time::Instant::now();
        let runs = 5u32;
        for _ in 0..runs {
            assert_eq!(check_listeners(listen, &text, 6742, 0), Ok(()));
        }
        let per_check = start.elapsed() / runs;
        println!(
            "{} bytes, {} lines: {per_check:?} per check",
            text.len(),
            MAX_PROC_LINES
        );
    }
}
