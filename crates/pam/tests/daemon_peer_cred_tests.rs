//! Contract tests for GitHub #731 (follow-up of #513, review finding DIPCB-01): the PAM
//! client authenticates the daemon end of the socket with `SO_PEERCRED` before it sends a
//! request or trusts a verdict.
//!
//! The tests run unprivileged, so a listener they bind is owned by the test's effective
//! UID, never root. They inject the expected daemon UID through
//! [`PamConfig::daemon_uid`], which no PAM argument can set: a mismatching UID stands for
//! an impostor listening on `socket_path`, the test's own UID for the genuine daemon.
//! The Docker PAM matrix keeps the real default (UID 0) with a root mock daemon.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "Test harness: a setup failure must abort the test"
)]

mod common;

use std::io::Read;
use std::os::unix::net::UnixListener;
use std::thread;
use std::time::Duration;

use pam_soos::config::{
    parse_cstrs, parse_cstrs_with_warnings, ConfigWarning, PamConfig, DAEMON_UID,
};
use pam_soos::ipc::{self, IpcError};
use pam_soos::{PamResultCode, SoosPam};
use soos_protocol::types::{EventKind, ReasonClass, Verdict};

use common::{spawn_daemon, with_pam_handle, CONTRACT_UID, LOOKING_FOR_FACE};

/// Effective UID of the test process: the owner of every listener the test binds.
fn euid() -> u32 {
    // SAFETY: `geteuid()` takes no arguments and never fails.
    unsafe { libc::geteuid() }
}

/// A UID that is not the test's: the listener then stands for an impostor.
fn foreign_uid() -> u32 {
    euid().wrapping_add(1)
}

/// A listener that accepts one connection and returns every byte the client sent before
/// it closed the connection (or the read timed out).
fn spawn_recorder(listener: UnixListener) -> thread::JoinHandle<Option<Vec<u8>>> {
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().ok()?;
        stream
            .set_read_timeout(Some(Duration::from_millis(500)))
            .ok()?;
        let mut received = Vec::new();
        let mut buf = [0u8; 256];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => received.extend_from_slice(&buf[..n]),
            }
        }
        Some(received)
    })
}

fn config_for(socket: &std::path::Path, flag_dir: &std::path::Path, daemon_uid: u32) -> PamConfig {
    PamConfig {
        timeout_ms: 1000,
        socket_path: socket.to_path_buf(),
        flag_dir: flag_dir.to_path_buf(),
        uid: Some(CONTRACT_UID),
        daemon_uid,
        ..PamConfig::default()
    }
}

/// DPK1: the daemon is expected to run as root by default, and no production PAM
/// argument can change that (an argument named like the field is an unknown argument).
#[test]
fn test_dpk1_daemon_uid_defaults_to_root() {
    assert_eq!(DAEMON_UID, 0);
    assert_eq!(PamConfig::default().daemon_uid, 0);
    for arg in [
        c"expected_daemon_uid=1000",
        c"peer_uid=1000",
        c"daemonuid=1000",
    ] {
        assert_eq!(
            parse_cstrs([arg]).daemon_uid,
            0,
            "{arg:?} must never change the expected daemon UID"
        );
    }
}

/// DPK1 (production builds): `daemon_uid=` is an unknown argument.
#[cfg(not(feature = "test-daemon-uid"))]
#[test]
fn test_dpk1_daemon_uid_is_not_a_production_pam_argument() {
    let (config, warnings) = parse_cstrs_with_warnings([c"daemon_uid=1000"]);
    assert_eq!(config.daemon_uid, 0);
    assert!(
        warnings
            .iter()
            .any(|w| matches!(w, ConfigWarning::UnknownArgument { .. })),
        "daemon_uid= must be reported as an unknown argument, got {warnings:?}"
    );
}

/// DPK1 (test-only feature): `daemon_uid=` sets the expected UID, an invalid value keeps
/// root.
#[cfg(feature = "test-daemon-uid")]
#[test]
fn test_dpk1_test_feature_parses_daemon_uid() {
    assert_eq!(parse_cstrs([c"daemon_uid=1000"]).daemon_uid, 1000);
    let (config, warnings) = parse_cstrs_with_warnings([c"daemon_uid=root"]);
    assert_eq!(config.daemon_uid, 0);
    assert!(warnings.contains(&ConfigWarning::InvalidValue { key: "daemon_uid" }));
}

