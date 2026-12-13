//! K4 transport (spec §5.0, §5.2 "Connect", "Reader", "Matching", "Deadlines", §5.8 K4 and
//! K11, §5.9 K4; matrix ITA56): missing socket; a filled listen backlog bounded by
//! `SO_SNDTIMEO`; silent and trickled replies bounded by the absolute call deadline; a
//! write bounded by its deadline; unsolicited messages (any local uid may send us signals)
//! discarded by streaming without allocation, bounded by the deadline and
//! `MAX_SKIPPED_BYTES`; a matched reply over 64 KiB; stray replies skipped; the connection
//! unusable after a failure; header-size arithmetic near `u32::MAX`; hostile headers of
//! unsolicited messages never parsed (revision 3, F12).

use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::socket::{
    bind, connect, listen, socket, AddressFamily, Backlog, SockFlag, SockType, UnixAddr,
};

use soos_kbd_backlight::wire::{read_reply, write_all_until, Body, Expect};
use soos_kbd_backlight::{
    BacklightPath, KbdBus, KbdError, UPowerKbd, CALL_TIMEOUT_MS, CONNECT_TIMEOUT_MS,
    MAX_MESSAGE_BYTES, MAX_SKIPPED_BYTES,
};

use crate::dbus::{
    self, body_i32, error_reply, method_return, reply_i32, signal, signal_of_size, Counting, Field,
    Msg,
};
use crate::rawbus::{hello_reply, Act, RawBus, Sasl};

const SERIAL: u32 = 7;
const BACKLIGHT: &str = "/org/freedesktop/UPower/KbdBacklight/kbd_backlight";

fn backlight() -> BacklightPath {
    BacklightPath::parse(BACKLIGHT).unwrap()
}

fn within(started: Instant, ms: u64) {
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(ms),
        "took {elapsed:?}, bound {ms} ms"
    );
}

/// A raw bus whose `Hello` is answered and whose other calls run `rest`.
fn bus_with(
    dir: &std::path::Path,
    rest: impl Fn(&dbus::Sent) -> Vec<Act> + Send + Sync + 'static,
) -> RawBus {
    RawBus::start(dir, Sasl::Ok, move |c: &dbus::Sent| {
        if c.member == "Hello" {
            vec![Act::Send(hello_reply(c.serial))]
        } else {
            rest(c)
        }
    })
}

fn connect_to(bus: &RawBus) -> UPowerKbd {
    UPowerKbd::connect(&bus.socket, 1000, Duration::from_millis(CONNECT_TIMEOUT_MS)).unwrap()
}

// -------------------------------------------------------------------------------------------
// Connect
// -------------------------------------------------------------------------------------------

/// ITA56 (K4): a missing socket is `BusUnavailable` within 100 ms.
#[test]
fn test_ita56_k4_missing_socket_is_bus_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let got = UPowerKbd::connect(&dir.path().join("absent"), 1000, Duration::from_secs(5));
    assert_eq!(got.err(), Some(KbdError::BusUnavailable));
    within(started, 100);
}

/// ITA56 (K4): a socket file with no listener (`ECONNREFUSED`) is `BusUnavailable`.
#[test]
fn test_ita56_k4_refused_socket_is_bus_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bus");
    drop(UnixListener::bind(&path).unwrap());
    let started = Instant::now();
    let got = UPowerKbd::connect(&path, 1000, Duration::from_secs(5));
    assert_eq!(got.err(), Some(KbdError::BusUnavailable));
    within(started, 100);
}

/// ITA56 (K4, F4): a listener with backlog 0 that never accepts, its backlog filled by
/// earlier clients: `connect` returns `Timeout` within `CONNECT_TIMEOUT_MS` + 100 ms
/// (`SO_SNDTIMEO` set before `connect`).
#[test]
fn test_ita56_k4_full_backlog_connect_times_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bus");
    let addr = UnixAddr::new(&path).unwrap();
    let listener = socket(
        AddressFamily::Unix,
        SockType::Stream,
        SockFlag::SOCK_CLOEXEC,
        None,
    )
    .unwrap();
    bind(listener.as_raw_fd(), &addr).unwrap();
    listen(&listener, Backlog::new(0).unwrap()).unwrap();
    let mut fillers = Vec::new();
    let mut full = false;
    for _ in 0..64 {
        let c = socket(
            AddressFamily::Unix,
            SockType::Stream,
            SockFlag::SOCK_NONBLOCK | SockFlag::SOCK_CLOEXEC,
            None,
        )
        .unwrap();
        match connect(c.as_raw_fd(), &addr) {
            Ok(()) => fillers.push(c),
            Err(Errno::EAGAIN) => {
                full = true;
                break;
            }
            Err(e) => panic!("filler connect: {e}"),
        }
    }
    assert!(full, "the backlog is full");
    let started = Instant::now();
    let got = UPowerKbd::connect(&path, 1000, Duration::from_secs(5));
    assert_eq!(got.err(), Some(KbdError::Timeout));
    within(started, CONNECT_TIMEOUT_MS + 100);
    drop(fillers);
    drop(listener);
}

