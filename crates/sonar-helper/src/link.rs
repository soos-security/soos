//! The helper's link to the root daemon (GitHub #819 PR 3, ADR 2026-12-19 "Experimental
//! Ultrasonic Sonar Presence Sensing", amendment "PR 3"; `Docs/IPC_PROTOCOL.md` §16).
//!
//! `--monitor` hands every verdict change to a [`DaemonLink`]; a sender thread writes the latest
//! verdict as an 8-byte [`SonarReport`] in a 13-byte tagged frame on one persistent connection
//! to the daemon socket: at once on a change (at most one frame every [`MIN_GAP_MS`]) and again
//! every [`HEARTBEAT_MS`], so the daemon can tell a fresh verdict from a stale one. The daemon
//! never answers. Any write or connect error drops the connection and the report; the next due
//! report reconnects, so attempts follow the same schedule (at most four per second). Nothing here waits on the monitor: a missing daemon only means the
//! daemon has no fresh verdict, which is the camera-only behaviour.
//!
//! Only the verdict class and a sequence number cross the socket: no sample, level, score,
//! device or time.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::message::{ReportVerdict, SonarReport, REPORT_LEN};

/// The daemon socket (`[socket] socket_path` default of `soos-daemon`).
pub const DAEMON_SOCKET: &str = "/run/soos/daemon.sock";
/// Trailer byte of a sonar report frame (`soos_protocol::sonar::MESSAGE_TAG_SONAR_REPORT`).
pub const REPORT_TAG: u8 = 0xA4;
/// Length of a whole frame: the 4-byte big-endian length, the body and the tag.
pub const FRAME_LEN: usize = 4 + REPORT_LEN + 1;
/// The latest verdict is repeated this often (the daemon treats a report older than 3 s as
/// stale).
pub const HEARTBEAT_MS: u64 = 1_000;
/// Shortest time between two frames (at most four per second; the daemon admits eight).
pub const MIN_GAP_MS: u64 = 250;
/// Bound of one frame write.
pub const WRITE_TIMEOUT_MS: u64 = 1_000;

/// The frame of `report`: `[0, 0, 0, 9] | body | 0xA4`.
#[must_use]
pub fn frame(report: &SonarReport) -> [u8; FRAME_LEN] {
    let body = report.encode();
    let mut frame = [0_u8; FRAME_LEN];
    let (prefix, rest) = frame.split_at_mut(4);
    prefix.copy_from_slice(&9_u32.to_be_bytes());
    let (dst, tag) = rest.split_at_mut(REPORT_LEN);
    dst.copy_from_slice(&body);
    if let Some(last) = tag.first_mut() {
        *last = REPORT_TAG;
    }
    frame
}

/// The pure send schedule: which report goes out when.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pacer {
    latest: Option<ReportVerdict>,
    changed: bool,
    last_sent_ms: Option<u64>,
    seq: u32,
}

impl Pacer {
    /// A pacer with nothing to send yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            latest: None,
            changed: false,
            last_sent_ms: None,
            seq: 0,
        }
    }

    /// Takes the newest verdict of the monitor.
    pub fn offer(&mut self, verdict: ReportVerdict) {
        if self.latest != Some(verdict) {
            self.latest = Some(verdict);
            self.changed = true;
        }
    }

    /// Milliseconds until the next frame is due at `now_ms`; `None` with nothing to send.
    #[must_use]
    pub fn wait_ms(&self, now_ms: u64) -> Option<u64> {
        self.latest?;
        let Some(last) = self.last_sent_ms else {
            return Some(0);
        };
        let gap = if self.changed {
            MIN_GAP_MS
        } else {
            HEARTBEAT_MS
        };
        Some(last.saturating_add(gap).saturating_sub(now_ms))
    }

    /// The report to send at `now_ms`, if one is due; its sequence number grows by one with
    /// every report.
    pub fn take(&mut self, now_ms: u64) -> Option<SonarReport> {
        if self.wait_ms(now_ms)? > 0 {
            return None;
        }
        let verdict = self.latest?;
        let report = SonarReport {
            seq: self.seq,
            verdict,
        };
        self.seq = self.seq.wrapping_add(1);
        self.changed = false;
        self.last_sent_ms = Some(now_ms);
        Some(report)
    }
}

#[derive(Debug, Default)]
struct Shared {
    pacer: Pacer,
    stop: bool,
}

/// The sender thread and its shared state. Dropping it stops the thread.
#[derive(Debug)]
pub struct DaemonLink {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl DaemonLink {
    /// Starts the sender thread towards the socket at `path`.
    ///
    /// # Errors
    ///
    /// The thread could not be started.
    pub fn spawn(path: PathBuf) -> std::io::Result<Self> {
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("sonar-link".into())
            .spawn(move || run(&path, &worker))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Hands the newest verdict to the sender thread; never blocks on the socket.
    pub fn offer(&self, verdict: ReportVerdict) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut shared) = lock.lock() {
            shared.pacer.offer(verdict);
            wake.notify_all();
        }
    }
}

impl Drop for DaemonLink {
    fn drop(&mut self) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut shared) = lock.lock() {
            shared.stop = true;
        }
        wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The sender loop: wait until a report is due (or stop), send it, reconnect when needed.
fn run(path: &std::path::Path, shared: &(Mutex<Shared>, Condvar)) {
    let (lock, wake) = shared;
    let start = Instant::now();
    let mut stream: Option<UnixStream> = None;
    loop {
        let report = {
            let Ok(mut guard) = lock.lock() else {
                return;
            };
            loop {
                if guard.stop {
                    return;
                }
                let now = elapsed_ms(start);
                if let Some(report) = guard.pacer.take(now) {
                    break report;
                }
                let wait = guard.pacer.wait_ms(now).unwrap_or(HEARTBEAT_MS).max(1);
                match wake.wait_timeout(guard, Duration::from_millis(wait)) {
                    Ok((next, _)) => guard = next,
                    Err(_) => return,
                }
            }
        };
        if stream.is_none() {
            stream = UnixStream::connect(path).ok().filter(|s| {
                s.set_write_timeout(Some(Duration::from_millis(WRITE_TIMEOUT_MS)))
                    .is_ok()
            });
        }
        let sent = stream
            .as_mut()
            .is_some_and(|s| s.write_all(&frame(&report)).is_ok());
        if !sent {
            // The daemon is gone, refused the report or closed the connection (lifetime cap):
            // the next due report opens a new connection.
            stream = None;
        }
    }
}
