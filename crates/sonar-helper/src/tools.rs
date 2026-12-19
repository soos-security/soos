//! Fixed-path tool resolution and bounded process control (the approach of the find-my-PC ring,
//! `crates/ring/src/tools.rs`; ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing",
//! item (4)).
//!
//! Every external program is resolved from a fixed absolute candidate list (root owned, not
//! group or world writable, executable), never through `PATH`, and started with a cleared
//! environment holding only `XDG_RUNTIME_DIR`, in `/`, with stderr discarded. Queries run under
//! a deadline and an output bound; streams are owned by [`StreamChildren`], which kills and
//! reaps them on drop. This module is the only place of the crate that spawns a process.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::error::AudioError;

/// Deadline of one query (`pactl`).
pub const QUERY_DEADLINE_MS: u64 = 1_500;
/// Output bound of a one-line query (`pactl get-default-sink`).
pub const MAX_QUERY_OUTPUT_BYTES: usize = 16_384;
/// Output bound of an enumeration (`pactl list sinks`).
pub const MAX_LIST_OUTPUT_BYTES: usize = 1_048_576;
/// Bytes of one capture read; the channel between the reader thread and the consumer holds at
/// most [`CAPTURE_CHANNEL_CHUNKS`] of them.
pub const CAPTURE_CHUNK_BYTES: usize = 4_096;
/// Chunks buffered between the capture reader thread and the consumer.
pub const CAPTURE_CHANNEL_CHUNKS: usize = 8;

/// Step of the `try_wait` poll.
const POLL_STEP: Duration = Duration::from_millis(10);
/// Bound of the reader thread wait after a kill.
const READER_GRACE: Duration = Duration::from_millis(100);

/// The external programs the helper may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Read-only route queries (PulseAudio, or PipeWire through `pipewire-pulse`).
    Pactl,
    /// PipeWire playback and capture.
    PwCat,
    /// PulseAudio playback and capture (the fallback without `pw-cat`).
    Pacat,
}

/// The fixed absolute candidate list of `tool`.
#[must_use]
pub fn candidates(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Pactl => &[
            "/usr/bin/pactl",
            "/run/current-system/sw/bin/pactl",
            "/usr/local/bin/pactl",
        ],
        Tool::PwCat => &[
            "/usr/bin/pw-cat",
            "/run/current-system/sw/bin/pw-cat",
            "/usr/local/bin/pw-cat",
        ],
        Tool::Pacat => &[
            "/usr/bin/pacat",
            "/run/current-system/sw/bin/pacat",
            "/usr/local/bin/pacat",
        ],
    }
}

/// Accepts a candidate: absolute, a regular file after following symlinks, owned by
/// `required_uid`, no group or other write bit, an execute bit.
#[must_use]
pub fn accept_candidate(path: &Path, required_uid: u32) -> bool {
    if !path.is_absolute() {
        return false;
    }
    match std::fs::metadata(path) {
        Ok(meta) => {
            meta.is_file()
                && meta.uid() == required_uid
                && meta.mode() & 0o022 == 0
                && meta.mode() & 0o111 != 0
        }
        Err(_) => false,
    }
}

/// First accepted candidate of `list`.
#[must_use]
pub fn resolve_from(list: &[PathBuf], required_uid: u32) -> Option<PathBuf> {
    list.iter()
        .find(|p| accept_candidate(p, required_uid))
        .cloned()
}

/// Production resolution: the fixed list, root-owned only. Never cached.
///
/// # Errors
///
/// [`AudioError::NotFound`] when no candidate is accepted.
pub fn resolve(tool: Tool) -> Result<PathBuf, AudioError> {
    let list: Vec<PathBuf> = candidates(tool).iter().map(PathBuf::from).collect();
    resolve_from(&list, 0).ok_or(AudioError::NotFound)
}

fn spawn_error(err: &std::io::Error) -> AudioError {
    if err.kind() == std::io::ErrorKind::NotFound {
        AudioError::NotFound
    } else {
        AudioError::Spawn
    }
}

