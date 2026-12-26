//! Contractual tests for `IpcCameraManager` authorization handling (GitHub #143, CAM-01).
//!
//! Contract:
//! - Every preview request carries a fresh random nonce and the caller's real UID as `uid_hint`.
//! - A daemon denial (`Response` with `ProtocolError`) is surfaced as `IpcPreviewError::Unauthorized`
//!   and stops the polling worker (no reconnect storm against the privileged daemon).
//! - A rate-limit reply is surfaced as `IpcPreviewError::RateLimited` and polling continues.
//! - `probe_preview` performs a single authorization round-trip before the GUI commits to IPC.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::{stamps, wait_until, SETTLE_TIMEOUT};

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_camera_v4l::{CameraManager, CameraStatus};
use soos_gui::{IpcCameraManager, IpcPreviewError};
use soos_protocol::codec::{decode, encode, encode_preview};
use soos_protocol::types::{
    PreviewResponse, ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION,
};

fn temp_socket(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("soos_gui_{tag}_{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn read_request(stream: &mut UnixStream) -> Option<Request> {
    let mut len_bytes = [0u8; 4];
    stream.read_exact(&mut len_bytes).ok()?;
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + len];
    buf[..4].copy_from_slice(&len_bytes);
    stream.read_exact(&mut buf[4..]).ok()?;
    decode::<Request>(&buf).ok()
}

fn denial(request_id: [u8; 32], reason: ReasonClass) -> Vec<u8> {
    let (issued, expires) = stamps::fresh_stamps();
    let resp = Response {
        version: CURRENT_VERSION,
        request_id,
        verdict: Verdict::ProtocolError,
        reason_class: reason,
        issued_monotonic_ns: issued,
        expires_monotonic_ns: expires,
    };
    encode(&resp).unwrap()
}

fn frame(seq: u64) -> Vec<u8> {
    let resp = PreviewResponse {
        version: CURRENT_VERSION,
        sequence: seq,
        width: 32,
        height: 16,
        format: 0,
        timestamp_monotonic_ns: 1000 + seq,
        data: vec![90u8; 32 * 16 * 3],
    };
    encode_preview(&resp).unwrap()
}

#[test]
fn test_ipc_camera_manager_stops_on_unauthorized_response() {
    let sock_path = temp_socket("unauthorized");
    let listener = UnixListener::bind(&sock_path).unwrap();
    listener
        .set_nonblocking(false)
        .expect("blocking listener for first accept");

    let expected_uid = nix::unistd::getuid().as_raw();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let req = read_request(&mut stream).expect("First preview request");
        assert_eq!(req.kind, RequestKind::PreviewFrame);
        assert_eq!(req.uid_hint, expected_uid, "uid_hint must be the real UID");
        assert_ne!(
            req.request_id, [0x5A; 32],
            "Nonce must not be the historical constant"
        );
        stream
            .write_all(&denial(req.request_id, ReasonClass::UidMismatch))
            .unwrap();
        stream.flush().unwrap();

        // The client must stop: no further request on this stream (clean EOF)...
        let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
        let mut one = [0u8; 1];
        let n = stream.read(&mut one).unwrap_or(0);
        assert_eq!(n, 0, "Unauthorized client must not send further requests");

        // ...and no reconnection attempt either.
        listener.set_nonblocking(true).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            listener.accept().is_err(),
            "Unauthorized client must not reconnect"
        );
    });

    let manager = IpcCameraManager::spawn(&sock_path);
    let start = Instant::now();
    while manager.last_error().is_none() && start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(manager.last_error(), Some(IpcPreviewError::Unauthorized));
    assert!(!manager.is_ready());
    assert!(manager.latest_frame().is_none());

    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn test_ipc_camera_manager_keeps_polling_after_rate_limit() {
    let sock_path = temp_socket("ratelimit");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let first = read_request(&mut stream).expect("First request");
        stream
            .write_all(&denial(first.request_id, ReasonClass::RateLimited))
            .unwrap();
        stream.flush().unwrap();

        let second = read_request(&mut stream).expect("Client must retry after rate limit");
        assert_ne!(
            first.request_id, second.request_id,
            "Each request must carry a fresh nonce"
        );
        stream.write_all(&frame(1)).unwrap();
        stream.flush().unwrap();
        // Keep the stream open until the client observed the frame.
        std::thread::sleep(Duration::from_millis(300));
    });

    let manager = IpcCameraManager::spawn(&sock_path);
    let start = Instant::now();
    while !manager.is_ready() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        manager.is_ready(),
        "Manager must recover after a rate-limit reply"
    );
    let f = manager.latest_frame().expect("Frame must exist");
    assert_eq!(f.width, 32);
    assert_eq!(f.height, 16);
    assert_eq!(
        manager.last_error(),
        None,
        "A served frame must clear the last error"
    );

    drop(manager);
    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn test_probe_preview_reports_unauthorized() {
    let sock_path = temp_socket("probe_denied");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let req = read_request(&mut stream).expect("Probe request");
        stream
            .write_all(&denial(req.request_id, ReasonClass::UidMismatch))
            .unwrap();
        stream.flush().unwrap();
    });

    let result = IpcCameraManager::probe_preview(&sock_path);
    assert_eq!(result, Err(IpcPreviewError::Unauthorized));

    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn test_probe_preview_accepts_authorized_reply() {
    let sock_path = temp_socket("probe_ok");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_request(&mut stream).expect("Probe request");
        // A daemon without a warm camera answers with an empty preview (format 255).
        let empty = PreviewResponse {
            version: CURRENT_VERSION,
            sequence: 0,
            width: 0,
            height: 0,
            format: 255,
            timestamp_monotonic_ns: 0,
            data: Vec::new(),
        };
        stream.write_all(&encode_preview(&empty).unwrap()).unwrap();
        stream.flush().unwrap();
    });

    assert_eq!(IpcCameraManager::probe_preview(&sock_path), Ok(()));

    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn test_probe_preview_reports_io_error_when_socket_absent() {
    let sock_path = temp_socket("probe_absent");
    assert_eq!(
        IpcCameraManager::probe_preview(&sock_path),
        Err(IpcPreviewError::Io)
    );
}

