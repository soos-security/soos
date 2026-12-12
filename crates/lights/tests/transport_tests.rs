//! Contract of the loopback-only blocking transport of `soos-lights` (GitHub #743 part 3,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3.3 "Transport"; test contract
//! §3.11 test 4; matrix ITA37): the loopback address builder, connect and reply deadlines
//! (the absolute 2 s deadline covers every read, trickled bytes and skipped packets), at most
//! 16 unsolicited packets, a `data_size` above 1 MiB refused before reading, and the
//! negotiation (`min(server, 4)`, refused below 3).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::thread;
use std::time::{Duration, Instant};

use common::blob;
use common::fake_server::{Behaviour, FakeServer, ID_NAME, ID_PROTOCOL};
use common::fixtures;
use soos_lights::sdk::codec::{CodecError, MAX_PACKET_BYTES};
use soos_lights::sdk::transport::{
    loopback_addr, Connection, Endpoint, SdkError, CONNECT_TIMEOUT_MS, DEFAULT_PORT, IO_TIMEOUT_MS,
    MAX_SKIPPED_PACKETS, REPLY_TIMEOUT_MS,
};

fn behaviour(f: impl FnOnce(&mut Behaviour)) -> Behaviour {
    let mut b = Behaviour::default();
    f(&mut b);
    b
}

/// ITA37 (test 4): the transport constants of §3.3.
#[test]
fn test_ita37_transport_constants() {
    assert_eq!(DEFAULT_PORT, 6742);
    assert_eq!(CONNECT_TIMEOUT_MS, 500);
    assert_eq!(IO_TIMEOUT_MS, 1000);
    assert_eq!(REPLY_TIMEOUT_MS, 2000);
    assert_eq!(MAX_SKIPPED_PACKETS, 16);
}

/// ITA37 (test 4): the address builder gives loopback for both families and every port.
#[test]
fn test_ita37_loopback_address_builder_both_families() {
    assert_eq!(
        loopback_addr(6742, false),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 6742)
    );
    assert_eq!(
        loopback_addr(6742, true),
        SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 6742)
    );
    for port in [1u16, 80, 6742, 65_535] {
        for ipv6 in [false, true] {
            let a = loopback_addr(port, ipv6);
            assert!(a.ip().is_loopback(), "{a}");
            assert_eq!(a.port(), port);
            assert_eq!(a.is_ipv6(), ipv6);
            assert_eq!(Endpoint { port, ipv6 }.socket_addr(), a);
        }
    }
}

/// ITA37 (test 4): a closed port fails within the 500 ms connect budget.
#[test]
fn test_ita37_connect_to_closed_port_fails_fast() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let started = Instant::now();
    let r = Connection::connect(&Endpoint { port, ipv6: false });
    assert_eq!(r.err(), Some(SdkError::Connect));
    assert!(started.elapsed() <= Duration::from_millis(600));
}

/// ITA37 (test 4): the negotiation sends the client maximum 4 then the client name, and
/// takes `min(server, 4)`.
#[test]
fn test_ita37_negotiate_sends_version_then_name() {
    let server = FakeServer::start(vec![fixtures::g502()]);
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    assert_eq!(c.negotiate(), Ok(4));
    assert!(server.wait_until(Duration::from_secs(2), |s| s.packets.len() >= 2));
    let p = server.packets();
    assert_eq!(p[0].id, ID_PROTOCOL);
    assert_eq!(p[0].data, 4u32.to_le_bytes());
    assert_eq!(p[1].id, ID_NAME);
    assert_eq!(p[1].data, b"soos-lights\0");
}

/// ITA37 (test 4): server versions 4 and 3 are used as is; 2 is refused.
#[test]
fn test_ita37_negotiate_versions() {
    for (server_v, expected) in [
        (4, Ok(4)),
        (3, Ok(3)),
        (2, Err(SdkError::UnsupportedProtocol)),
        (0, Err(SdkError::UnsupportedProtocol)),
    ] {
        let server = FakeServer::with(
            vec![fixtures::g502()],
            behaviour(|b| b.server_protocol = server_v),
        );
        let mut c = Connection::connect(&server.endpoint()).unwrap();
        assert_eq!(c.negotiate(), expected, "server {server_v}");
    }
}

/// ITA37 (test 4): the controller count and the controller data go through the codec.
#[test]
fn test_ita37_count_and_controller_through_codec() {
    let server = FakeServer::start(vec![fixtures::legion(4), fixtures::g502()]);
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    let v = c.negotiate().unwrap();
    assert_eq!(c.controller_count(), Ok(2));
    assert_eq!(c.controller(0, v).unwrap(), fixtures::legion(4));
    assert_eq!(c.controller(1, v).unwrap(), fixtures::g502());
}

