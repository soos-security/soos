//! Contract of the listener-owner check of `soos-lights` (GitHub #743 part 3, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3.3 "Server owner check", Revision 9; test
//! contract §3.11 test 5; matrix ITA37): over synthetic `/proc/net/tcp` and `tcp6` texts,
//! every LISTEN (`0A`) entry on the port, in both files, must belong to the expected uid,
//! and at least one must be on an accepted local address, in the exact hex the kernel prints.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::cell::Cell;
use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;

use proptest::prelude::*;
use soos_lights::sdk::owner::{
    check_listeners, check_listeners_from, check_server_owner, OwnerError, DEFAULT_SERVER_UID,
    MAX_PORT_LISTENERS, MAX_PROC_LINES, MAX_PROC_LINE_BYTES,
};

const TCP_HEADER: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";
const TCP6_HEADER: &str = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";

const V4_LOOPBACK: &str = "0100007F";
const V4_ANY: &str = "00000000";
const V6_LOOPBACK: &str = "00000000000000000000000001000000";
const V6_ANY: &str = "00000000000000000000000000000000";
const V6_MAPPED_LOOPBACK: &str = "0000000000000000FFFF00000100007F";
const V6_MAPPED_ANY: &str = "0000000000000000FFFF000000000000";
const PORT: u16 = 6742;
const PORT_HEX: &str = "1A56";

fn v4_line(sl: usize, addr: &str, port_hex: &str, st: &str, uid: u32) -> String {
    format!(
        "{sl:>4}: {addr}:{port_hex} 00000000:0000 {st} 00000000:00000000 00:00000000 00000000 {uid:>5}        0 {inode} 1 0000000000000000 100 0 0 10 0",
        inode = 40_000 + sl
    )
}

fn v6_line(sl: usize, addr: &str, port_hex: &str, st: &str, uid: u32) -> String {
    format!(
        "{sl:>4}: {addr}:{port_hex} 00000000000000000000000000000000:0000 {st} 00000000:00000000 00:00000000 00000000 {uid:>5}        0 {inode} 1 0000000000000000 100 0 0 10 0",
        inode = 50_000 + sl
    )
}

fn tcp(lines: &[String]) -> String {
    let mut out = vec![TCP_HEADER.to_owned()];
    out.extend(lines.iter().cloned());
    out.join("\n") + "\n"
}

fn tcp6(lines: &[String]) -> String {
    let mut out = vec![TCP6_HEADER.to_owned()];
    out.extend(lines.iter().cloned());
    out.join("\n") + "\n"
}

fn listen4(addr: &str, uid: u32) -> String {
    v4_line(0, addr, PORT_HEX, "0A", uid)
}

fn listen6(addr: &str, uid: u32) -> String {
    v6_line(0, addr, PORT_HEX, "0A", uid)
}

/// ITA37 (test 5): bounds and the default expected uid.
#[test]
fn test_ita37_owner_check_constants() {
    // GitHub #743 part 4 (spec §4.5.1 R-1, migration M3): 4096 -> 65,536.
    assert_eq!(MAX_PROC_LINES, 65_536);
    assert_eq!(MAX_PROC_LINE_BYTES, 512);
    assert_eq!(DEFAULT_SERVER_UID, 0);
}

/// ITA37 (test 5): `127.0.0.1` and `0.0.0.0` (the upstream NixOS default) in `tcp`, owned by
/// root, are accepted.
#[test]
fn test_ita37_owner_check_accepts_v4_loopback_and_any() {
    for addr in [V4_LOOPBACK, V4_ANY] {
        assert_eq!(
            check_listeners(&tcp(&[listen4(addr, 0)]), &tcp6(&[]), PORT, 0),
            Ok(()),
            "{addr}"
        );
    }
}

/// ITA37 (test 5): `::1`, `::` and the two v4-mapped forms in `tcp6`, owned by root, are
/// accepted.
#[test]
fn test_ita37_owner_check_accepts_v6_forms() {
    for addr in [V6_LOOPBACK, V6_ANY, V6_MAPPED_LOOPBACK, V6_MAPPED_ANY] {
        assert_eq!(
            check_listeners(&tcp(&[]), &tcp6(&[listen6(addr, 0)]), PORT, 0),
            Ok(()),
            "{addr}"
        );
    }
}

