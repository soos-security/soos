//! Contractual tests for the bounded connection-rejection log (security review 2026-11-10,
//! DRUN-03, GitHub #521; matrix row DAL12).
//!
//! Contract:
//! - `LogThrottle` emits at most `burst` lines per window, counts the suppressed ones and
//!   reports that count on the first line of a later window.
//! - A flood of malformed connections served through `ConnectionDispatcher::serve_connection`
//!   (the accept loop's entry point) produces a bounded number of `WARN` lines, so a `soos`
//!   member cannot push the daemon over journald's per-service rate limit.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::log_throttle::{
    LogPermit, LogThrottle, REJECTION_LOG_BURST, REJECTION_LOG_WINDOW_MS,
};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn contents(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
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

#[test]
fn test_dal12_defaults() {
    assert_eq!(REJECTION_LOG_WINDOW_MS, 10_000);
    assert_eq!(REJECTION_LOG_BURST, 5);
}

#[test]
fn test_dal12_throttle_bounds_lines_and_reports_suppressed_count() {
    let throttle = LogThrottle::new(Duration::from_secs(10), 3);
    let t0 = Instant::now();
    let mut emitted = 0;
    let mut suppressed = 0;
    for i in 0..100u64 {
        match throttle.permit_at(t0 + Duration::from_millis(i)) {
            LogPermit::Emit { suppressed: s } => {
                assert_eq!(s, 0, "nothing was suppressed yet in the first window");
                emitted += 1;
            }
            LogPermit::Suppress => suppressed += 1,
        }
    }
    assert_eq!(emitted, 3);
    assert_eq!(suppressed, 97);

    match throttle.permit_at(t0 + Duration::from_secs(11)) {
        LogPermit::Emit { suppressed } => assert_eq!(suppressed, 97),
        LogPermit::Suppress => panic!("a new window emits again"),
    }
    match throttle.permit_at(t0 + Duration::from_secs(11)) {
        LogPermit::Emit { suppressed } => assert_eq!(suppressed, 0, "the count is reported once"),
        LogPermit::Suppress => panic!("second line of the new window"),
    }
}

#[test]
fn test_dal12_zero_burst_never_emits_and_never_panics() {
    let throttle = LogThrottle::new(Duration::ZERO, 0);
    let t0 = Instant::now();
    for i in 0..10u64 {
        assert_eq!(
            throttle.permit_at(t0 + Duration::from_millis(i)),
            LogPermit::Suppress
        );
    }
}

/// Issue #521 regression: 300 zero-length frames give a bounded number of `WARN` lines.
#[tokio::test]
async fn test_dal12_malformed_connection_flood_gives_bounded_warn_lines() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let dir = tempdir().expect("tempdir");
    let sock_path = dir.path().join("flood.sock");
    let dispatcher = Arc::new(
        ConnectionDispatcher::new(
            DispatcherConfig {
                max_concurrent_connections: 8,
                connection_timeout: Duration::from_millis(2000),
                enforce_active_session: false,
                logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
            },
            Arc::new(HealthState::new()),
        )
        .with_rejection_log_throttle(LogThrottle::new(Duration::from_secs(600), 4)),
    );
    let listener = UnixListener::bind(&sock_path).expect("bind");
    let server = {
        let dispatcher = Arc::clone(&dispatcher);
        tokio::spawn(async move {
            for _ in 0..300 {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                dispatcher.serve_connection(stream).await;
            }
        })
    };

    for _ in 0..300 {
        let mut client = UnixStream::connect(&sock_path).await.expect("connect");
        client.write_all(&[0, 0, 0, 0]).await.expect("zero prefix");
        let mut byte = [0u8; 1];
        let _ = tokio::time::timeout(Duration::from_secs(2), client.read(&mut byte)).await;
    }
    tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .expect("server finished")
        .expect("server task");

    let logs = buffer.contents();
    let warn_lines = logs.lines().filter(|l| l.contains(" WARN ")).count();
    assert!(
        warn_lines <= 4,
        "300 malformed connections must not produce more than the burst of WARN lines, got \
         {warn_lines}:\n{logs}"
    );
    assert!(warn_lines >= 1, "the first rejection is still logged");
}
