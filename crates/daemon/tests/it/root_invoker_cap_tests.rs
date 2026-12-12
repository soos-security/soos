//! Dispatcher-level contractual tests for the per-invoker root connection cap (security
//! review 2026-11-10, `PAM-01`, GitHub #558; matrix row DAL19).
//!
//! Contract (`AI/architect_spec_pam_stack_and_peer_deadline.md` §4.3, §6):
//! - A setuid-root PAM host (kernel `SO_PEERCRED` euid 0, real UID the unprivileged
//!   invoker, resolved through an injected [`PeerUidSource`]) is capped at
//!   `ROOT_CONNECTIONS_PER_INVOKER` concurrent connections per invoking account.
//! - The `(cap + 1)`-th connection of the same invoker is closed **without being read or
//!   answered**, and the daemon emits exactly one throttled `warn` whose reason is
//!   `"per-invoker root connection cap reached"`.
//! - A genuine root peer (real UID 0) and an unresolvable origin (`Unknown`, e.g. a missing
//!   `/proc/<pid>/status`) stay admitted while the invoker's cap is held, exactly as before
//!   this change.
//!
//! **Kernel constraint, honestly documented**: `SO_PEERCRED` reports the real connecting
//! process's *effective* UID and cannot be spoofed from user space — the injected
//! [`PeerUidSource`] only overrides what `/proc/<pid>/status` would have reported, never
//! `SO_PEERCRED` itself. Reaching the dispatcher's `peer.uid == 0` admission branch at all
//! therefore requires the *test process itself* to run as real root. Every test below is
//! guarded accordingly and is a no-op under an unprivileged test run (this repository's own
//! `crates/daemon/tests/it/peer_limits_tests.rs` already uses the symmetric guard
//! `if current_uid() == 0 { return; }` throughout, for the opposite reason: tests exercising
//! unprivileged-peer behaviour skip themselves when accidentally run as root). CI
//! (`runs-on: ubuntu-latest`) runs `cargo test` unprivileged, so these tests are skipped
//! there today; they are written to run and assert for real under a root-privileged `cargo
//! test` invocation.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::peer_origin::{PeerOriginError, PeerUidSource};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, StatusResponse, CURRENT_VERSION};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tracing_subscriber::fmt::MakeWriter;

/// Upper bound for "the daemon closed the connection promptly".
const CLOSE_DEADLINE: Duration = Duration::from_millis(500);

fn current_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn dispatcher_config(max_concurrent_connections: usize) -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections,
        connection_timeout: Duration::from_millis(2000),
        enforce_active_session: false,
        logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
    }
}

fn status_request(uid: u32, nonce: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Status,
        request_id: [nonce; 32],
        uid_hint: uid,
        service: "soos-admin".to_string(),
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

/// Sends one frame and reads one length-prefixed reply (prefix included).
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

async fn status_roundtrip(client: &mut UnixStream, nonce: u8) {
    let buf = exchange(client, &status_request(0, nonce)).await;
    let status: StatusResponse = decode(&buf).expect("decode status response");
    assert_eq!(status.version, CURRENT_VERSION);
}

/// Sends a frame, ignoring write failures (the daemon may already have closed the stream).
async fn send_ignoring_errors(client: &mut UnixStream, req: &Request) {
    let framed = encode(req).expect("encode request");
    let _ = client.write_all(&framed).await;
    let _ = client.flush().await;
}

/// Returns true when the daemon closed the stream (EOF or reset) within `CLOSE_DEADLINE`.
/// Panics if the daemon sent bytes instead (a refusal must never answer anything).
async fn closed_promptly(client: &mut UnixStream) -> bool {
    let mut byte = [0u8; 1];
    match tokio::time::timeout(CLOSE_DEADLINE, client.read(&mut byte)).await {
        Ok(Ok(0)) => true,
        Ok(Ok(n)) => panic!("refused connection must not receive a payload, got {n} byte(s)"),
        Ok(Err(e)) => matches!(
            e.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
        ),
        Err(_) => false,
    }
}

/// A [`PeerUidSource`] test double returning one scripted outcome per call, in order,
/// ignoring `pid` (every connection in these tests comes from the same OS process, so `pid`
/// is identical on every call; the double is sequenced by call order instead — see the
/// module doc comment). Once the script is exhausted, every further call reports
/// [`PeerOriginError::Unreadable`] (models a `/proc/<pid>/status` that stopped existing,
/// e.g. a missing entry).
#[derive(Debug)]
struct ScriptedUidSource {
    script: Mutex<std::collections::VecDeque<Result<[u32; 4], PeerOriginError>>>,
}

impl ScriptedUidSource {
    fn new(script: Vec<Result<[u32; 4], PeerOriginError>>) -> Self {
        Self {
            script: Mutex::new(script.into()),
        }
    }
}

impl PeerUidSource for ScriptedUidSource {
    fn process_uids(&self, _pid: i32) -> Result<[u32; 4], PeerOriginError> {
        self.script
            .lock()
            .expect("script mutex")
            .pop_front()
            .unwrap_or(Err(PeerOriginError::Unreadable))
    }
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn contents(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("log buffer mutex")).into_owned()
    }
}

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("log buffer mutex")
            .extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn test_dal19_setuid_cap_admits_two_refuses_third_without_read_or_answer() {
    if current_uid() != 0 {
        // See the module doc comment: a literal SO_PEERCRED euid-0 peer requires the test
        // process itself to run as root.
        return;
    }
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal19_cap.sock");
    let source = Arc::new(ScriptedUidSource::new(vec![
        Ok([1000, 0, 1000, 1000]),
        Ok([1000, 0, 1000, 1000]),
        Ok([1000, 0, 1000, 1000]),
    ]));
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(dispatcher_config(8), Arc::new(HealthState::new()))
            .with_peer_uid_source(source),
    );
    spawn_server(dispatcher.clone(), &sock_path).await;

    let mut c1 = UnixStream::connect(&sock_path).await.expect("connect c1");
    status_roundtrip(&mut c1, 1).await;
    let mut c2 = UnixStream::connect(&sock_path).await.expect("connect c2");
    status_roundtrip(&mut c2, 2).await;
    assert_eq!(
        dispatcher.available_permits(),
        6,
        "two setuid connections of the same invoker are admitted and held"
    );

    let mut c3 = UnixStream::connect(&sock_path).await.expect("connect c3");
    send_ignoring_errors(&mut c3, &status_request(0, 3)).await;
    assert!(
        closed_promptly(&mut c3).await,
        "the (cap + 1)-th connection of the same invoker is closed without being read or \
         answered"
    );
    assert_eq!(
        dispatcher.available_permits(),
        6,
        "the refused connection never took a permit"
    );

    drop((c1, c2));
}