/// ITA37 (test 5): root listeners in both files are accepted together.
#[test]
fn test_ita37_owner_check_accepts_both_files_root() {
    assert_eq!(
        check_listeners(
            &tcp(&[listen4(V4_LOOPBACK, 0)]),
            &tcp6(&[listen6(V6_LOOPBACK, 0)]),
            PORT,
            0
        ),
        Ok(())
    );
}

/// ITA37 (test 5): the expected uid is configurable (`--server-uid`) and other ports use their
/// own upper-case hex (7000 = `1B58`).
#[test]
fn test_ita37_owner_check_expected_uid_and_port() {
    let line = v4_line(0, V4_LOOPBACK, "1B58", "0A", 1000);
    assert_eq!(
        check_listeners(&tcp(std::slice::from_ref(&line)), &tcp6(&[]), 7000, 1000),
        Ok(())
    );
    assert_eq!(
        check_listeners(&tcp(&[line]), &tcp6(&[]), 7000, 0),
        Err(OwnerError::NotOwned)
    );
}

/// ITA37 (test 5): a listener owned by another uid is refused, even next to a root one, in
/// either file.
#[test]
fn test_ita37_owner_check_refuses_another_uid_in_either_file() {
    // Another uid only.
    assert_eq!(
        check_listeners(&tcp(&[listen4(V4_LOOPBACK, 1000)]), &tcp6(&[]), PORT, 0),
        Err(OwnerError::NotOwned)
    );
    // Root on 127.0.0.1 and another uid on 0.0.0.0, same file.
    assert_eq!(
        check_listeners(
            &tcp(&[
                listen4(V4_LOOPBACK, 0),
                v4_line(1, V4_ANY, PORT_HEX, "0A", 1000)
            ]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Err(OwnerError::NotOwned)
    );
    // Root in tcp, another uid on ::1 in tcp6.
    assert_eq!(
        check_listeners(
            &tcp(&[listen4(V4_LOOPBACK, 0)]),
            &tcp6(&[listen6(V6_LOOPBACK, 1000)]),
            PORT,
            0
        ),
        Err(OwnerError::NotOwned)
    );
    // Root in tcp6, another uid in tcp.
    assert_eq!(
        check_listeners(
            &tcp(&[listen4(V4_ANY, 1000)]),
            &tcp6(&[listen6(V6_ANY, 0)]),
            PORT,
            0
        ),
        Err(OwnerError::NotOwned)
    );
}

/// ITA37 (test 5): a LISTEN on another local address is ignored for the address match but
/// still counts for ownership.
#[test]
fn test_ita37_owner_check_other_address_counts_for_ownership_only() {
    let lan = "0101A8C0"; // 192.168.1.1
    assert_eq!(
        check_listeners(&tcp(&[listen4(lan, 0)]), &tcp6(&[]), PORT, 0),
        Err(OwnerError::NoListener),
        "no accepted address"
    );
    assert_eq!(
        check_listeners(
            &tcp(&[listen4(lan, 0), v4_line(1, V4_LOOPBACK, PORT_HEX, "0A", 0)]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Ok(())
    );
    assert_eq!(
        check_listeners(
            &tcp(&[
                listen4(lan, 1000),
                v4_line(1, V4_LOOPBACK, PORT_HEX, "0A", 0)
            ]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Err(OwnerError::NotOwned)
    );
}

/// ITA37 (test 5): no listener at all, or only on another port, is refused.
#[test]
fn test_ita37_owner_check_refuses_no_listener() {
    assert_eq!(
        check_listeners(&tcp(&[]), &tcp6(&[]), PORT, 0),
        Err(OwnerError::NoListener)
    );
    assert_eq!(
        check_listeners(
            &tcp(&[v4_line(0, V4_LOOPBACK, "1A57", "0A", 0)]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Err(OwnerError::NoListener)
    );
}

/// ITA37 (test 5): a non-LISTEN state only is refused; non-LISTEN entries never count, even
/// owned by another uid (accepted connections of the server).
#[test]
fn test_ita37_owner_check_non_listen_states() {
    assert_eq!(
        check_listeners(
            &tcp(&[v4_line(0, V4_LOOPBACK, PORT_HEX, "01", 0)]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Err(OwnerError::NoListener)
    );
    assert_eq!(
        check_listeners(
            &tcp(&[
                listen4(V4_LOOPBACK, 0),
                v4_line(1, V4_LOOPBACK, PORT_HEX, "01", 1000)
            ]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Ok(())
    );
}

/// ITA37 (test 5): malformed lines are refused.
#[test]
fn test_ita37_owner_check_refuses_malformed_lines() {
    let ok = listen4(V4_LOOPBACK, 0);
    for bad in [
        "garbage".to_owned(),
        "   0: 0100007F:1A56".to_owned(),
        ok.replace("     0        0", "   abc        0"),
        ok.replace("0100007F:1A56", "0100007F1A56"),
        ok.replace("0100007F:1A56", "ZZ00007F:1A56"),
    ] {
        assert_eq!(
            check_listeners(&tcp(&[ok.clone(), bad.clone()]), &tcp6(&[]), PORT, 0),
            Err(OwnerError::Malformed),
            "{bad}"
        );
    }
}

/// ITA37 (test 5): over-long input is refused: a line above 512 bytes, or more than 65,536
/// lines, in either file.
#[test]
fn test_ita37_owner_check_refuses_over_long_input() {
    let ok = listen4(V4_LOOPBACK, 0);
    let long_line = format!("{ok}{}", " ".repeat(MAX_PROC_LINE_BYTES));
    assert_eq!(
        check_listeners(&tcp(&[ok.clone(), long_line]), &tcp6(&[]), PORT, 0),
        Err(OwnerError::TooLong)
    );
    let many: Vec<String> = (0..MAX_PROC_LINES)
        .map(|i| v4_line(i, "0200007F", "0016", "0A", 0))
        .collect();
    assert_eq!(
        check_listeners(&tcp(&[ok]), &tcp6(&many), PORT, 0),
        Err(OwnerError::TooLong)
    );
}

/// ITA37 (test 5): the real tables: a loopback listener of the test uid passes for that uid
/// and is refused for another.
#[test]
fn test_ita37_owner_check_real_proc_tables() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let uid = common::uid();
    assert_eq!(check_server_owner(port, uid), Ok(()));
    assert_eq!(
        check_server_owner(port, uid.wrapping_add(1)),
        Err(OwnerError::NotOwned)
    );
    drop(l);
    assert_eq!(check_server_owner(port, uid), Err(OwnerError::NoListener));
}

// ---------------------------------------------------------------------------------------------
// GitHub #743 part 4, R-1 (spec §4.5.1, §4.6 test 32, Revision 11 F2 and round-2 N2; matrix
// ITA48): 65,536 lines per table (header included), streamed, `TooLong` before `Malformed`
// per table (`tcp` first), at most 64 listeners on the port across both tables.
// ---------------------------------------------------------------------------------------------

/// The line cap of spec §4.5.1, as a literal (the vectors below do not follow the constant).
const LINES_CAP: usize = 65_536;

/// `count` valid v6 entries on another address and port (never a match).
fn v6_filler(count: usize) -> Vec<String> {
    (0..count)
        .map(|i| v6_line(i, "000080FE00000000FF0000000200000A", "0016", "01", 1000))
        .collect()
}

/// ITA48 (Part 4 test 32): the listener cap.
#[test]
fn test_ita48_owner_check_listener_cap_constant() {
    assert_eq!(MAX_PORT_LISTENERS, 64);
}

/// ITA48 (Part 4 test 32): a `tcp6` table of exactly 65,536 lines (header + 65,535 entries) is
/// accepted; one more entry is `TooLong`.
#[test]
fn test_ita48_owner_check_line_cap_counts_the_header() {
    let ok4 = tcp(&[listen4(V4_LOOPBACK, 0)]);
    let at_cap = tcp6(&v6_filler(LINES_CAP - 1));
    assert_eq!(at_cap.lines().count(), LINES_CAP);
    assert_eq!(check_listeners(&ok4, &at_cap, PORT, 0), Ok(()));
    let over = tcp6(&v6_filler(LINES_CAP));
    assert_eq!(over.lines().count(), LINES_CAP + 1);
    assert_eq!(
        check_listeners(&ok4, &over, PORT, 0),
        Err(OwnerError::TooLong)
    );
    // The same bounds in `tcp`.
    let filler4: Vec<String> = (0..LINES_CAP - 2)
        .map(|i| v4_line(i, "0200007F", "0016", "01", 1000))
        .collect();
    let mut lines4 = vec![listen4(V4_LOOPBACK, 0)];
    lines4.extend(filler4);
    assert_eq!(tcp(&lines4).lines().count(), LINES_CAP);
    assert_eq!(check_listeners(&tcp(&lines4), &tcp6(&[]), PORT, 0), Ok(()));
    lines4.push(v4_line(1, "0200007F", "0016", "01", 1000));
    assert_eq!(
        check_listeners(&tcp(&lines4), &tcp6(&[]), PORT, 0),
        Err(OwnerError::TooLong)
    );
}

/// ITA48 (Part 4 test 32, F2): a malformed **first** entry followed by entries up to 65,537
/// lines is `TooLong` (the reader keeps counting after a parse error); the same entry in a
/// short table is `Malformed`.
#[test]
fn test_ita48_owner_check_too_long_wins_over_malformed() {
    let ok4 = tcp(&[listen4(V4_LOOPBACK, 0)]);
    let mut entries = vec!["garbage".to_owned()];
    entries.extend(v6_filler(LINES_CAP - 1));
    let long = tcp6(&entries);
    assert_eq!(long.lines().count(), LINES_CAP + 1);
    assert_eq!(
        check_listeners(&ok4, &long, PORT, 0),
        Err(OwnerError::TooLong)
    );
    let short = tcp6(&["garbage".to_owned(), listen6(V6_LOOPBACK, 0)]);
    assert_eq!(
        check_listeners(&ok4, &short, PORT, 0),
        Err(OwnerError::Malformed)
    );
    // An over-long line after a malformed one is `TooLong` too.
    let ok = listen4(V4_LOOPBACK, 0);
    let long_line = format!("{ok}{}", " ".repeat(MAX_PROC_LINE_BYTES));
    assert_eq!(
        check_listeners(
            &tcp(&["garbage".to_owned(), long_line]),
            &tcp6(&[]),
            PORT,
            0
        ),
        Err(OwnerError::TooLong)
    );
}

/// A `tcp6` reader that records whether it was ever read.
struct Spy<'a> {
    inner: &'a [u8],
    touched: &'a Cell<bool>,
}

impl Read for Spy<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.touched.set(true);
        self.inner.read(buf)
    }
}

/// ITA48 (Part 4 test 32, round-2 N2): precedence is per table, `tcp` first: a `Malformed`
/// `tcp` returns before `tcp6` is read, even when `tcp6` is over-long.
#[test]
fn test_ita48_owner_check_precedence_is_per_table_tcp_first() {
    let bad4 = tcp(&[listen4(V4_LOOPBACK, 0), "garbage".to_owned()]);
    let long6 = tcp6(&v6_filler(LINES_CAP));
    assert_eq!(
        check_listeners(&bad4, &long6, PORT, 0),
        Err(OwnerError::Malformed)
    );
    let touched = Cell::new(false);
    let spy = BufReader::new(Spy {
        inner: long6.as_bytes(),
        touched: &touched,
    });
    assert_eq!(
        check_listeners_from(bad4.as_bytes(), Some(spy), PORT, 0),
        Err(OwnerError::Malformed)
    );
    assert!(!touched.get(), "tcp6 is not read after a malformed tcp");
    // An over-long `tcp` is `TooLong` whatever `tcp6` holds.
    let filler4: Vec<String> = (0..LINES_CAP)
        .map(|i| v4_line(i, "0200007F", "0016", "01", 1000))
        .collect();
    assert_eq!(
        check_listeners(&tcp(&filler4), &tcp6(&["garbage".to_owned()]), PORT, 0),
        Err(OwnerError::TooLong)
    );
}

/// ITA48 (Part 4 test 32): 64 LISTEN entries on the port across both tables (32 + 32, all of
/// the expected uid) are accepted; 65 are `TooLong`.
#[test]
fn test_ita48_owner_check_listener_cap_spans_both_tables() {
    let four = |n: usize| -> Vec<String> {
        (0..n)
            .map(|i| v4_line(i, V4_LOOPBACK, PORT_HEX, "0A", 0))
            .collect()
    };
    let six = |n: usize| -> Vec<String> {
        (0..n)
            .map(|i| v6_line(i, V6_LOOPBACK, PORT_HEX, "0A", 0))
            .collect()
    };
    assert_eq!(
        check_listeners(&tcp(&four(32)), &tcp6(&six(32)), PORT, 0),
        Ok(())
    );
    assert_eq!(
        check_listeners(&tcp(&four(33)), &tcp6(&six(32)), PORT, 0),
        Err(OwnerError::TooLong)
    );
    assert_eq!(
        check_listeners(&tcp(&four(32)), &tcp6(&six(33)), PORT, 0),
        Err(OwnerError::TooLong)
    );
    assert_eq!(
        check_listeners(&tcp(&four(64)), &tcp6(&[]), PORT, 0),
        Ok(())
    );
    assert_eq!(
        check_listeners(&tcp(&[]), &tcp6(&six(65)), PORT, 0),
        Err(OwnerError::TooLong)
    );
    // Entries on other ports or in other states never count toward the cap.
    let mut many: Vec<String> = four(64);
    many.extend((0..100).map(|i| v4_line(64 + i, V4_LOOPBACK, "0016", "0A", 0)));
    many.extend((0..100).map(|i| v4_line(164 + i, V4_LOOPBACK, PORT_HEX, "01", 1000)));
    assert_eq!(check_listeners(&tcp(&many), &tcp6(&[]), PORT, 0), Ok(()));
}

/// ITA48 (Part 4 test 32): a 512-byte line is accepted, a 513-byte line is `TooLong`.
#[test]
fn test_ita48_owner_check_line_length_edge() {
    let ok = listen4(V4_LOOPBACK, 0);
    let at = format!("{ok}{}", " ".repeat(MAX_PROC_LINE_BYTES - ok.len()));
    assert_eq!(at.len(), 512);
    assert_eq!(check_listeners(&tcp(&[at]), &tcp6(&[]), PORT, 0), Ok(()));
    let over = format!("{ok}{}", " ".repeat(MAX_PROC_LINE_BYTES + 1 - ok.len()));
    assert_eq!(over.len(), 513);
    assert_eq!(
        check_listeners(&tcp(std::slice::from_ref(&over)), &tcp6(&[]), PORT, 0),
        Err(OwnerError::TooLong)
    );
    assert_eq!(
        check_listeners(&tcp(&[ok]), &tcp6(&[over]), PORT, 0),
        Err(OwnerError::TooLong)
    );
}

/// ITA48 (Part 4 test 32): a table without a final newline is parsed (its last entry counts).
#[test]
fn test_ita48_owner_check_table_without_final_newline() {
    let four = tcp(&[listen4(V4_LOOPBACK, 0)]);
    let four = four.strip_suffix('\n').unwrap();
    assert_eq!(check_listeners(four, "", PORT, 0), Ok(()));
    assert_eq!(
        check_listeners(four, "", PORT, 1000),
        Err(OwnerError::NotOwned)
    );
    let six = tcp6(&[listen6(V6_LOOPBACK, 1000)]);
    let six = six.strip_suffix('\n').unwrap();
    assert_eq!(
        check_listeners(&tcp(&[listen4(V4_LOOPBACK, 0)]), six, PORT, 0),
        Err(OwnerError::NotOwned),
        "the last tcp6 entry without a newline still counts"
    );
}

/// A reader that yields one byte per `read`.
struct OneByte<'a>(&'a [u8]);

impl Read for OneByte<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match (self.0.split_first(), buf.first_mut()) {
            (Some((first, rest)), Some(slot)) => {
                *slot = *first;
                self.0 = rest;
                Ok(1)
            }
            _ => Ok(0),
        }
    }
}

fn one_byte(text: &str) -> impl BufRead + '_ {
    BufReader::with_capacity(1, OneByte(text.as_bytes()))
}

/// ITA48 (Part 4 test 32): `check_listeners_from` with a missing `tcp6` (`None`) is the check
/// with an empty `tcp6`; over byte readers it matches `check_listeners`.
#[test]
fn test_ita48_owner_check_from_readers_matches_the_text_check() {
    let ok4 = tcp(&[listen4(V4_LOOPBACK, 0)]);
    assert_eq!(
        check_listeners_from(one_byte(&ok4), None::<&[u8]>, PORT, 0),
        Ok(())
    );
    assert_eq!(
        check_listeners_from(ok4.as_bytes(), None::<&[u8]>, PORT, 1000),
        Err(OwnerError::NotOwned)
    );
    assert_eq!(
        check_listeners_from(
            ok4.as_bytes(),
            Some(one_byte(&tcp6(&[listen6(V6_ANY, 1000)]))),
            PORT,
            0
        ),
        Err(OwnerError::NotOwned)
    );
    // Non-UTF-8 bytes in an entry are malformed.
    let mut bad = tcp(&[listen4(V4_LOOPBACK, 0)]).into_bytes();
    bad.extend_from_slice(b"   1: \xff\xfe\n");
    assert_eq!(
        check_listeners_from(&bad[..], None::<&[u8]>, PORT, 0),
        Err(OwnerError::Malformed)
    );
}

/// One generated line of a table: a valid entry or a malformed one.
fn line_strategy(v6: bool) -> impl Strategy<Value = String> {
    let addresses: Vec<&'static str> = if v6 {
        vec![
            V6_LOOPBACK,
            V6_ANY,
            V6_MAPPED_LOOPBACK,
            "000080FE00000000FF0000000200000A",
        ]
    } else {
        vec![V4_LOOPBACK, V4_ANY, "0101A8C0"]
    };
    let entry = (
        0usize..64,
        proptest::sample::select(addresses),
        proptest::sample::select(vec![PORT_HEX, "0016"]),
        proptest::sample::select(vec!["0A", "01"]),
        proptest::sample::select(vec![0u32, 1000]),
    )
        .prop_map(move |(sl, addr, port, st, uid)| {
            if v6 {
                v6_line(sl, addr, port, st, uid)
            } else {
                v4_line(sl, addr, port, st, uid)
            }
        });
    prop_oneof![
        8 => entry,
        1 => proptest::sample::select(vec!["garbage", "   0: 0100007F:1A56", "", "   "])
            .prop_map(str::to_owned),
    ]
}

fn table_strategy(v6: bool) -> impl Strategy<Value = String> {
    (
        proptest::collection::vec(line_strategy(v6), 0..40),
        any::<bool>(),
    )
        .prop_map(move |(lines, final_newline)| {
            let text = if v6 { tcp6(&lines) } else { tcp(&lines) };
            if final_newline {
                text
            } else {
                text.trim_end_matches('\n').to_owned()
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// ITA48 (Part 4 test 32): over generated tables, `check_listeners_from` through readers
    /// that yield one byte per `read` gives the same result as `check_listeners`.
    #[test]
    fn test_ita48_owner_check_streamed_equals_text(
        four in table_strategy(false),
        six in table_strategy(true),
        uid in proptest::sample::select(vec![0u32, 1000]),
    ) {
        let expected = check_listeners(&four, &six, PORT, uid);
        prop_assert_eq!(
            check_listeners_from(one_byte(&four), Some(one_byte(&six)), PORT, uid),
            expected
        );
        prop_assert_eq!(
            check_listeners_from(four.as_bytes(), Some(six.as_bytes()), PORT, uid),
            expected
        );
    }
}
