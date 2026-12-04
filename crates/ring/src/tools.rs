//! Tool resolution and bounded spawn (spec section 9.1).
//!
//! Every external program the ring runs is resolved from a fixed absolute candidate list (root
//! owned, not group or world writable), started with a cleared environment holding only
//! `XDG_RUNTIME_DIR`, in `/`, under a deadline and a stdout bound. This module is the only place
//! of the crate that spawns a process.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sink::{AudioError, Playback};
use crate::supervisor::PLAYBACK_STOP_JOIN_MS;
use crate::tone::{Tone, TONE_CHUNK_MS, TONE_SAMPLE_RATE_HZ};

pub const START_DEADLINE_MS: u64 = 3000;
pub const TOOL_DEADLINE_MS: u64 = 1500;
pub const MAX_TOOL_OUTPUT_BYTES: usize = 16_384;
pub const MAX_ENUM_OUTPUT_BYTES: usize = 1_048_576;
pub const MAX_TOOL_LINE_BYTES: usize = 1_024;

/// Step of the `try_wait` poll.
const POLL_STEP: Duration = Duration::from_millis(10);
/// Bound of the reader thread join after a kill (a descendant may still hold the pipe).
const READER_GRACE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Wpctl,
    PwCat,
    PwDump,
    Pactl,
    Pacat,
}

/// How a tool's standard streams are wired (spec section 9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolClass {
    /// stdout piped and read up to `max_bytes`.
    Query { max_bytes: usize },
    /// stdin, stdout and stderr all null.
    Setter,
}

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub path: PathBuf,
    pub args: Vec<String>,
    pub runtime_dir: PathBuf,
    pub class: ToolClass,
    pub deadline: Duration,
}

/// The fixed absolute candidate list of `tool`.
#[must_use]
pub fn candidates(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Wpctl => &[
            "/usr/bin/wpctl",
            "/run/current-system/sw/bin/wpctl",
            "/usr/local/bin/wpctl",
        ],
        Tool::PwCat => &[
            "/usr/bin/pw-cat",
            "/run/current-system/sw/bin/pw-cat",
            "/usr/local/bin/pw-cat",
        ],
        Tool::PwDump => &[
            "/usr/bin/pw-dump",
            "/run/current-system/sw/bin/pw-dump",
            "/usr/local/bin/pw-dump",
        ],
        Tool::Pactl => &[
            "/usr/bin/pactl",
            "/run/current-system/sw/bin/pactl",
            "/usr/local/bin/pactl",
        ],
        Tool::Pacat => &[
            "/usr/bin/pacat",
            "/run/current-system/sw/bin/pacat",
            "/usr/local/bin/pacat",
        ],
    }
}

/// Accepts a candidate: absolute, regular file after following symlinks, owned by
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

/// Production resolution (`required_uid` 0, the fixed lists). Never cached by this function.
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
/// environment with only `XDG_RUNTIME_DIR`, cwd `/`, stdin and stderr null.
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
        .stderr(Stdio::null());
    Ok(command)
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn exit_error(status: std::process::ExitStatus) -> AudioError {
    match (status.code(), status.signal()) {
        (Some(code), _) => AudioError::Exit(code),
        (None, Some(signal)) => AudioError::Exit(0_i32.saturating_sub(signal)),
        (None, None) => AudioError::Exit(-1),
    }
}