#[test]
fn test_ipc_preview_error_display_is_english_and_specific() {
    assert!(IpcPreviewError::Unauthorized
        .to_string()
        .contains("not authorized"));
    assert!(IpcPreviewError::RateLimited.to_string().contains("rate"));
}

/// DUI111: a page without the camera asks the service for nothing, so its camera goes to sleep and no
/// picture of a face is kept. The first question after that brings it back.
#[test]
fn test_dui111_no_page_with_a_picture_means_no_request_to_the_service() {
    let sock_path = temp_socket("rest");
    let listener = UnixListener::bind(&sock_path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let requests = Arc::new(AtomicU64::new(0));
    let serving = Arc::new(AtomicBool::new(true));
    let (counted, go_on) = (Arc::clone(&requests), Arc::clone(&serving));
    let server = std::thread::spawn(move || {
        while go_on.load(Ordering::SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            while read_request(&mut stream).is_some() {
                let number = counted.fetch_add(1, Ordering::SeqCst) + 1;
                if stream.write_all(&frame(number)).is_err() {
                    break;
                }
            }
        }
    });

    let manager = IpcCameraManager::spawn(&sock_path);
    let seen = |manager: &IpcCameraManager| {
        manager.notify_activity();
        manager.is_ready() && manager.latest_frame().is_some()
    };
    assert!(wait_until(SETTLE_TIMEOUT, || seen(&manager)));

    // Nobody looks any more.
    assert!(wait_until(SETTLE_TIMEOUT, || !manager.is_ready()));
    std::thread::sleep(Duration::from_millis(100));
    let asked = requests.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(requests.load(Ordering::SeqCst), asked);
    assert!(manager.latest_frame().is_none());
    assert_eq!(
        manager.status(),
        CameraStatus::Starting,
        "it is not a failure"
    );
    assert_eq!(manager.last_error(), None);

    assert!(wait_until(SETTLE_TIMEOUT, || seen(&manager)));
    assert!(requests.load(Ordering::SeqCst) > asked);

    drop(manager);
    serving.store(false, Ordering::SeqCst);
    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}

/// DUI117: the service ends every connection after 30 s. The next one takes over at once: the
/// picture stays, no failure is said, and nothing covers the page. A service that does not answer
/// again is a failure as soon as the new connection fails.
#[test]
fn test_dui117_the_end_of_a_connection_is_not_a_failure_of_the_camera() {
    let sock_path = temp_socket("renew");
    let listener = UnixListener::bind(&sock_path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let connections = Arc::new(AtomicU64::new(0));
    let serving = Arc::new(AtomicBool::new(true));
    let (counted, go_on) = (Arc::clone(&connections), Arc::clone(&serving));
    let server = std::thread::spawn(move || {
        while go_on.load(Ordering::SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            counted.fetch_add(1, Ordering::SeqCst);
            stream.set_nonblocking(false).unwrap();
            // Three pictures, then the connection is over.
            for number in 1..=3 {
                if read_request(&mut stream).is_none() || stream.write_all(&frame(number)).is_err()
                {
                    break;
                }
            }
        }
    });

    let manager = IpcCameraManager::spawn(&sock_path);
    assert!(wait_until(SETTLE_TIMEOUT, || {
        manager.notify_activity();
        manager.is_ready()
    }));
    let start = connections.load(Ordering::SeqCst);
    let renewed = Instant::now();
    while connections.load(Ordering::SeqCst) < start + 6 {
        manager.notify_activity();
        assert!(manager.is_ready());
        assert!(manager.latest_frame().is_some());
        assert_eq!(manager.last_error(), None);
        assert_eq!(manager.status(), CameraStatus::Ready);
        assert!(renewed.elapsed() < SETTLE_TIMEOUT, "it is never renewed");
        std::thread::sleep(Duration::from_millis(1));
    }

    serving.store(false, Ordering::SeqCst);
    server.join().unwrap();
    assert!(wait_until(SETTLE_TIMEOUT, || {
        manager.notify_activity();
        manager.last_error() == Some(IpcPreviewError::Io) && !manager.is_ready()
    }));
    drop(manager);
    let _ = std::fs::remove_file(&sock_path);
}

/// Serves three pictures on the first connection, then gives every stream to `then`.
fn after_three_pictures(
    tag: &str,
    then: fn(UnixStream) -> Option<UnixStream>,
) -> (PathBuf, Arc<AtomicU64>) {
    let sock_path = temp_socket(tag);
    let listener = UnixListener::bind(&sock_path).unwrap();
    let connections = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&connections);
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                for number in 1..=3 {
                    let _ = read_request(&mut stream);
                    let _ = stream.write_all(&frame(number));
                }
            }
            kept.extend(then(stream));
        }
    });
    (sock_path, connections)
}