/// The one place a command line is built: absolute program, separate arguments, cleared
/// environment with only `XDG_RUNTIME_DIR` (so no `PATH`, no locale: answers are in the C
/// locale), cwd `/`, every stream null until the caller pipes one.
fn base_command(path: &Path, args: &[String], runtime_dir: &Path) -> Result<Command, AudioError> {
    if !path.is_absolute() || !runtime_dir.is_absolute() {
        return Err(AudioError::Spawn);
    }
    let mut command = Command::new(path);
    command
        .args(args)
        .env_clear()
        .env("XDG_RUNTIME_DIR", runtime_dir)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs one query tool under `deadline` (killed and reaped past it) and returns at most
/// `max_bytes` of its stdout.
///
/// # Errors
///
/// [`AudioError::Timeout`], [`AudioError::TooLarge`], [`AudioError::Exit`] or a spawn error.
pub fn run_query(
    path: &Path,
    args: &[String],
    runtime_dir: &Path,
    max_bytes: usize,
    deadline: Duration,
) -> Result<Vec<u8>, AudioError> {
    let mut command = base_command(path, args, runtime_dir)?;
    command.stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|e| spawn_error(&e))?;
    let Some(stdout) = child.stdout.take() else {
        kill_and_reap(&mut child);
        return Err(AudioError::Spawn);
    };
    // Reader thread: at most `max + 1` bytes, so an over-size answer is detected without
    // reading the rest and a full pipe never blocks the child for long.
    let (tx, rx) = mpsc::channel::<std::io::Result<Vec<u8>>>();
    let limit = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let result = stdout.take(limit).read_to_end(&mut buf).map(|_| buf);
        let _ = tx.send(result);
    });
    let started = Instant::now();
    let mut output: Option<Vec<u8>> = None;
    let mut status = None;
    loop {
        if output.is_none() {
            match rx.try_recv() {
                Ok(Ok(bytes)) => {
                    if bytes.len() > max_bytes {
                        kill_and_reap(&mut child);
                        return Err(AudioError::TooLarge);
                    }
                    output = Some(bytes);
                }
                Ok(Err(_)) => {
                    kill_and_reap(&mut child);
                    return Err(AudioError::Spawn);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => output = Some(Vec::new()),
            }
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(done)) => status = Some(done),
                Ok(None) => {}
                Err(_) => {
                    kill_and_reap(&mut child);
                    return Err(AudioError::Spawn);
                }
            }
        }
        if let (Some(done), Some(_)) = (status, output.as_ref()) {
            return if done.success() {
                Ok(output.unwrap_or_default())
            } else {
                Err(AudioError::Exit)
            };
        }
        if started.elapsed() >= deadline {
            kill_and_reap(&mut child);
            let _ = rx.recv_timeout(READER_GRACE);
            return Err(AudioError::Timeout);
        }
        std::thread::sleep(POLL_STEP);
    }
}

/// Seam between the route reader and the process spawner: tests script the answers, production
/// runs [`run_query`] on the resolved absolute path.
pub trait QueryRunner: Send {
    /// Runs `tool` with `args` and returns its bounded stdout.
    ///
    /// # Errors
    ///
    /// Any [`AudioError`] of the query.
    fn query(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError>;
}

/// The production query runner: resolves the tool at every call and runs it under the deadline.
#[derive(Debug, Clone)]
pub struct SystemQueryRunner {
    runtime_dir: PathBuf,
}

impl SystemQueryRunner {
    /// A runner whose children see only `XDG_RUNTIME_DIR=runtime_dir`.
    #[must_use]
    pub const fn new(runtime_dir: PathBuf) -> Self {
        Self { runtime_dir }
    }
}

impl QueryRunner for SystemQueryRunner {
    fn query(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError> {
        let path = resolve(tool)?;
        let max_bytes = if args.first().map(String::as_str) == Some("list") {
            MAX_LIST_OUTPUT_BYTES
        } else {
            MAX_QUERY_OUTPUT_BYTES
        };
        run_query(
            &path,
            args,
            &self.runtime_dir,
            max_bytes,
            Duration::from_millis(QUERY_DEADLINE_MS),
        )
    }
}

/// A capture child, optionally with a playback child fed one ping period over and over. Dropping
/// it stops the pump, kills and reaps both children: no stream outlives its run.
pub struct StreamChildren {
    capture: Child,
    playback: Option<Child>,
    stop: Arc<AtomicBool>,
    chunks: mpsc::Receiver<Zeroizing<Vec<u8>>>,
    pending: Zeroizing<Vec<u8>>,
    pending_at: usize,
    deadline: Duration,
}

impl std::fmt::Debug for StreamChildren {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamChildren")
            .field("playback", &self.playback.is_some())
            .finish_non_exhaustive()
    }
}

impl StreamChildren {
    /// Starts the capture tool (stdout piped, read by a bounded reader thread) and, when
    /// `period` is given, the playback tool fed with `period` repeated until the run ends.
    ///
    /// # Errors
    ///
    /// A spawn error; a child started before the failure is killed and reaped.
    pub fn spawn(
        capture: (&Path, &[String]),
        playback: Option<(&Path, &[String], Vec<f32>)>,
        runtime_dir: &Path,
        read_deadline: Duration,
    ) -> Result<Self, AudioError> {
        let mut capture_command = base_command(capture.0, capture.1, runtime_dir)?;
        capture_command.stdout(Stdio::piped());
        let mut capture_child = capture_command.spawn().map_err(|e| spawn_error(&e))?;
        let Some(stdout) = capture_child.stdout.take() else {
            kill_and_reap(&mut capture_child);
            return Err(AudioError::Spawn);
        };
        let stop = Arc::new(AtomicBool::new(false));
        let chunks = match spawn_reader(stdout, Arc::clone(&stop)) {
            Ok(chunks) => chunks,
            Err(error) => {
                kill_and_reap(&mut capture_child);
                return Err(error);
            }
        };
        let playback_child = match playback {
            None => None,
            Some((path, args, period)) => {
                match spawn_pump(path, args, runtime_dir, period, &stop) {
                    Ok(child) => Some(child),
                    Err(error) => {
                        stop.store(true, Ordering::SeqCst);
                        kill_and_reap(&mut capture_child);
                        return Err(error);
                    }
                }
            }
        };
        Ok(Self {
            capture: capture_child,
            playback: playback_child,
            stop,
            chunks,
            pending: Zeroizing::new(Vec::new()),
            pending_at: 0,
            deadline: read_deadline,
        })
    }