// -------------------------------------------------------------------------------------------
// Call deadlines
// -------------------------------------------------------------------------------------------

/// ITA56 (K4): a silent reply is `Timeout` within `CALL_TIMEOUT_MS` + 100 ms; after a
/// `Timeout` every call is `Closed` (and nothing more is sent).
#[test]
fn test_ita56_k4_silent_reply_times_out_then_closed() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |_| Vec::new());
    let mut c = connect_to(&bus);
    let p = backlight();
    let started = Instant::now();
    assert_eq!(c.brightness(&p), Err(KbdError::Timeout));
    within(started, CALL_TIMEOUT_MS + 100);
    let sent = bus.calls().len();
    let started = Instant::now();
    assert_eq!(c.brightness(&p), Err(KbdError::Closed));
    assert_eq!(c.max_brightness(&p), Err(KbdError::Closed));
    assert_eq!(c.set_brightness(&p, 1), Err(KbdError::Closed));
    assert_eq!(c.backlights(), Err(KbdError::Closed));
    within(started, 50);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        bus.calls().len(),
        sent,
        "nothing sent on an unusable connection"
    );
}

/// ITA56 (K4): one byte every 300 ms still fails at the absolute deadline (the deadline is
/// not reset per byte).
#[test]
fn test_ita56_k4_trickled_reply_fails_at_the_absolute_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        vec![Act::Trickle(reply_i32(false, c.serial, 3), 300)]
    });
    let mut c = connect_to(&bus);
    let started = Instant::now();
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Timeout));
    within(started, CALL_TIMEOUT_MS + 100);
}

/// ITA56 (K4, F6): `set_deadline` caps a call below `CALL_TIMEOUT_MS`.
#[test]
fn test_ita56_k4_set_deadline_caps_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |_| Vec::new());
    let mut c = connect_to(&bus);
    let started = Instant::now();
    c.set_deadline(Some(started + Duration::from_millis(150)));
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Timeout));
    within(started, 250);
}

/// ITA56 (K4, §5.2 "Deadlines"): a deadline already passed is `Timeout` at once, with
/// nothing sent.
#[test]
fn test_ita56_k4_passed_deadline_is_timeout_without_sending() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        vec![Act::Send(reply_i32(false, c.serial, 3))]
    });
    let mut c = connect_to(&bus);
    let sent = bus.calls().len();
    c.set_deadline(Some(Instant::now()));
    std::thread::sleep(Duration::from_millis(5));
    let started = Instant::now();
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Timeout));
    within(started, 50);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(bus.calls().len(), sent);
}

/// ITA56 (K4, F4): a peer that stops reading (full socket buffer) makes a large write fail
/// at its deadline (the write timeout is set from the remaining time).
#[test]
fn test_ita56_k4_blocked_write_fails_at_the_deadline() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let big = vec![0x5Au8; 16 * 1024 * 1024];
    let started = Instant::now();
    let got = write_all_until(&ours, &big, started + Duration::from_millis(300));
    assert_eq!(got, Err(KbdError::Timeout));
    within(started, 400);
    drop(theirs);
}

/// ITA56 (K4): a write whose deadline has passed sends nothing.
#[test]
fn test_ita56_k4_write_after_the_deadline_sends_nothing() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let until = Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(
        write_all_until(&ours, b"abc", until),
        Err(KbdError::Timeout)
    );
    theirs.set_nonblocking(true).unwrap();
    let mut buf = [0u8; 8];
    assert!(theirs.read(&mut buf).is_err(), "nothing was written");
}