#[tokio::test]
async fn test_dal19_root_and_unknown_still_admitted_while_the_invoker_cap_is_held() {
    if current_uid() != 0 {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal19_root_unknown.sock");
    let source = Arc::new(ScriptedUidSource::new(vec![
        Ok([1000, 0, 1000, 1000]), // c1: Setuid(1000)
        Ok([1000, 0, 1000, 1000]), // c2: Setuid(1000), fills the cap
        Ok([0, 0, 0, 0]),          // c3: genuine Root
                                   // c4's status is simulated missing (script exhausted -> Unreadable -> Unknown).
    ]));
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(dispatcher_config(8), Arc::new(HealthState::new()))
            .with_peer_uid_source(source),
    );
    spawn_server(dispatcher.clone(), &sock_path).await;

    let mut c1 = UnixStream::connect(&sock_path).await.expect("connect c1");
    status_roundtrip(&mut c1, 1).await;
    let mut c2 = UnixStream::connect(&sock_path).await.expect("connect c2");
    status_roundtrip(&mut c2, 2).await;

    let mut c3 = UnixStream::connect(&sock_path)
        .await
        .expect("connect c3 (root)");
    status_roundtrip(&mut c3, 3).await;
    assert_eq!(
        dispatcher.available_permits(),
        5,
        "a genuine root peer is admitted while the setuid invoker's cap is held"
    );

    let mut c4 = UnixStream::connect(&sock_path)
        .await
        .expect("connect c4 (missing status)");
    status_roundtrip(&mut c4, 4).await;
    assert_eq!(
        dispatcher.available_permits(),
        4,
        "an unresolvable origin (missing /proc/<pid>/status) fails open and is admitted"
    );

    drop((c1, c2, c3, c4));
}

#[tokio::test]
async fn test_dal19_refusal_logs_the_throttled_warn_reason_and_client_sees_eof() {
    if current_uid() != 0 {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal19_log.sock");
    let source = Arc::new(ScriptedUidSource::new(vec![
        Ok([1000, 0, 1000, 1000]),
        Ok([1000, 0, 1000, 1000]),
        Ok([1000, 0, 1000, 1000]),
    ]));
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(dispatcher_config(8), Arc::new(HealthState::new()))
            .with_peer_uid_source(source),
    );
    spawn_server(dispatcher.clone(), &sock_path).await;

    let mut c1 = UnixStream::connect(&sock_path).await.expect("connect c1");
    status_roundtrip(&mut c1, 1).await;
    let mut c2 = UnixStream::connect(&sock_path).await.expect("connect c2");
    status_roundtrip(&mut c2, 2).await;

    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let mut c3 = UnixStream::connect(&sock_path).await.expect("connect c3");
    send_ignoring_errors(&mut c3, &status_request(0, 3)).await;
    let mut byte = [0u8; 1];
    let eof = tokio::time::timeout(CLOSE_DEADLINE, c3.read(&mut byte))
        .await
        .expect("the daemon must close within the deadline");
    assert_eq!(eof.expect("read"), 0, "the client observes EOF on refusal");

    let logs = buffer.contents();
    assert!(
        logs.contains("per-invoker root connection cap reached"),
        "the throttled warn must carry the RootInvokerCap reason text; got: {logs}"
    );

    drop((c1, c2));
}