    /// Fills `out` with little-endian `f32` samples of the capture, each chunk waited for at
    /// most the read deadline. Consumed chunks are wiped.
    ///
    /// # Errors
    ///
    /// [`AudioError::Timeout`] past the deadline, [`AudioError::EndOfStream`] when the capture
    /// ended or the playback child died.
    pub fn read_samples(&mut self, out: &mut [f32]) -> Result<(), AudioError> {
        if let Some(playback) = self.playback.as_mut() {
            if !matches!(playback.try_wait(), Ok(None)) {
                return Err(AudioError::EndOfStream);
            }
        }
        let mut word = Zeroizing::new([0_u8; 4]);
        for slot in out.iter_mut() {
            for byte in word.iter_mut() {
                *byte = self.next_byte()?;
            }
            *slot = f32::from_le_bytes(*word);
        }
        Ok(())
    }

    fn next_byte(&mut self) -> Result<u8, AudioError> {
        loop {
            if let Some(byte) = self.pending.get(self.pending_at) {
                self.pending_at = self.pending_at.saturating_add(1);
                return Ok(*byte);
            }
            match self.chunks.recv_timeout(self.deadline) {
                // Replacing the pending chunk drops (and so wipes) the consumed one.
                Ok(chunk) => {
                    self.pending = chunk;
                    self.pending_at = 0;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(AudioError::Timeout),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(AudioError::EndOfStream),
            }
        }
    }
}

impl Drop for StreamChildren {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(playback) = self.playback.as_mut() {
            kill_and_reap(playback);
        }
        kill_and_reap(&mut self.capture);
    }
}

/// Reader thread: fixed-size chunks into a bounded channel. It ends at end of stream, on a read
/// error, on the stop flag, or when the consumer is gone.
fn spawn_reader(
    mut stdout: ChildStdout,
    stop: Arc<AtomicBool>,
) -> Result<mpsc::Receiver<Zeroizing<Vec<u8>>>, AudioError> {
    let (tx, rx) = mpsc::sync_channel::<Zeroizing<Vec<u8>>>(CAPTURE_CHANNEL_CHUNKS);
    std::thread::Builder::new()
        .name("soos-sonar-capture".to_string())
        .spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let mut chunk = Zeroizing::new(vec![0_u8; CAPTURE_CHUNK_BYTES]);
                match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        chunk.truncate(read);
                        if tx.send(chunk).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .map(|_| rx)
        .map_err(|_| AudioError::Spawn)
}

/// Playback child fed by a pump thread that writes `period` (little-endian `f32`) again and
/// again; the pipe paces it. The pump ends on the stop flag or when the child is gone.
fn spawn_pump(
    path: &Path,
    args: &[String],
    runtime_dir: &Path,
    period: Vec<f32>,
    stop: &Arc<AtomicBool>,
) -> Result<Child, AudioError> {
    let mut command = base_command(path, args, runtime_dir)?;
    command.stdin(Stdio::piped());
    let mut child = command.spawn().map_err(|e| spawn_error(&e))?;
    let Some(mut stdin) = child.stdin.take() else {
        kill_and_reap(&mut child);
        return Err(AudioError::Spawn);
    };
    let mut bytes = Vec::with_capacity(period.len().saturating_mul(4));
    for sample in &period {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let pump_stop = Arc::clone(stop);
    let spawned = std::thread::Builder::new()
        .name("soos-sonar-pump".to_string())
        .spawn(move || {
            while !pump_stop.load(Ordering::SeqCst) {
                if stdin.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
    if spawned.is_err() {
        kill_and_reap(&mut child);
        return Err(AudioError::Spawn);
    }
    Ok(child)
}