/// ITA56 (K4): a write within its deadline delivers every byte.
#[test]
fn test_ita56_k4_write_within_the_deadline_delivers() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    assert_eq!(
        write_all_until(&ours, b"hello", Instant::now() + Duration::from_millis(500)),
        Ok(())
    );
    theirs
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let mut buf = [0u8; 5];
    theirs.read_exact(&mut buf).expect("the bytes arrived");
    assert_eq!(&buf, b"hello");
}

// -------------------------------------------------------------------------------------------
// Unsolicited messages (wire level, counting reader)
// -------------------------------------------------------------------------------------------

/// 100 unsolicited signals, the 50th of them 200 KiB, then the reply.
fn flood_then_reply() -> Vec<u8> {
    let mut bytes = Vec::new();
    for k in 0..100u32 {
        if k == 50 {
            bytes.extend(signal_of_size(200 * 1024, 1000 + k));
        } else {
            bytes.extend(signal(false, 1000 + k).encode());
        }
    }
    bytes.extend(reply_i32(false, SERIAL, 5));
    bytes
}

/// ITA56 (K4, F2): 100 unsolicited signals, one of them 200 KiB, then the reply → `Ok`, and
/// the reader never asked for a buffer over `MAX_MESSAGE_BYTES` (the 200 KiB signal was
/// streamed, not allocated).
#[test]
fn test_ita56_k4_signal_flood_then_reply_is_ok_without_allocation() {
    let bytes = flood_then_reply();
    let mut r = Counting::new(&bytes);
    assert_eq!(read_reply(&mut r, SERIAL, Expect::Int), Ok(Body::Int(5)));
    assert!(
        r.max_request <= MAX_MESSAGE_BYTES,
        "largest read request {} bytes",
        r.max_request
    );
    assert_eq!(r.pos, bytes.len(), "everything up to the reply consumed");
}

/// ITA56 (K4, F2): the same flood through a real connection is `Ok` within the deadline.
#[test]
fn test_ita56_k4_signal_flood_then_reply_through_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        let mut bytes = Vec::new();
        for k in 0..100u32 {
            if k == 50 {
                bytes.extend(signal_of_size(200 * 1024, 1000 + k));
            } else {
                bytes.extend(signal(false, 1000 + k).encode());
            }
        }
        bytes.extend(reply_i32(false, c.serial, 5));
        vec![Act::Send(bytes)]
    });
    let mut c = connect_to(&bus);
    let started = Instant::now();
    assert_eq!(c.brightness(&backlight()), Ok(5));
    within(started, CALL_TIMEOUT_MS);
    assert_eq!(c.brightness(&backlight()), Ok(5), "still usable");
}

/// ITA56 (K4, F2): small signals until after the deadline → `Timeout` within
/// `CALL_TIMEOUT_MS` + 100 ms.
#[test]
fn test_ita56_k4_signals_until_the_deadline_time_out() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |_| {
        vec![Act::Flood(signal(false, 4242).encode(), 5)]
    });
    let mut c = connect_to(&bus);
    let started = Instant::now();
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Timeout));
    within(started, CALL_TIMEOUT_MS + 100);
}

/// ITA56 (K4, F2): exactly `MAX_SKIPPED_BYTES` of signals before the reply are accepted;
/// one byte more is `Protocol`.
#[test]
fn test_ita56_k4_skip_cap_is_one_mib() {
    assert_eq!(MAX_SKIPPED_BYTES, 1_048_576);
    let mut at_cap = Vec::new();
    for k in 0..16u32 {
        at_cap.extend(signal_of_size(65_536, 2000 + k));
    }
    assert_eq!(at_cap.len() as u64, MAX_SKIPPED_BYTES);
    at_cap.extend(reply_i32(false, SERIAL, 9));
    assert_eq!(
        read_reply(&mut Counting::new(&at_cap), SERIAL, Expect::Int),
        Ok(Body::Int(9)),
        "exactly 1 MiB skipped"
    );
    let mut over = Vec::new();
    for k in 0..15u32 {
        over.extend(signal_of_size(65_536, 3000 + k));
    }
    over.extend(signal_of_size(65_537, 3015));
    assert_eq!(over.len() as u64, MAX_SKIPPED_BYTES + 1);
    over.extend(reply_i32(false, SERIAL, 9));
    let mut r = Counting::new(&over);
    assert_eq!(
        read_reply(&mut r, SERIAL, Expect::Int),
        Err(KbdError::Protocol),
        "1 MiB + 1 skipped"
    );
    assert!(r.max_request <= MAX_MESSAGE_BYTES);
}

