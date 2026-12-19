//! SPI9 (GitHub #819 PR 3, `Docs/IPC_PROTOCOL.md` §16): the dispatcher's sonar report intake on
//! the real socket path. A report is admitted only when the sonar is on, from an unprivileged
//! peer whose `SO_PEERCRED` UID owns a local seat session, within the per-UID quota, with a
//! growing sequence; it is kept under the peer's UID and never answered. Every refusal (sonar
//! off, no session, a malformed frame, a sequence that does not grow, the quota) closes the
//! connection and records nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::session::SessionValidator;
use soos_daemon::sonar_report::{SonarBoard, SONAR_MAX_REPORTS_PER_SEC};
use soos_presence_core::sonar::SonarVerdict;
use soos_protocol::sonar::{SonarReport, SonarVerdict as WireVerdict};

fn peer_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

struct Harness {
    board: Option<SonarBoard>,
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn write_local_seat_session(dir: &Path, uid: u32) {
    std::fs::write(
        dir.join("7"),
        format!("UID={uid}\nACTIVE=1\nREMOTE=0\nSEAT=seat0\nCLASS=user\n"),
    )
    .unwrap();
}

/// A dispatcher with the sonar on (`board`) or off, over a sessions directory holding a local
/// seat session of the test UID when `with_session`.
async fn harness(sonar: bool, with_session: bool) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let sessions = dir.path().join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    if with_session {
        write_local_seat_session(&sessions, peer_uid());
    }
    let config = DispatcherConfig {
        max_concurrent_connections: 8,
        connection_timeout: Duration::from_secs(5),
        enforce_active_session: false,
        logind_sessions_dir: sessions.clone(),
    };
    let mut dispatcher = ConnectionDispatcher::new(config, Arc::new(HealthState::new()))
        .with_session_validator(SessionValidator::with_sessions_dir(sessions));
    let board = sonar.then(SonarBoard::new);
    if let Some(ref board) = board {
        dispatcher = dispatcher.with_sonar_board(board.clone());
    }
    let sock = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let dispatcher = Arc::new(dispatcher);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = Arc::clone(&dispatcher);
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });
    Harness {
        board,
        sock,
        _dir: dir,
    }
}

fn frame(seq: u32, verdict: WireVerdict) -> Vec<u8> {
    SonarReport { seq, verdict }.encode_frame().to_vec()
}

/// Whether the daemon closed the connection (EOF) within one second; it never answers a report.
async fn closed(stream: &mut UnixStream) -> bool {
    let mut byte = [0_u8; 1];
    match tokio::time::timeout(Duration::from_secs(1), stream.read(&mut byte)).await {
        Ok(Ok(0)) | Ok(Err(_)) => true,
        Ok(Ok(_)) => panic!("the daemon never answers a sonar report"),
        Err(_) => false,
    }
}

async fn latest_after(board: &SonarBoard, want: Option<SonarVerdict>) -> Option<SonarVerdict> {
    for _ in 0..50 {
        let got = board.latest(peer_uid()).map(|o| o.verdict);
        if got == want {
            return got;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    board.latest(peer_uid()).map(|o| o.verdict)
}

fn skip_as_root() -> bool {
    // A root peer is refused by design; the suite runs as an ordinary user.
    peer_uid() == 0
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_admitted_reports_are_kept_under_the_peer_uid() {
    if skip_as_root() {
        return;
    }
    let h = harness(true, true).await;
    let board = h.board.clone().unwrap();
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&frame(1, WireVerdict::Present))
        .await
        .unwrap();
    assert_eq!(
        latest_after(&board, Some(SonarVerdict::Present)).await,
        Some(SonarVerdict::Present)
    );
    stream
        .write_all(&frame(2, WireVerdict::Leaving))
        .await
        .unwrap();
    assert_eq!(
        latest_after(&board, Some(SonarVerdict::Leaving)).await,
        Some(SonarVerdict::Leaving)
    );
    stream
        .write_all(&frame(
            3,
            WireVerdict::Unknown(soos_protocol::sonar::SonarUnknownCause::RouteNotInternal),
        ))
        .await
        .unwrap();
    assert_eq!(
        latest_after(&board, Some(SonarVerdict::Unknown)).await,
        Some(SonarVerdict::Unknown)
    );
    assert!(!closed(&mut stream).await, "the connection stays open");
    assert_eq!(
        board.latest(peer_uid() + 1),
        None,
        "only the peer's own UID"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_sonar_off_refuses_and_closes() {
    let h = harness(false, true).await;
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&frame(1, WireVerdict::Present))
        .await
        .unwrap();
    assert!(closed(&mut stream).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_peer_without_a_local_seat_session_is_refused() {
    let h = harness(true, false).await;
    let board = h.board.clone().unwrap();
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&frame(1, WireVerdict::Present))
        .await
        .unwrap();
    assert!(closed(&mut stream).await);
    assert_eq!(board.latest(peer_uid()), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_malformed_frames_close_the_connection() {
    let h = harness(true, true).await;
    let board = h.board.clone().unwrap();
    let good = frame(1, WireVerdict::Present);
    let mut bad_header = good.clone();
    bad_header[4] = 0;
    let mut bad_code = good.clone();
    bad_code[7] = 1; // a cause on a definite verdict
    let mut short = good[..12].to_vec();
    short[3] = 8;
    *short.last_mut().unwrap() = 0xA4;
    for bad in [bad_header, bad_code, short] {
        let mut stream = UnixStream::connect(&h.sock).await.unwrap();
        stream.write_all(&bad).await.unwrap();
        assert!(closed(&mut stream).await, "{bad:?}");
    }
    assert_eq!(board.latest(peer_uid()), None, "nothing recorded");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_sequence_must_grow_on_a_connection() {
    if skip_as_root() {
        return;
    }
    let h = harness(true, true).await;
    let board = h.board.clone().unwrap();
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&frame(5, WireVerdict::Present))
        .await
        .unwrap();
    assert_eq!(
        latest_after(&board, Some(SonarVerdict::Present)).await,
        Some(SonarVerdict::Present)
    );
    stream
        .write_all(&frame(5, WireVerdict::Absent))
        .await
        .unwrap();
    assert!(closed(&mut stream).await, "a repeated sequence is refused");
    assert_eq!(
        board.latest(peer_uid()).map(|o| o.verdict),
        Some(SonarVerdict::Present),
        "the refused report is not kept"
    );
    // A new connection starts a new sequence (the helper restarted).
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    stream
        .write_all(&frame(0, WireVerdict::Absent))
        .await
        .unwrap();
    assert_eq!(
        latest_after(&board, Some(SonarVerdict::Absent)).await,
        Some(SonarVerdict::Absent)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_spi9_rate_limit_closes_the_connection() {
    if skip_as_root() {
        return;
    }
    let h = harness(true, true).await;
    let mut stream = UnixStream::connect(&h.sock).await.unwrap();
    let mut burst = Vec::new();
    for seq in 0..(SONAR_MAX_REPORTS_PER_SEC * 3) {
        burst.extend(frame(seq, WireVerdict::Present));
    }
    let _ = stream.write_all(&burst).await;
    assert!(closed(&mut stream).await, "the quota closes the connection");
}