/// DPK2: `verify_daemon_peer` accepts a server end owned by the expected UID and refuses
/// any other, naming the UID the kernel reported.
#[test]
fn test_dpk2_verify_daemon_peer_compares_the_kernel_reported_uid() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("d.sock");
    let listener = UnixListener::bind(&sock).unwrap();

    let stream = ipc::connect_with_timeout(&sock, Duration::from_millis(500)).unwrap();
    let _accepted = listener.accept().unwrap();

    assert_eq!(ipc::daemon_peer_uid(&stream).unwrap(), euid());
    ipc::verify_daemon_peer(&stream, euid()).expect("the expected owner must be accepted");

    match ipc::verify_daemon_peer(&stream, foreign_uid()) {
        Err(IpcError::UntrustedDaemon {
            peer_uid,
            expected_uid,
        }) => {
            assert_eq!(peer_uid, Some(euid()));
            assert_eq!(expected_uid, foreign_uid());
        }
        other => panic!("a foreign server end must be refused, got {other:?}"),
    }
}

/// DPK3: an impostor answering `Allow` never receives the request and never yields a
/// verdict: `authenticate` fails with `UntrustedDaemon` before writing a single byte.
#[test]
fn test_dpk3_untrusted_daemon_never_receives_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("d.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let recorder = spawn_recorder(listener);

    let config = config_for(&sock, dir.path(), foreign_uid());
    let outcome = ipc::authenticate(&config, CONTRACT_UID);
    assert!(
        matches!(outcome, Err(IpcError::UntrustedDaemon { .. })),
        "expected UntrustedDaemon, got {outcome:?}"
    );

    let received = recorder.join().unwrap().expect("the client connected");
    assert!(
        received.is_empty(),
        "no request byte may reach an untrusted daemon ({} received)",
        received.len()
    );
}

/// DPK4: through the PAM entry point, an impostor answering `Allow` yields `PAM_IGNORE`,
/// the module announces no face lookup, and the impostor sees no request.
#[test]
fn test_dpk4_impostor_allow_yields_pam_ignore_silently() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("d.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let daemon = spawn_daemon(listener, Verdict::Allow, ReasonClass::FaceMatch);

    let config = config_for(&sock, dir.path(), foreign_uid());
    let (code, messages) = with_pam_handle("soos-contract", |h| {
        SoosPam::authenticate_with_config(Some(h), &config)
    });

    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(
        !messages.iter().any(|m| m == LOOKING_FOR_FACE),
        "no face lookup may be announced for an untrusted daemon: {messages:?}"
    );
    assert!(
        daemon.join().unwrap().is_none(),
        "the impostor must never receive a decodable request"
    );
}

/// DPK5: the same daemon answering `Allow` under the expected UID still authenticates,
/// so the check does not break the genuine path.
#[test]
fn test_dpk5_expected_daemon_allow_still_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("d.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let daemon = spawn_daemon(listener, Verdict::Allow, ReasonClass::FaceMatch);

    let config = config_for(&sock, dir.path(), euid());
    let (code, _) = with_pam_handle("soos-contract", |h| {
        SoosPam::authenticate_with_config(Some(h), &config)
    });

    assert_eq!(code, PamResultCode::PAM_SUCCESS);
    assert!(daemon.join().unwrap().is_some());
}

/// DPK6: a telemetry event (failed password, UID, service) is never sent to an untrusted
/// daemon either.
#[test]
fn test_dpk6_events_are_never_sent_to_an_untrusted_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("d.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let recorder = spawn_recorder(listener);

    let config = config_for(&sock, dir.path(), foreign_uid());
    let outcome = ipc::notify_event(&config, CONTRACT_UID, EventKind::PasswordFailed);
    assert!(
        matches!(outcome, Err(IpcError::UntrustedDaemon { .. })),
        "expected UntrustedDaemon, got {outcome:?}"
    );
    let received = recorder.join().unwrap().expect("the client connected");
    assert!(
        received.is_empty(),
        "no event byte may reach an untrusted daemon"
    );
}

/// DPK7: the rejection is a security event: it has a syslog line, which names the
/// mechanism and the UIDs but carries no request data.
#[test]
fn test_dpk7_untrusted_daemon_is_logged_as_a_security_event() {
    let line = IpcError::UntrustedDaemon {
        peer_uid: Some(1000),
        expected_uid: DAEMON_UID,
    }
    .security_log_message()
    .expect("an untrusted daemon must be logged");
    assert!(line.contains("SO_PEERCRED"), "{line}");
    assert!(line.contains("uid 1000"), "{line}");
    assert!(line.contains("expected uid 0"), "{line}");

    let unreadable = IpcError::UntrustedDaemon {
        peer_uid: None,
        expected_uid: DAEMON_UID,
    }
    .security_log_message()
    .expect("unreadable credentials must be logged too");
    assert!(unreadable.contains("SO_PEERCRED"), "{unreadable}");
}
