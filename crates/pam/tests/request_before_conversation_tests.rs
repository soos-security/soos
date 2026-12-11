//! Contractual test: the PAM client writes its whole `Auth` request before it calls the
//! application conversation (security review 2026-11-10, PAM-01, GitHub #558; matrix row DAL6).
//!
//! A setuid host whose conversation writes to a terminal the invoker controls can block inside
//! the "[soos] Looking for face..." message. The daemon must already hold the complete request
//! by then, so a blocked conversation can no longer keep an admitted, empty root connection
//! open. The callback still runs only after a successful connect, inside the same deadline.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

use std::io::Read;
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use pam_soos::ipc::{authenticate_before_with_progress, ExchangeDeadline};
use soos_protocol::codec::decode;
use soos_protocol::types::{Request, RequestKind};
use tempfile::tempdir;

#[test]
fn test_dal6_request_reaches_the_daemon_before_the_conversation_callback() {
    let tmp = tempdir().expect("tempdir");
    let sock_path = tmp.path().join("order.sock");
    let listener = UnixListener::bind(&sock_path).expect("bind");
    let received = Arc::new(AtomicBool::new(false));

    let server = {
        let received = Arc::clone(&received);
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .expect("timeout");
            let mut len_buf = [0u8; 4];
            stream.read_exact(&mut len_buf).expect("length prefix");
            let size = u32::from_be_bytes(len_buf) as usize;
            let mut full = vec![0u8; size + 4];
            full[..4].copy_from_slice(&len_buf);
            stream.read_exact(&mut full[4..]).expect("body");
            let request: Request = decode(&full).expect("request");
            assert_eq!(request.kind, RequestKind::Auth);
            received.store(true, Ordering::SeqCst);
            // Close without answering: the client then fails with an I/O error, which is fine.
        })
    };

    let config = pam_soos::config::PamConfig {
        socket_path: sock_path,
        timeout_ms: 2000,
        daemon_uid: fixture_daemon_uid(),
        ..Default::default()
    };
    let mut seen_before_callback_returned = false;
    let mut callback_ran = false;
    let _ = authenticate_before_with_progress(
        &config,
        1000,
        ExchangeDeadline::start(config.timeout_ms),
        || {
            callback_ran = true;
            // A slow conversation: wait up to 1 s for the daemon to hold the whole request.
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(1) {
                if received.load(Ordering::SeqCst) {
                    seen_before_callback_returned = true;
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        },
    );
    server.join().expect("server thread");
    assert!(callback_ran, "the callback runs after a successful connect");
    assert!(
        seen_before_callback_returned,
        "the complete request must reach the daemon before the conversation returns"
    );
}

#[test]
fn test_dal6_callback_is_not_called_when_the_daemon_is_absent() {
    let tmp = tempdir().expect("tempdir");
    let config = pam_soos::config::PamConfig {
        socket_path: tmp.path().join("absent.sock"),
        daemon_uid: fixture_daemon_uid(),
        ..Default::default()
    };
    let mut called = false;
    let result = authenticate_before_with_progress(
        &config,
        1000,
        ExchangeDeadline::start(config.timeout_ms),
        || called = true,
    );
    assert!(result.is_err());
    assert!(!called, "no announcement without a daemon (GitHub #221)");
}

/// Expected daemon UID for the mock daemons of this file: they run as the test user, not
/// root (setup for GitHub #731, `SO_PEERCRED` check of the daemon end).
fn fixture_daemon_uid() -> u32 {
    // SAFETY: `geteuid()` takes no arguments and never fails.
    unsafe { libc::geteuid() }
}
