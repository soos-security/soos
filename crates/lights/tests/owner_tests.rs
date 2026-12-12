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

use std::net::TcpListener;

use soos_lights::sdk::owner::{
    check_listeners, check_server_owner, OwnerError, DEFAULT_SERVER_UID, MAX_PROC_LINES,
    MAX_PROC_LINE_BYTES,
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
    assert_eq!(MAX_PROC_LINES, 4096);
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

/// ITA37 (test 5): over-long input is refused: a line above 512 bytes, or more than 4096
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
