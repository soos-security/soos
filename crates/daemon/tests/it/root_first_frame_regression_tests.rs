//! Regression tests proving GitHub #663 (the root first-frame deadline and one-shot permit
//! release) is unaffected by the new per-invoker root cap of GitHub #558 `PAM-01` (matrix row
//! DAL20).
//!
//! Contract (`AI/architect_spec_pam_stack_and_peer_deadline.md` §4.2, §4.7, DAL20):
//! - A setuid-origin connection that sends nothing is closed within the 200 ms
//!   `ROOT_FIRST_REQUEST_TIMEOUT_MS` window, and its permit is released.
//! - A setuid-origin `Auth` sent immediately is answered normally and its permit is released
//!   right after the response (`one_shot`).
//!
//! The pure accessor check (`first_request_timeout(0, AdmissionClass::Regular)` is still
//! `Some(200 ms)` for a setuid-origin permit) needs no socket and lives alongside DAL18 in
//! `crates/daemon/tests/it/peer_limits_tests.rs::root_invoker_cap::
//! test_dal20_setuid_origin_permit_keeps_the_root_first_frame_window`.
//!
//! **Kernel constraint** (see `crates/daemon/tests/it/root_invoker_cap_tests.rs` module doc
//! comment for the full explanation): both tests below require the test process itself to
//! run as real root, because `SO_PEERCRED` cannot be spoofed. They are a no-op under the
//! unprivileged `cargo test` CI runs this repository uses today.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::limits::ROOT_FIRST_REQUEST_TIMEOUT_MS;
use soos_daemon::peer_origin::{PeerOriginError, PeerUidSource};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

fn current_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn dispatcher_config(max_concurrent_connections: usize) -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections,
        connection_timeout: Duration::from_millis(5000),
        enforce_active_session: false,
        logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
    }
}

fn auth_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [0x5A; 32],
        uid_hint: uid,
        service: "swaylock".to_string(),
        deadline_monotonic_ns: u64::MAX,
    }
}

async fn spawn_server(dispatcher: Arc<ConnectionDispatcher>, sock_path: &std::path::Path) {
    let listener = UnixListener::bind(sock_path).expect("bind");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let d = dispatcher.clone();
            tokio::spawn(async move {
                d.serve_connection(stream).await;
            });
        }
    });
}

async fn exchange(client: &mut UnixStream, req: &Request) -> Vec<u8> {
    let framed = encode(req).expect("encode request");
    client.write_all(&framed).await.expect("write request");
    client.flush().await.expect("flush request");
    let mut len_bytes = [0u8; 4];
    client.read_exact(&mut len_bytes).await.expect("read len");
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buf = vec![0u8; 4 + len];
    buf[..4].copy_from_slice(&len_bytes);
    client.read_exact(&mut buf[4..]).await.expect("read body");
    buf
}

/// Always reports real UID 1000 / effective 0 (a setuid origin), ignoring `pid`.
#[derive(Debug)]
struct ConstantSetuidSource;

impl PeerUidSource for ConstantSetuidSource {
    fn process_uids(&self, _pid: i32) -> Result<[u32; 4], PeerOriginError> {
        Ok([1000, 0, 1000, 1000])
    }
}

#[tokio::test]
async fn test_dal20_setuid_empty_connection_closed_within_the_200ms_window_permit_released() {
    if current_uid() != 0 {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal20_idle.sock");
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(dispatcher_config(8), Arc::new(HealthState::new()))
            .with_peer_uid_source(Arc::new(ConstantSetuidSource)),
    );
    spawn_server(dispatcher.clone(), &sock_path).await;

    let started = Instant::now();
    let mut idle = UnixStream::connect(&sock_path).await.expect("connect idle");
    let mut byte = [0u8; 1];
    let eof = tokio::time::timeout(Duration::from_secs(2), idle.read(&mut byte))
        .await
        .expect("the daemon must close the idle setuid connection");
    assert_eq!(eof.expect("read"), 0, "closed, not answered");
    let elapsed = started.elapsed();
    let margin = Duration::from_millis(300);
    assert!(
        elapsed < Duration::from_millis(ROOT_FIRST_REQUEST_TIMEOUT_MS) + margin,
        "an idle setuid-origin connection must be closed within the {} ms root first-frame \
         window (plus scheduling margin); took {elapsed:?}",
        ROOT_FIRST_REQUEST_TIMEOUT_MS
    );

    let deadline = Instant::now() + Duration::from_secs(2);
    while dispatcher.available_permits() != 8 {
        assert!(
            Instant::now() < deadline,
            "the permit must be released after the idle setuid connection is closed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn test_dal20_setuid_auth_answered_normally_permit_released_right_after() {
    if current_uid() != 0 {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal20_auth.sock");
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(dispatcher_config(8), Arc::new(HealthState::new()))
            .with_peer_uid_source(Arc::new(ConstantSetuidSource)),
    );
    spawn_server(dispatcher.clone(), &sock_path).await;

    let mut auth = UnixStream::connect(&sock_path).await.expect("connect auth");
    let buf = exchange(&mut auth, &auth_request(0)).await;
    let resp: Response = decode(&buf).expect("daemon answered with a standard Response");
    assert_eq!(resp.request_id, [0x5A; 32], "the request id is echoed");
    assert_eq!(
        resp.verdict,
        Verdict::Unavailable,
        "no pipeline: fail closed"
    );

    let mut byte = [0u8; 1];
    let eof = tokio::time::timeout(Duration::from_millis(500), auth.read(&mut byte))
        .await
        .expect("the one-shot connection must close right after the Auth response");
    assert_eq!(eof.expect("read"), 0);

    let deadline = Instant::now() + Duration::from_secs(2);
    while dispatcher.available_permits() != 8 {
        assert!(
            Instant::now() < deadline,
            "the permit must be released right after the Auth response"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