/// DUI117: a service that takes the connection and hangs up without an answer is a failure at once.
/// The picture does not stay, and the app does not connect again without a pause.
#[test]
fn test_dui117_a_service_that_only_hangs_up_is_a_failure() {
    let (sock_path, connections) = after_three_pictures("hang-up", |_| None);
    let manager = IpcCameraManager::spawn(&sock_path);
    assert!(wait_until(Duration::from_secs(1), || {
        manager.notify_activity();
        manager.last_error() == Some(IpcPreviewError::Io) && !manager.is_ready()
    }));
    let before = connections.load(Ordering::SeqCst);
    let start = Instant::now();
    for _ in 0..50 {
        manager.notify_activity();
        assert!(!manager.is_ready());
        std::thread::sleep(Duration::from_millis(10));
    }
    // One try every 100 ms, and one that was already on its way.
    let most = u64::try_from(start.elapsed().as_millis() / 100).unwrap() + 2;
    assert!(connections.load(Ordering::SeqCst) - before <= most);
    drop(manager);
    let _ = std::fs::remove_file(&sock_path);
}

/// DUI117: a service that answers no more, without hanging up, is a failure after the time given to
/// one answer (2.5 s), not after the time of two.
#[test]
fn test_dui117_a_service_that_hangs_is_a_failure_after_one_answer() {
    let (sock_path, _) = after_three_pictures("silent", Some);
    let manager = IpcCameraManager::spawn(&sock_path);
    assert!(wait_until(Duration::from_secs(4), || {
        manager.notify_activity();
        manager.last_error() == Some(IpcPreviewError::Io) && !manager.is_ready()
    }));
    drop(manager);
    let _ = std::fs::remove_file(&sock_path);
}