/// ITA56 (K4, F2): the skip cap through a real connection: `Protocol`, then `Closed`.
#[test]
fn test_ita56_k4_skip_cap_through_the_client_then_closed() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        let mut bytes = Vec::new();
        for k in 0..15u32 {
            bytes.extend(signal_of_size(65_536, 3000 + k));
        }
        bytes.extend(signal_of_size(65_537, 3015));
        bytes.extend(reply_i32(false, c.serial, 9));
        vec![Act::Send(bytes)]
    });
    let mut c = connect_to(&bus);
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Protocol));
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Closed));
}

/// ITA56 (K4, §5.8 K11): one unsolicited message declared larger than `MAX_SKIPPED_BYTES`
/// fails the call with `Protocol`, decided from the fixed header (before reading it).
#[test]
fn test_ita56_k4_single_oversized_unsolicited_message_is_protocol() {
    let mut bytes = signal_of_size(16, 5000);
    // Declare a 2 MiB body without sending it.
    bytes[4..8].copy_from_slice(&(2u32 * 1024 * 1024).to_le_bytes());
    let mut r = Counting::new(&bytes);
    assert_eq!(
        read_reply(&mut r, SERIAL, Expect::Int),
        Err(KbdError::Protocol)
    );
}

/// ITA56 (K4): a matched reply over 64 KiB is `Protocol`.
#[test]
fn test_ita56_k4_matched_reply_over_64_kib_is_protocol() {
    let bytes = method_return(false, 900, SERIAL, "i", {
        let mut b = body_i32(false, 1);
        b.resize(MAX_MESSAGE_BYTES, 0);
        b
    })
    .encode();
    assert!(bytes.len() > MAX_MESSAGE_BYTES);
    let mut r = Counting::new(&bytes);
    assert_eq!(
        read_reply(&mut r, SERIAL, Expect::Int),
        Err(KbdError::Protocol)
    );
    assert!(r.max_request <= MAX_MESSAGE_BYTES);
}

/// ITA56 (K4): replies and errors with another serial (stray replies) are skipped.
#[test]
fn test_ita56_k4_stray_replies_are_skipped() {
    let mut bytes = reply_i32(false, 99, 1);
    bytes.extend(error_reply(true, 901, 98, "org.freedesktop.DBus.Error.AccessDenied").encode());
    bytes.extend(reply_i32(true, SERIAL, 2));
    assert_eq!(
        read_reply(&mut Counting::new(&bytes), SERIAL, Expect::Int),
        Ok(Body::Int(2))
    );
}

/// ITA56 (K4): header-size arithmetic near `u32::MAX` (signal and reply, both endiannesses)
/// is `Protocol`, decided from the 16-byte fixed header alone, never a panic.
#[test]
fn test_ita56_k4_header_sizes_near_u32_max_are_protocol() {
    for be in [false, true] {
        for ty in [
            dbus::SIGNAL,
            dbus::METHOD_RETURN,
            dbus::ERROR,
            dbus::METHOD_CALL,
            9,
        ] {
            for (body, fields) in [
                (u32::MAX, u32::MAX),
                (u32::MAX, 0),
                (0, u32::MAX),
                (u32::MAX - 7, u32::MAX - 15),
            ] {
                let mut m = Msg::new(be, ty, 77);
                m.body_len_override = Some(body);
                m.fields_len_override = Some(fields);
                let head = m.encode();
                assert_eq!(head.len(), 16, "fixed header only");
                assert_eq!(
                    read_reply(&mut Counting::new(&head), SERIAL, Expect::Int),
                    Err(KbdError::Protocol),
                    "be={be} ty={ty} body={body} fields={fields}"
                );
            }
        }
    }
}

// -------------------------------------------------------------------------------------------
// Hostile headers of unsolicited messages (revision 3, F12)
// -------------------------------------------------------------------------------------------