/// ITA37 (test 4): more than `MAX_CONTROLLERS` devices are refused.
#[test]
fn test_ita37_controller_count_above_bound_refused() {
    let server = FakeServer::with(
        vec![fixtures::g502()],
        behaviour(|b| b.count_override = Some(33)),
    );
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    c.negotiate().unwrap();
    assert_eq!(
        c.controller_count(),
        Err(SdkError::Codec(CodecError::Bound))
    );
}

/// ITA37 (test 4): a garbled controller reply is a typed codec error.
#[test]
fn test_ita37_garbled_controller_is_codec_error() {
    let server = FakeServer::with(
        vec![fixtures::g502()],
        behaviour(|b| {
            b.garble_controller.insert(0);
        }),
    );
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    let v = c.negotiate().unwrap();
    assert!(matches!(c.controller(0, v), Err(SdkError::Codec(_))));
}

/// ITA37 (test 4): a silent server gives a reply timeout at the 2 s deadline.
#[test]
fn test_ita37_silent_server_times_out_at_two_seconds() {
    let server = FakeServer::with(vec![fixtures::g502()], behaviour(|b| b.silent = true));
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    let started = Instant::now();
    assert_eq!(c.negotiate(), Err(SdkError::Timeout));
    let ms = started.elapsed().as_millis();
    assert!((1900..=2600).contains(&ms), "timed out after {ms} ms");
}

/// ITA37 (test 4): a server that trickles one byte every 900 ms (below the 1 s per-read
/// timeout) still fails at the absolute 2 s deadline.
#[test]
fn test_ita37_trickling_server_fails_at_absolute_deadline() {
    let server = FakeServer::with(
        vec![fixtures::g502()],
        behaviour(|b| b.trickle_ms = Some(900)),
    );
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    let started = Instant::now();
    assert_eq!(c.negotiate(), Err(SdkError::Timeout));
    let ms = started.elapsed().as_millis();
    assert!((1900..=2600).contains(&ms), "timed out after {ms} ms");
}

/// ITA37 (test 4): 16 unsolicited packets are skipped; the 17th fails the wait.
#[test]
fn test_ita37_unsolicited_packets_bounded() {
    let server = FakeServer::with(
        vec![fixtures::g502()],
        behaviour(|b| b.unsolicited_before_reply = 16),
    );
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    assert_eq!(c.negotiate(), Ok(4));

    let server = FakeServer::with(
        vec![fixtures::g502()],
        behaviour(|b| b.unsolicited_before_reply = 17),
    );
    let mut c = Connection::connect(&server.endpoint()).unwrap();
    assert_eq!(c.negotiate(), Err(SdkError::TooManyUnsolicited));
}

/// ITA36/ITA37 (test 3): a reply header declaring more than 1 MiB is refused before any
/// body read: at once, not at the reply deadline.
#[test]
fn test_ita37_oversized_reply_refused_before_reading() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 20];
        s.read_exact(&mut req).unwrap();
        s.write_all(&blob::header(0, 40, MAX_PACKET_BYTES + 1))
            .unwrap();
        thread::sleep(Duration::from_millis(2500));
    });
    let mut c = Connection::connect(&Endpoint { port, ipv6: false }).unwrap();
    let started = Instant::now();
    assert_eq!(c.negotiate(), Err(SdkError::Codec(CodecError::TooLarge)));
    assert!(started.elapsed() < Duration::from_millis(500));
    server.join().unwrap();
}

/// ITA37 (test 4): a reply whose header lacks the magic is a codec error.
#[test]
fn test_ita37_reply_without_magic_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 20];
        s.read_exact(&mut req).unwrap();
        let mut bad = blob::packet(0, 40, &5u32.to_le_bytes());
        bad[0] = b'X';
        s.write_all(&bad).unwrap();
        thread::sleep(Duration::from_millis(500));
    });
    let mut c = Connection::connect(&Endpoint { port, ipv6: false }).unwrap();
    assert_eq!(c.negotiate(), Err(SdkError::Codec(CodecError::BadMagic)));
    server.join().unwrap();
}

/// ITA37 (test 4): a server that closes the connection is `Closed`, quickly.
#[test]
fn test_ita37_closed_connection_is_closed_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 20];
        s.read_exact(&mut req).unwrap();
        drop(s);
    });
    let mut c = Connection::connect(&Endpoint { port, ipv6: false }).unwrap();
    let started = Instant::now();
    assert_eq!(c.negotiate(), Err(SdkError::Closed));
    assert!(started.elapsed() < Duration::from_millis(1000));
    server.join().unwrap();
}
