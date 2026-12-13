//! K3 SASL (spec §5.2 "SASL", §5.9 K3; matrix ITA56): `OK <guid>` accepted; `REJECTED`,
//! `ERROR`, a 513-byte line and a line without `\r\n` are `Auth`; a silent server is
//! `Timeout` within `CONNECT_TIMEOUT_MS` + 100 ms; the uid is sent as the hex of its ASCII
//! decimal form; the client never sends `NEGOTIATE_UNIX_FD`.

use std::time::{Duration, Instant};

use soos_kbd_backlight::{KbdError, UPowerKbd, CONNECT_TIMEOUT_MS};

use crate::rawbus::{answer_int, RawBus, Sasl};

fn connect(bus: &RawBus, uid: u32) -> Result<UPowerKbd, KbdError> {
    UPowerKbd::connect(&bus.socket, uid, Duration::from_secs(5))
}

/// ITA56 (K3): `OK <guid>` is accepted; the client sends NUL, `AUTH EXTERNAL 31303030`
/// (uid 1000), then `BEGIN`, and never `NEGOTIATE_UNIX_FD`.
#[test]
fn test_ita56_k3_ok_accepted_with_uid_hex_and_no_unix_fd() {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), Sasl::Ok, answer_int(1));
    let client = connect(&bus, 1000);
    assert!(client.is_ok(), "{client:?}");
    let sasl = bus.sasl(0);
    assert_eq!(
        sasl,
        b"\0AUTH EXTERNAL 31303030\r\nBEGIN\r\n".to_vec(),
        "{}",
        String::from_utf8_lossy(&sasl)
    );
    let text = String::from_utf8_lossy(&sasl);
    assert!(!text.contains("NEGOTIATE_UNIX_FD"));
    let calls = bus.calls();
    assert_eq!(calls.len(), 1, "Hello only");
    assert_eq!(calls[0].member, "Hello");
}

/// ITA56 (K3): uid 0 is `30`.
#[test]
fn test_ita56_k3_uid_zero_is_hex_30() {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), Sasl::Ok, answer_int(1));
    assert!(connect(&bus, 0).is_ok());
    assert!(bus.sasl(0).starts_with(b"\0AUTH EXTERNAL 30\r\n"));
}

fn assert_auth(sasl: Sasl) {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), sasl, answer_int(1));
    let started = Instant::now();
    let got = connect(&bus, 1000);
    assert_eq!(got.err(), Some(KbdError::Auth), "{sasl:?}");
    assert!(
        started.elapsed() < Duration::from_millis(CONNECT_TIMEOUT_MS + 100),
        "{sasl:?}: decided on the line"
    );
    assert!(
        bus.calls().is_empty(),
        "{sasl:?}: no message after a refused handshake"
    );
    assert!(
        !String::from_utf8_lossy(&bus.sasl(0)).contains("BEGIN"),
        "{sasl:?}: no BEGIN after a refused handshake"
    );
}

/// ITA56 (K3): `REJECTED` is `Auth`.
#[test]
fn test_ita56_k3_rejected_is_auth() {
    assert_auth(Sasl::Rejected);
}

/// ITA56 (K3): `ERROR` is `Auth`.
#[test]
fn test_ita56_k3_error_is_auth() {
    assert_auth(Sasl::Error);
}

/// ITA56 (K3): a 513-byte line (over `MAX_SASL_LINE_BYTES`) is `Auth`.
#[test]
fn test_ita56_k3_long_line_is_auth() {
    assert_auth(Sasl::LongLine);
}

/// ITA56 (K3): a line ending without `\r\n` is `Auth`.
#[test]
fn test_ita56_k3_line_without_crlf_is_auth() {
    assert_auth(Sasl::NoCrlfThenClose);
}

/// ITA56 (K3): a server that never answers the `AUTH` line is `Timeout` within
/// `CONNECT_TIMEOUT_MS` + 100 ms, even with a larger budget.
#[test]
fn test_ita56_k3_silent_server_times_out() {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), Sasl::Silent, answer_int(1));
    let started = Instant::now();
    let got = connect(&bus, 1000);
    let elapsed = started.elapsed();
    assert_eq!(got.err(), Some(KbdError::Timeout));
    assert!(
        elapsed < Duration::from_millis(CONNECT_TIMEOUT_MS + 100),
        "{elapsed:?}"
    );
}

/// ITA56 (K3, §5.2 "Deadlines"): the connect budget below `CONNECT_TIMEOUT_MS` bounds the
/// handshake (`min(CONNECT_TIMEOUT_MS, budget)`).
#[test]
fn test_ita56_k3_budget_bounds_the_handshake() {
    let dir = tempfile::tempdir().unwrap();
    let bus = RawBus::start(dir.path(), Sasl::Silent, answer_int(1));
    let started = Instant::now();
    let got = UPowerKbd::connect(&bus.socket, 1000, Duration::from_millis(150));
    let elapsed = started.elapsed();
    assert_eq!(got.err(), Some(KbdError::Timeout));
    assert!(elapsed < Duration::from_millis(250), "{elapsed:?}");
}