/// Runs one tool with a cleared environment holding only `XDG_RUNTIME_DIR`, cwd `/`, bounded
/// by `deadline` (killed and reaped past it) and, for a query, by `max_bytes`.
pub fn run_tool(spec: &ToolSpec) -> Result<Vec<u8>, AudioError> {
    let mut command = base_command(&spec.path, &spec.args, &spec.runtime_dir)?;
    let max_bytes = match spec.class {
        ToolClass::Query { max_bytes } => {
            command.stdout(Stdio::piped());
            Some(max_bytes)
        }
        ToolClass::Setter => {
            command.stdout(Stdio::null());
            None
        }
    };
    let mut child = command.spawn().map_err(|e| spawn_error(&e))?;

    // Reader thread: at most `max + 1` bytes, so an over-size answer is detected without
    // reading the rest and a full pipe never blocks the child for long.
    let reader = match (max_bytes, child.stdout.take()) {
        (Some(max), Some(stdout)) => {
            let (tx, rx) = mpsc::channel::<std::io::Result<Vec<u8>>>();
            let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let result = stdout.take(limit).read_to_end(&mut buf).map(|_| buf);
                let _ = tx.send(result);
            });
            Some((rx, max))
        }
        _ => None,
    };

    let started = Instant::now();
    let mut output: Option<Vec<u8>> = None;
    let mut status = None;
    loop {
        if let Some((rx, max)) = &reader {
            if output.is_none() {
                match rx.try_recv() {
                    Ok(Ok(bytes)) => {
                        if bytes.len() > *max {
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
        let reader_done = reader.is_none() || output.is_some();
        if let (Some(done), true) = (status, reader_done) {
            return if done.success() {
                Ok(output.unwrap_or_default())
            } else {
                Err(exit_error(done))
            };
        }
        if started.elapsed() >= spec.deadline {
            kill_and_reap(&mut child);
            // The reader may still wait for a descendant that holds the pipe: it is detached.
            if let Some((rx, _)) = &reader {
                let _ = rx.recv_timeout(READER_GRACE);
            }
            return Err(AudioError::Timeout);
        }
        std::thread::sleep(POLL_STEP);
    }
}

/// Seam between an adapter and the process spawner: tests script the answers of the tools,
/// production runs [`run_tool`] on the resolved absolute path.
pub trait ToolRunner: Send {
    /// Runs `tool` with `args` and returns its bounded stdout (empty for a setter).
    fn run(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError>;

    /// Starts a playback tool fed with `tone` on its standard input. The default refuses, so a
    /// scripted runner never plays anything.
    fn start_playback(
        &mut self,
        _tool: Tool,
        _args: &[String],
        _tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        Err(AudioError::Spawn)
    }
}

/// The production runner: resolves the tool at every call and runs it under the deadline.
#[derive(Debug, Clone)]
pub struct SystemRunner {
    runtime_dir: PathBuf,
}

impl SystemRunner {
    #[must_use]
    pub fn new(runtime_dir: PathBuf) -> Self {
        Self { runtime_dir }
    }

    fn class_of(tool: Tool, args: &[String]) -> ToolClass {
        let first = args.first().map(String::as_str).unwrap_or("");
        if first.starts_with("set-") {
            ToolClass::Setter
        } else if matches!(tool, Tool::PwDump) || (tool == Tool::Pactl && first == "list") {
            ToolClass::Query {
                max_bytes: MAX_ENUM_OUTPUT_BYTES,
            }
        } else {
            ToolClass::Query {
                max_bytes: MAX_TOOL_OUTPUT_BYTES,
            }
        }
    }
}

impl ToolRunner for SystemRunner {
    fn run(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError> {
        let path = resolve(tool)?;
        run_tool(&ToolSpec {
            path,
            args: args.to_vec(),
            runtime_dir: self.runtime_dir.clone(),
            class: Self::class_of(tool, args),
            deadline: Duration::from_millis(TOOL_DEADLINE_MS),
        })
    }

    fn start_playback(
        &mut self,
        tool: Tool,
        args: &[String],
        tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        let path = resolve(tool)?;
        spawn_playback(&path, args, &self.runtime_dir, tone)
    }
}

/// Samples per pump write (one tone chunk).
fn chunk_samples() -> usize {
    usize::try_from(TONE_SAMPLE_RATE_HZ / 1000 * TONE_CHUNK_MS).unwrap_or(4800)
}

/// A running playback child fed by a pump thread. Dropping it kills and reaps the child.
struct ChildPlayback {
    child: Child,
    stop: Arc<AtomicBool>,
    pump_done: mpsc::Receiver<()>,
    stopped: bool,
}

impl Playback for ChildPlayback {
    fn is_alive(&mut self) -> bool {
        if self.stopped || self.stop.load(Ordering::SeqCst) {
            return false;
        }
        let pump_alive = matches!(
            self.pump_done.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        );
        matches!(self.child.try_wait(), Ok(None)) && pump_alive
    }

    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.stop.store(true, Ordering::SeqCst);
        kill_and_reap(&mut self.child);
        // The killed child closes the pipe, which ends a blocked pump write; a pump that does
        // not end in time is detached rather than waited for.
        let _ = self
            .pump_done
            .recv_timeout(Duration::from_millis(PLAYBACK_STOP_JOIN_MS));
    }
}

impl Drop for ChildPlayback {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawns `path` as a playback tool: stdin piped and fed from `tone` by a pump thread that
/// writes fixed-size chunks (the pipe paces it), stdout and stderr null.
fn spawn_playback(
    path: &Path,
    args: &[String],
    runtime_dir: &Path,
    mut tone: Tone,
) -> Result<Box<dyn Playback>, AudioError> {
    let mut command = base_command(path, args, runtime_dir)?;
    command.stdin(Stdio::piped()).stdout(Stdio::null());
    let mut child = command.spawn().map_err(|e| spawn_error(&e))?;
    let Some(mut stdin) = child.stdin.take() else {
        kill_and_reap(&mut child);
        return Err(AudioError::Spawn);
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let pump_stop = Arc::clone(&stop);
    let spawned = std::thread::Builder::new()
        .name("soos-ring-pump".to_string())
        .spawn(move || {
            let samples = chunk_samples();
            let mut pcm = vec![0_i16; samples];
            let mut bytes = Vec::with_capacity(samples.saturating_mul(2));
            while !pump_stop.load(Ordering::SeqCst) {
                tone.next_chunk(&mut pcm);
                bytes.clear();
                for sample in &pcm {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                if stdin.write_all(&bytes).is_err() {
                    break;
                }
            }
            // Dropping the sender wakes the waiter.
            drop(done_tx);
        });
    if spawned.is_err() {
        kill_and_reap(&mut child);
        return Err(AudioError::Spawn);
    }
    Ok(Box::new(ChildPlayback {
        child,
        stop,
        pump_done: done_rx,
        stopped: false,
    }))
}
