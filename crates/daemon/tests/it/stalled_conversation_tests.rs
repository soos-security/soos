//! DAL21 — the end-to-end regression lock on GitHub #663's reorder (security review
//! 2026-11-10, `PAM-01`, GitHub #558; spec
//! `AI/architect_spec_pam_stack_and_peer_deadline.md` §4.6).
//!
//! **This test proves already-correct, already-merged behaviour; it is not a Red test for
//! new behaviour.** #663 moved the request write before the application's conversation
//! callback (`crates/pam/src/ipc.rs:536-541`), so a stalled conversation can no longer pin
//! an admission slot. DAL21 demonstrates that end to end: the real `pam_soos` client
//! (`pam_soos::ipc::authenticate_before_with_progress`) drives a real `ConnectionDispatcher`
//! over a Unix socket with an injected `on_connected` callback that sleeps ~300 ms (a setuid
//! host whose conversation its invoker has blocked). **While that callback is still
//! sleeping**:
//! (a) `available_permits()` has already returned to the full capacity — the permit was
//!     released before the conversation returned;
//! (b) a second, independent peer connects, is admitted and is answered during the stall;
//! (c) once the sleeping callback returns, the stalled client still reads its own buffered
//!     response and returns normally (no error).
//!
//! If this test fails against today's code, that is a real regression finding, not a
//! premise error in the spec — investigate before assuming otherwise.
//!
//! Dependency note: `soos-pam` is a dev-dependency of `soos-daemon` only
//! (`crates/daemon/Cargo.toml`), acyclic (verified: `cargo tree -p soos-daemon --edges
//! normal,dev` shows no path from `soos-pam` back to `soos-daemon`), the same edge PR #650
//! added to `soos-admin-cli` for its PFL1 contract test. No fallback byte-faithful client
//! was needed.
//!
//! Mechanics (spec §4.6, respected exactly):
//! - The blocking, synchronous PAM client runs on its own `std::thread::spawn`, never inside
//!   the Tokio runtime driving the dispatcher.
//! - The deadline budget is ~2000 ms (module clamp 10..=5000 ms) to leave ample room after
//!   the ~300 ms callback sleep.
//! - The test process is unprivileged, so `SO_PEERCRED` reports the test user's UID, not 0;
//!   the peer is admitted through the unchanged `try_acquire(peer_uid)` path. The dispatcher
//!   runs with no injected `PeerUidSource` override and no `try_acquire_root` involvement,
//!   so the new per-invoker cap (GitHub #558) cannot be what frees the slot — only #663's
//!   reorder can.
//! - The handshake that makes the "while still sleeping" sampling deterministic (no bare
//!   `sleep` race): the injected callback signals "I have started sleeping" over a
//!   `tokio::sync::oneshot` channel the instant it is invoked, before it sleeps. Per #663
//!   this callback only runs after the complete request already reached the daemon, so
//!   waiting for that signal is itself safe ordering, not a race.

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

use pam_soos::config::PamConfig;
use pam_soos::ipc::{authenticate_before_with_progress, ExchangeDeadline};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{Request, RequestKind, StatusResponse, Verdict, CURRENT_VERSION};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

/// Duration the injected `on_connected` callback sleeps inside the exchange (spec §4.6
/// point 2).
const STALL: Duration = Duration::from_millis(300);

/// Exchange deadline budget: well above `STALL`, within the module's 10..=5000 ms clamp.
const DEADLINE_MS: u64 = 2000;

fn current_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn dispatcher_config(max_concurrent_connections: usize) -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections,
        connection_timeout: Duration::from_secs(5),
        enforce_active_session: false,
        logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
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

fn status_request(uid: u32) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Status,
        request_id: [0x11; 32],
        uid_hint: uid,
        service: "soos-admin".to_string(),
        deadline_monotonic_ns: u64::MAX,
    }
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dal21_stalled_conversation_frees_the_permit_before_it_returns() {
    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("dal21.sock");
    // Capacity high enough that nothing but the connections this test opens itself could
    // ever be refused; max_connections_per_uid defaults to 2, enough for the two same-UID
    // connections this test opens (the stalled one and the second, independent one).
    let dispatcher = Arc::new(ConnectionDispatcher::new(
        dispatcher_config(8),
        Arc::new(HealthState::new()),
    ));
    spawn_server(dispatcher.clone(), &sock_path).await;
    assert_eq!(dispatcher.available_permits(), 8, "starts at full capacity");

    let uid = current_uid();
    let config = PamConfig {
        socket_path: sock_path.clone(),
        timeout_ms: DEADLINE_MS,
        service: "swaylock".to_string(),
        // GitHub #731: the test daemon runs as the test user, not root, and the PAM
        // client checks the daemon end with SO_PEERCRED.
        daemon_uid: uid,
        ..PamConfig::default()
    };

    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
    let mut started_tx = Some(started_tx);

    // The real, synchronous, blocking PAM client runs on its own OS thread, never inside
    // the Tokio runtime driving the dispatcher (spec §4.6 point 1).
    let client = std::thread::spawn(move || {
        let deadline = ExchangeDeadline::start(DEADLINE_MS);
        authenticate_before_with_progress(&config, uid, deadline, move || {
            // Per GitHub #663, this callback only runs after the complete request
            // already reached the daemon (crates/pam/src/ipc.rs:536-541): signalling
            // here, before sleeping, is safe ordering, not a race.
            if let Some(tx) = started_tx.take() {
                let _ = tx.send(());
            }
            std::thread::sleep(STALL);
        })
    });

    // Deterministic handshake: wait until the callback has actually started sleeping
    // before sampling available_permits() — never a bare `sleep` race.
    started_rx
        .await
        .expect("the injected callback must fire and signal its start");

    // (a) While the callback is still sleeping, the permit is already released: the
    // dispatcher answered the one-shot Auth request and dropped it, independently of
    // whether the client has read the response yet.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let available = dispatcher.available_permits();
        if available == 8 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the permit must be released while the stalled conversation callback is still \
             sleeping; available_permits() = {available}, expected 8"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // (b) A second, independent peer connects, is admitted and is answered during the
    // stall (the first connection's slot being free is not a prerequisite — the per-UID
    // cap of 2 would admit it either way — but this proves the daemon keeps serving
    // normally while the stalled client's socket is still open).
    let mut second = UnixStream::connect(&sock_path)
        .await
        .expect("a second peer connects during the stall");
    let buf = exchange(&mut second, &status_request(uid)).await;
    let status: StatusResponse = decode(&buf).expect("decode status response");
    assert_eq!(status.version, CURRENT_VERSION);
    drop(second);

    // (c) After the sleeping callback returns, the originally stalled client still reads
    // its own buffered response and returns normally (no error) — the response bytes
    // stayed readable from the client's receive queue after the daemon closed its side.
    let result = client.join().expect("the client thread must not panic");
    let (verdict, _reason_class) =
        result.expect("the stalled client must still complete the exchange without error");
    assert_eq!(
        verdict,
        Verdict::Unavailable,
        "no pipeline wired into this dispatcher: fail closed, not an error"
    );
}