/// The six hostile unsolicited messages of §5.9 K4.
fn hostile(be: bool) -> Vec<(&'static str, Vec<u8>)> {
    let path_4k = signal(be, 6001)
        .field(1, Field::Path(format!("/{}", "a".repeat(4095))))
        .encode();
    let container = signal(be, 6002)
        .field(
            20,
            Field::Raw {
                sig: "a{sv}".to_owned(),
                align: 4,
                bytes: vec![0, 0, 0, 0, 0, 0, 0, 0],
            },
        )
        .encode();
    let mut big_array = signal(be, 6003);
    for _ in 0..1040 {
        big_array = big_array.field(21, Field::U32(0));
    }
    let big_array = big_array.encode();
    let unknown_type = Msg::new(be, 9, 6004)
        .field(1, Field::Path("/x".to_owned()))
        .field(3, Field::Str("Y".to_owned()))
        .body(vec![1, 2, 3])
        .encode();
    let call_to_us = Msg::new(be, dbus::METHOD_CALL, 6005)
        .field(1, Field::Path("/org/example/Probe".to_owned()))
        .field(2, Field::Str("org.example.Probe".to_owned()))
        .field(3, Field::Str("Poke".to_owned()))
        .field(6, Field::Str(dbus::OUR_NAME.to_owned()))
        .field(7, Field::Str(":1.99".to_owned()))
        .encode();
    let mut v2 = signal(be, 6006);
    v2.version = 2;
    let v2 = v2.encode();
    vec![
        ("signal with a 4 KiB object path", path_4k),
        ("signal with an a{sv} unknown field", container),
        ("signal with an 8 KiB field array", big_array),
        ("message of unknown type 9", unknown_type),
        ("method call to our connection", call_to_us),
        ("signal with version 2", v2),
    ]
}

/// ITA56 (K4, F12): each hostile unsolicited message followed by the reply → `Ok` (the
/// message is discarded from its fixed header, never parsed), in both endiannesses.
#[test]
fn test_ita56_k4_hostile_unsolicited_headers_then_reply_are_ok() {
    for be in [false, true] {
        for (case, msg) in hostile(be) {
            let mut bytes = msg;
            bytes.extend(reply_i32(false, SERIAL, 5));
            let mut r = Counting::new(&bytes);
            assert_eq!(
                read_reply(&mut r, SERIAL, Expect::Int),
                Ok(Body::Int(5)),
                "{case} (be={be})"
            );
            assert!(r.max_request <= MAX_MESSAGE_BYTES, "{case}");
        }
    }
}

/// ITA56 (K4, F12): through a real connection, each call preceded by one hostile message
/// succeeds and the connection stays usable for the next call.
#[test]
fn test_ita56_k4_hostile_headers_keep_the_connection_usable() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        // Call serials 2..=7 get hostile message k = serial - 2; later ones none.
        let k = c.serial as usize;
        let mut acts = Vec::new();
        if let Some((_, msg)) = hostile(k.is_multiple_of(2))
            .into_iter()
            .nth(k.wrapping_sub(2))
        {
            acts.push(Act::Send(msg));
        }
        acts.push(Act::Send(reply_i32(false, c.serial, 4)));
        acts
    });
    let mut c = connect_to(&bus);
    for k in 0..6 {
        assert_eq!(c.brightness(&backlight()), Ok(4), "hostile message {k}");
    }
    assert_eq!(c.brightness(&backlight()), Ok(4), "the next call");
}

/// ITA56 (K4): a garbage stream (not a D-Bus message) where a reply is due is `Protocol`
/// and leaves the connection unusable.
#[test]
fn test_ita56_k4_garbage_is_protocol_then_closed() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |_| {
        vec![Act::Send(b"garbage!garbage!garbage!".to_vec())]
    });
    let mut c = connect_to(&bus);
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Protocol));
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Closed));
}

/// ITA56 (K4): a peer that closes before the reply is `Closed`, and the connection stays
/// unusable.
#[test]
fn test_ita56_k4_peer_close_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |_| vec![Act::Close]);
    let mut c = connect_to(&bus);
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Closed));
    assert_eq!(c.brightness(&backlight()), Err(KbdError::Closed));
}

/// ITA56 (K4): a stray reply on the wire before the right one is skipped by the client.
#[test]
fn test_ita56_k4_stray_reply_through_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let bus = bus_with(dir.path(), |c| {
        vec![
            Act::Send(reply_i32(false, c.serial.wrapping_add(100), 1)),
            Act::Send(method_return(false, 900, c.serial, "i", body_i32(false, 2)).encode()),
        ]
    });
    let mut c = connect_to(&bus);
    assert_eq!(c.brightness(&backlight()), Ok(2));
}
