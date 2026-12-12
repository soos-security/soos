//! Supervisor thread, clock seam and control trait (spec sections 3.5 and 5).
//!
//! One `std::thread` owns the sink, the snapshot and the deadline. It alone enforces the
//! duration, persists the restore record before the first mutation, silences the playback
//! before every restore, and restores on every end path (also on drop and on unwind). All
//! locks recover from poisoning; nothing here waits without a bound.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{JoinHandle, ThreadId};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::request::RingRequest;
use crate::restore_file::{RestoreFile, RestoreRecord};
use crate::routing::choose_sink;
use crate::sink::{AudioError, AudioSink, Level, Playback, RingOutput, SinkInfo, SinkSnapshot};
use crate::tone::Tone;
use crate::tools::START_DEADLINE_MS;

pub const REASSERT_INTERVAL_MS: u64 = 1000;
pub const PLAYBACK_RESTARTS: u32 = 3;
pub const PLAYBACK_STOP_JOIN_MS: u64 = 300;
pub const DROP_JOIN_MS: u64 = 2000;
pub const STOP_DEADLINE_MS: u64 = 2500;
pub const OUTPUT_PROBE_CACHE_MS: u64 = 5000;
pub const OUTPUT_PROBE_DEADLINE_MS: u64 = 2500;
pub const RESTORE_ATTEMPTS: u32 = 3;
pub const RESTORE_RETRY_MS: u64 = 250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Stopped,
    TimedOut,
    Unlocked,
    KillSwitch,
    SessionRevoked,
    SessionGone,
    PlaybackFailed,
    StartFailed,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingPhase {
    Idle,
    Starting,
    Ringing { remaining: Duration },
    Stopping(EndReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingStarted {
    pub output: RingOutput,
    pub volume_percent: u8,
    pub duration: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RingError {
    #[error("a ring is already running")]
    AlreadyRinging,
    #[error("the ring subsystem is busy")]
    Busy,
    #[error("no usable audio tool")]
    NoAudioTool,
    #[error("no default output")]
    NoDefaultSink,
    #[error("audio server unavailable")]
    AudioUnavailable,
    #[error("previous volume not restored yet")]
    RestorePending,
    #[error("ring supervisor stopped")]
    SupervisorGone,
    #[error("start failed after the volume changed")]
    StartFailed,
    #[error("start aborted by a stop")]
    Aborted,
}

/// Monotonic time as an offset from the clock's own epoch.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ClockTime(pub Duration);

/// Wake-up signal of the supervisor's command queue (opaque outside the crate).
#[derive(Debug, Default)]
pub struct Signal {
    raised: Mutex<bool>,
    condvar: Condvar,
}

impl Signal {
    pub(crate) fn raise(&self) {
        *self.raised.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.condvar.notify_all();
    }

    /// Consumes the signal: `true` when it was raised.
    pub(crate) fn take(&self) -> bool {
        std::mem::take(&mut *self.raised.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Blocks at most `slice` of real time or until raised.
    pub(crate) fn wait_real(&self, slice: Duration) {
        let guard = self.raised.lock().unwrap_or_else(PoisonError::into_inner);
        if !*guard {
            drop(
                self.condvar
                    .wait_timeout(guard, slice)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }
}

/// The only time source of the supervisor.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> ClockTime;
    /// `true` when `signal` was raised, `false` once THIS clock reached `until`. The bound is
    /// absolute: a clock move between the caller's `now()` and this call can only shorten the
    /// wait, never push it past the instant the caller computed (walkthrough 398).
    fn wait_signal_until(&self, signal: &Signal, until: ClockTime) -> bool;
    /// `true` when `signal` was raised, `false` once `timeout` of THIS clock's time elapsed,
    /// counted from this call.
    fn wait_signal(&self, signal: &Signal, timeout: Duration) -> bool {
        self.wait_signal_until(signal, plus(self.now(), timeout))
    }
}

/// `Instant`-based production clock; the epoch is the first use in the process.
#[derive(Debug, Default)]
pub struct SystemClock;

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

impl Clock for SystemClock {
    fn now(&self) -> ClockTime {
        ClockTime(epoch().elapsed())
    }

    fn wait_signal_until(&self, signal: &Signal, until: ClockTime) -> bool {
        loop {
            if signal.take() {
                return true;
            }
            let Some(remaining) = until.0.checked_sub(self.now().0) else {
                return false;
            };
            if remaining.is_zero() {
                return false;
            }
            // A spurious wake-up only loops again: it is never reported as a timeout.
            signal.wait_real(remaining);
        }
    }
}

/// Virtual clock of the tests: time moves only through [`ManualClock::advance`].
#[cfg(feature = "mock-audio")]
#[derive(Debug, Default)]
pub struct ManualClock {
    now: Mutex<Duration>,
    condvar: Condvar,
    /// Advance applied when the next wait begins (see [`ManualClock::advance_at_next_wait`]).
    pending_advance: Mutex<Option<Duration>>,
    /// Waits in progress (see [`ManualClock::is_waiting`]).
    waiting: std::sync::atomic::AtomicUsize,
}

#[cfg(feature = "mock-audio")]
impl ManualClock {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Moves virtual time and wakes every `wait_signal`.
    pub fn advance(&self, by: Duration) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now = now.saturating_add(by);
        self.condvar.notify_all();
    }

    /// Moves virtual time by `by` at the very start of the next wait, before the wait reads
    /// the clock: the deterministic form of a test thread whose `advance` lands between the
    /// supervisor's last `now()` and the start of its wait (GitHub flake fix, walkthrough 398).
    pub fn advance_at_next_wait(&self, by: Duration) {
        *self
            .pending_advance
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(by);
    }

    /// `true` while a thread is blocked in a wait of this clock.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.waiting.load(Ordering::SeqCst) > 0
    }

    fn current(&self) -> Duration {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn apply_pending_advance(&self) {
        let pending = self
            .pending_advance
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(by) = pending {
            self.advance(by);
        }
    }
}

#[cfg(feature = "mock-audio")]
impl Clock for ManualClock {
    fn now(&self) -> ClockTime {
        ClockTime(self.current())
    }

    /// Applies a pending [`ManualClock::advance_at_next_wait`] before it reads the clock, so the
    /// hook lands in the same window for a relative wait as for an absolute one.
    fn wait_signal(&self, signal: &Signal, timeout: Duration) -> bool {
        self.apply_pending_advance();
        self.wait_signal_until(signal, plus(self.now(), timeout))
    }

    fn wait_signal_until(&self, signal: &Signal, until: ClockTime) -> bool {
        // The pending advance is consumed before the wait is counted: once `is_waiting` reads
        // `true`, the hook can only fire at a later wait.
        self.apply_pending_advance();
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let raised = loop {
            if signal.take() {
                break true;
            }
            if self.current() >= until.0 {
                break false;
            }
            // Re-check in 5 ms real-time slices (spec 3.5).
            signal.wait_real(Duration::from_millis(5));
        };
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        raised
    }
}

/// Hook the lock-screen notice of PR 2 implements.
pub trait RingObserver: Send + 'static {
    fn phase_changed(&mut self, phase: RingPhase);
}

/// Default observer: ignores every phase.
#[derive(Debug, Default)]
pub struct NoopObserver;

impl RingObserver for NoopObserver {
    fn phase_changed(&mut self, _phase: RingPhase) {}
}

/// What `soos-remote` holds (trait object, injectable).
pub trait RingControl: Send + Sync + 'static {
    /// Blocks at most the start deadline plus the abort budget. Honours the abort flag at the
    /// check points of the setup.
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError>;
    /// Non-blocking: aborts a start in progress, ends a ring, does nothing otherwise.
    fn stop(&self, reason: EndReason);
    fn phase(&self) -> RingPhase;
    /// Time since the last recorded end on the supervisor's clock; `None` before any end. An
    /// end is recorded iff the restore record was persisted (the commit point of the start).
    fn since_last_end(&self) -> Option<Duration>;
    /// Pre-start output probe: never blocks behind a start or a stop.
    fn current_output(&self) -> Result<Option<RingOutput>, RingError>;
    /// Latches `closing`, aborts a start, ends a ring and waits up to `deadline` for Idle;
    /// `true` when idle and restored.
    fn shutdown(&self, deadline: Duration) -> bool;
    /// A restore failed and is still owed (the next start refuses with `RestorePending`).
    /// Doubles that never fail a restore keep the default.
    fn restore_pending(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------------------------

type StartReply = mpsc::Sender<Result<RingStarted, RingError>>;
type ProbeReply = mpsc::Sender<Result<Option<RingOutput>, RingError>>;

/// The claim on a queued start: the supervisor takes it when it begins, the caller abandons it
/// when it gives up; exactly one of the two wins the compare-and-swap.
const CLAIM_PENDING: u8 = 0;
const CLAIM_TAKEN: u8 = 1;
const CLAIM_ABANDONED: u8 = 2;

enum Command {
    Start {
        request: RingRequest,
        reply: StartReply,
        claim: Arc<AtomicU8>,
    },
    Stop(EndReason),
    /// One idle probe; its waiters are in `Inner::probe_waiters`.
    Probe,
    Shutdown,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Starting,
    Ringing { deadline: ClockTime },
    Stopping(EndReason),
}

struct Inner {
    queue: VecDeque<Command>,
    phase: Phase,
    abort: bool,
    abort_reason: Option<EndReason>,
    output: Option<RingOutput>,
    last_end: Option<ClockTime>,
    probe: Option<(ClockTime, RingOutput)>,
    /// A `Probe` command is queued or running: later callers join its waiters.
    probe_active: bool,
    probe_waiters: Vec<ProbeReply>,
    restore_pending: bool,
    /// The supervisor thread is gone (or never started): nothing will answer a command.
    closed: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
    signal: Signal,
    closing: AtomicBool,
    clock: Arc<dyn Clock>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    fn pop(&self) -> Option<Command> {
        self.lock().queue.pop_front()
    }

    /// A stop or shutdown is pending: a dead playback must not be restarted.
    fn ending_requested(&self) -> bool {
        self.is_closing()
            || self
                .lock()
                .queue
                .iter()
                .any(|c| matches!(c, Command::Stop(_) | Command::Shutdown))
    }

    fn set_phase(&self, phase: Phase) {
        let mut inner = self.lock();
        inner.phase = phase;
        if !matches!(phase, Phase::Starting) {
            inner.abort = false;
            inner.abort_reason = None;
        }
        if matches!(phase, Phase::Idle | Phase::Stopping(_)) {
            inner.output = None;
        }
        drop(inner);
        self.changed.notify_all();
    }

    fn public_phase(&self, inner: &Inner) -> RingPhase {
        match inner.phase {
            Phase::Idle => RingPhase::Idle,
            Phase::Starting => RingPhase::Starting,
            Phase::Ringing { deadline } => RingPhase::Ringing {
                remaining: deadline.0.saturating_sub(self.clock.now().0),
            },
            Phase::Stopping(reason) => RingPhase::Stopping(reason),
        }
    }

    /// Marks the supervisor gone: latches closing, phase Idle, answers every queued command.
    fn mark_closed(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let mut inner = self.lock();
        inner.closed = true;
        inner.phase = Phase::Idle;
        inner.output = None;
        let pending: Vec<Command> = inner.queue.drain(..).collect();
        let waiters = std::mem::take(&mut inner.probe_waiters);
        inner.probe_active = false;
        drop(inner);
        for reply in waiters {
            let _ = reply.send(Err(RingError::SupervisorGone));
        }
        for command in pending {
            match command {
                Command::Start { reply, .. } => {
                    let _ = reply.send(Err(RingError::SupervisorGone));
                }
                Command::Probe | Command::Stop(_) | Command::Shutdown => {}
            }
        }
        self.changed.notify_all();
    }
}

fn map_audio(error: &AudioError) -> RingError {
    match error {
        AudioError::NotFound => RingError::NoAudioTool,
        AudioError::Gone | AudioError::BadOutput => RingError::NoDefaultSink,
        _ => RingError::AudioUnavailable,
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn plus(time: ClockTime, by: Duration) -> ClockTime {
    ClockTime(time.0.saturating_add(by))
}

/// Does a read-back level still equal what the ring forced?
fn level_matches(level: &Level, muted: bool, volume_percent: u8) -> bool {
    if muted {
        return false;
    }
    match level {
        Level::Uniform { milli } => *milli == u32::from(volume_percent).saturating_mul(10),
        Level::PerChannel(values) => {
            // Raw Pulse values: within one percent of the nominal value.
            let target = u64::from(volume_percent).saturating_mul(65_536) / 100;
            let tolerance = 656_u64;
            !values.is_empty()
                && values
                    .iter()
                    .all(|v| u64::from(*v).abs_diff(target) <= tolerance)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The worker (the supervisor thread's state)
// ---------------------------------------------------------------------------------------------

struct Ring {
    chosen: SinkInfo,
    volume_percent: u8,
    deadline: ClockTime,
    next_tick: ClockTime,
    restarts: u32,
}

struct Worker<S: AudioSink> {
    sink: S,
    observer: Box<dyn RingObserver>,
    restore: RestoreFile,
    shared: Arc<Shared>,
    playback: Option<Box<dyn Playback>>,
    /// The snapshot whose restore is owed: the ring in progress, or a failed restore.
    held: Option<SinkSnapshot>,
    /// The restore record of the current start was persisted (the commit point).
    committed: bool,
    ring: Option<Ring>,
}

/// Longest real wait of an idle supervisor between wake-ups.
const IDLE_WAIT: Duration = Duration::from_secs(3600);

impl<S: AudioSink> Worker<S> {
    fn now(&self) -> ClockTime {
        self.shared.clock.now()
    }

    fn notify(&mut self, phase: RingPhase) {
        self.observer.phase_changed(phase);
    }

    /// Waits `by` of the supervisor's clock (a raised signal only re-checks the time).
    fn sleep_on_clock(&self, by: Duration) {
        let target = plus(self.now(), by);
        loop {
            let now = self.now();
            if now >= target {
                return;
            }
            self.shared
                .clock
                .wait_signal_until(&self.shared.signal, target);
        }
    }

    fn event_loop(&mut self) {
        loop {
            while let Some(command) = self.shared.pop() {
                match command {
                    Command::Start {
                        request,
                        reply,
                        claim,
                    } => self.handle_start(request, &reply, &claim),
                    Command::Stop(reason) => {
                        if self.ring.is_some() {
                            self.end(reason);
                        }
                    }
                    Command::Probe => self.handle_probe(),
                    Command::Shutdown => {
                        self.shared.closing.store(true, Ordering::SeqCst);
                    }
                }
            }
            if self.shared.is_closing() {
                if self.ring.is_some() {
                    self.end(EndReason::Shutdown);
                }
                return;
            }
            let until = match &self.ring {
                Some(ring) => {
                    let now = self.now();
                    if now >= ring.deadline {
                        self.end(EndReason::TimedOut);
                        continue;
                    }
                    if now >= ring.next_tick {
                        self.tick();
                        continue;
                    }
                    // Absolute bound: a clock move after `now` above must not delay the tick or
                    // the deadline (a relative timeout would be re-anchored on the moved clock).
                    ring.deadline.min(ring.next_tick)
                }
                None => plus(self.now(), IDLE_WAIT),
            };
            self.shared
                .clock
                .wait_signal_until(&self.shared.signal, until);
        }
    }

    // ---- probe ------------------------------------------------------------------------------

    /// Answers every waiter with one tool run at most: a fresh cache answers without any tool.
    fn handle_probe(&mut self) {
        let answer = self.probe_answer();
        let waiters = {
            let mut inner = self.shared.lock();
            inner.probe_active = false;
            std::mem::take(&mut inner.probe_waiters)
        };
        for reply in waiters {
            let _ = reply.send(answer.clone());
        }
    }

    fn probe_answer(&mut self) -> Result<Option<RingOutput>, RingError> {
        if self.ring.is_some() {
            return Ok(self.shared.lock().output);
        }
        let cached = self.shared.lock().probe;
        if let Some((at, output)) = cached {
            let age = self.now().0.saturating_sub(at.0);
            if age < Duration::from_millis(OUTPUT_PROBE_CACHE_MS) {
                return Ok(Some(output));
            }
        }
        match self.sink.default_sink() {
            Ok(default) => {
                let all = self.sink.list_sinks().unwrap_or_default();
                let (_, output) = choose_sink(&default, &all);
                let at = self.now();
                self.shared.lock().probe = Some((at, output));
                Ok(Some(output))
            }
            Err(error) => Err(map_audio(&error)),
        }
    }

    // ---- start ------------------------------------------------------------------------------

    fn handle_start(&mut self, request: RingRequest, reply: &StartReply, claim: &AtomicU8) {
        // A start whose caller already gave up never runs: no sink call, phase stays Idle.
        if claim
            .compare_exchange(
                CLAIM_PENDING,
                CLAIM_TAKEN,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_err()
        {
            let _ = reply.send(Err(RingError::Aborted));
            return;
        }
        if self.shared.is_closing() {
            let _ = reply.send(Err(RingError::SupervisorGone));
            return;
        }
        if self.ring.is_some() {
            let _ = reply.send(Err(RingError::AlreadyRinging));
            return;
        }
        let accepted = self.now();
        {
            // Phase Starting and a cleared abort flag in one critical section: a stop is ordered
            // strictly before (ignored, the phase was Idle) or after (aborts) this start.
            let mut inner = self.shared.lock();
            inner.phase = Phase::Starting;
            inner.abort = false;
            inner.abort_reason = None;
        }
        self.shared.changed.notify_all();
        self.notify(RingPhase::Starting);
        self.committed = false;
        let result = self.setup(request, accepted);
        let result = match result {
            Ok(started) => Ok(started),
            Err(error) => {
                self.abandon_start(&error);
                Err(error)
            }
        };
        let _ = reply.send(result);
    }

    /// Between every setup step: an abort, the closing latch or the start deadline.
    fn guard(&self, accepted: ClockTime) -> Result<(), RingError> {
        if self.shared.is_closing() || self.shared.lock().abort {
            return Err(RingError::Aborted);
        }
        let limit = plus(accepted, Duration::from_millis(START_DEADLINE_MS));
        if self.now() > limit {
            return Err(if self.committed {
                RingError::StartFailed
            } else {
                RingError::AudioUnavailable
            });
        }
        Ok(())
    }

    fn setup(
        &mut self,
        request: RingRequest,
        accepted: ClockTime,
    ) -> Result<RingStarted, RingError> {
        let deadline = plus(accepted, request.duration());
        self.retry_pending()?;
        self.guard(accepted)?;
        let default = self.sink.default_sink().map_err(|e| map_audio(&e))?;
        self.guard(accepted)?;
        let all = self.sink.list_sinks().unwrap_or_default();
        self.guard(accepted)?;
        let (chosen, output) = choose_sink(&default, &all);
        let snapshot = self.sink.snapshot(&chosen).map_err(|e| map_audio(&e))?;
        self.guard(accepted)?;
        let record = RestoreRecord {
            backend: self.sink.backend(),
            sink_name: chosen.id.clone(),
            level: snapshot.level.clone(),
            muted: snapshot.muted,
            saved_unix_s: unix_now(),
        };
        self.restore
            .persist(&record)
            .map_err(|_| RingError::AudioUnavailable)?;
        // Commit point: from here a restore is owed on every path.
        self.held = Some(snapshot);
        self.committed = true;
        self.guard(accepted)?;
        self.sink
            .force_level(&chosen, request.volume_percent())
            .map_err(|_| RingError::StartFailed)?;
        self.guard(accepted)?;
        let playback = self
            .sink
            .start_playback(&chosen, Tone::new())
            .map_err(|_| RingError::StartFailed)?;
        self.playback = Some(playback);
        // Last check, inside the critical section that sets Ringing: a stop is either before it
        // (the abort flag is seen here) or after it (queued for the ring loop).
        {
            let mut inner = self.shared.lock();
            if inner.abort || self.shared.is_closing() {
                return Err(RingError::Aborted);
            }
            inner.phase = Phase::Ringing { deadline };
            inner.output = Some(output);
            inner.abort = false;
            inner.abort_reason = None;
        }
        self.shared.changed.notify_all();
        let now = self.now();
        self.ring = Some(Ring {
            chosen,
            volume_percent: request.volume_percent(),
            deadline,
            next_tick: plus(now, Duration::from_millis(REASSERT_INTERVAL_MS)),
            restarts: 0,
        });
        self.notify(RingPhase::Ringing {
            remaining: deadline.0.saturating_sub(now.0),
        });
        Ok(RingStarted {
            output,
            volume_percent: request.volume_percent(),
            duration: request.duration(),
        })
    }

    /// A restore still owed from an earlier ring (or a kept recovery file) is retried once
    /// before anything is changed; the owed snapshot is never overwritten.
    fn retry_pending(&mut self) -> Result<(), RingError> {
        if self.held.is_none() {
            self.adopt_leftover_file();
        }
        let Some(owed) = self.held.clone() else {
            return Ok(());
        };
        match self.sink.resolve(&owed.sink.id) {
            Ok(info) => {
                let snapshot = SinkSnapshot { sink: info, ..owed };
                if self.sink.restore(&snapshot).is_ok() {
                    self.finish_restore();
                    Ok(())
                } else {
                    Err(RingError::RestorePending)
                }
            }
            Err(AudioError::Gone | AudioError::BadOutput) => {
                // The output no longer exists: there is nothing left to restore.
                self.finish_restore();
                Ok(())
            }
            Err(_) => Err(RingError::RestorePending),
        }
    }

    /// A valid restore file without an in-memory snapshot (a recovery that kept it).
    fn adopt_leftover_file(&mut self) {
        let Ok(Some(record)) = self.restore.load(unix_now()) else {
            return;
        };
        self.sink.prefer_backend(record.backend);
        if let Ok(info) = self.sink.resolve(&record.sink_name) {
            self.held = Some(SinkSnapshot {
                sink: info,
                level: record.level,
                muted: record.muted,
            });
            self.shared.lock().restore_pending = true;
        }
    }

    fn finish_restore(&mut self) {
        self.restore.clear();
        self.held = None;
        self.shared.lock().restore_pending = false;
    }

    /// Cleanup of a start that did not reach Ringing.
    fn abandon_start(&mut self, error: &RingError) {
        if self.committed {
            let reason = match error {
                RingError::Aborted => self
                    .shared
                    .lock()
                    .abort_reason
                    .unwrap_or(EndReason::Shutdown),
                _ => EndReason::StartFailed,
            };
            self.begin_ending(reason);
            if let Some(mut playback) = self.playback.take() {
                playback.stop();
            }
            self.restore_held();
        } else {
            if let Some(mut playback) = self.playback.take() {
                playback.stop();
            }
        }
        self.committed = false;
        self.shared.set_phase(Phase::Idle);
        self.notify(RingPhase::Idle);
    }

    // ---- ring loop --------------------------------------------------------------------------

    fn tick(&mut self) {
        let Some(ring) = self.ring.as_mut() else {
            return;
        };
        // A clock jump of several intervals runs one read-back per missed interval.
        ring.next_tick = plus(ring.next_tick, Duration::from_millis(REASSERT_INTERVAL_MS));
        let chosen = ring.chosen.clone();
        let volume = ring.volume_percent;
        let alive = self.playback.as_mut().is_some_and(|p| p.is_alive());
        if !alive {
            if self.shared.ending_requested() {
                return;
            }
            let restarts = self.ring.as_ref().map_or(0, |r| r.restarts);
            if restarts >= PLAYBACK_RESTARTS {
                self.end(EndReason::PlaybackFailed);
                return;
            }
            if let Some(ring) = self.ring.as_mut() {
                ring.restarts = ring.restarts.saturating_add(1);
            }
            if let Some(mut dead) = self.playback.take() {
                dead.stop();
            }
            // A failed restart is counted by the restart budget and retried at the next tick.
            self.playback = self.sink.start_playback(&chosen, Tone::new()).ok();
        }
        if self.shared.ending_requested() {
            return;
        }
        if let Ok((level, muted)) = self.sink.read_level(&chosen) {
            if !level_matches(&level, muted, volume) {
                // A failure is counted, not fatal: the ring keeps going.
                let _ = self.sink.force_level(&chosen, volume);
            }
        }
    }

    /// Enters `Stopping(reason)` and records the end (the cooldown anchor).
    fn begin_ending(&mut self, reason: EndReason) {
        let now = self.now();
        {
            let mut inner = self.shared.lock();
            inner.phase = Phase::Stopping(reason);
            inner.abort = false;
            inner.abort_reason = None;
            inner.output = None;
            inner.last_end = Some(now);
        }
        self.shared.changed.notify_all();
        self.notify(RingPhase::Stopping(reason));
    }

    /// The stop sequence: silence first, then the restore, then Idle.
    fn end(&mut self, reason: EndReason) {
        self.begin_ending(reason);
        self.ring = None;
        if let Some(mut playback) = self.playback.take() {
            playback.stop();
        }
        self.restore_held();
        self.committed = false;
        self.shared.set_phase(Phase::Idle);
        self.notify(RingPhase::Idle);
    }

    /// Restores the owed snapshot with bounded retries; a failure keeps the record and the
    /// snapshot so the next start refuses with `RestorePending`.
    fn restore_held(&mut self) {
        let Some(snapshot) = self.held.clone() else {
            return;
        };
        let started = self.now();
        for attempt in 0..RESTORE_ATTEMPTS {
            if self.sink.restore(&snapshot).is_ok() {
                self.finish_restore();
                return;
            }
            let last = attempt.saturating_add(1) >= RESTORE_ATTEMPTS;
            let spent = self.now().0.saturating_sub(started.0);
            let budget = Duration::from_millis(STOP_DEADLINE_MS);
            let wait = Duration::from_millis(RESTORE_RETRY_MS);
            if last || spent.saturating_add(wait) > budget {
                break;
            }
            self.sleep_on_clock(wait);
        }
        tracing::warn!("previous audio level not restored; the next ring retries first");
        self.shared.lock().restore_pending = true;
    }

    /// Last net of the thread: silence, then one best-effort restore.
    fn finish(&mut self) {
        if let Some(mut playback) = self.playback.take() {
            playback.stop();
        }
        if let Some(snapshot) = self.held.clone() {
            if self.sink.restore(&snapshot).is_ok() {
                self.finish_restore();
            }
        }
    }
}

fn worker_main<S: AudioSink>(mut worker: Worker<S>) {
    let outcome = catch_unwind(AssertUnwindSafe(|| worker.event_loop()));
    if outcome.is_err() {
        tracing::warn!("ring supervisor stopped after an internal error");
    }
    let _ = catch_unwind(AssertUnwindSafe(|| worker.finish()));
    worker.shared.mark_closed();
}

// ---------------------------------------------------------------------------------------------
// The public handle
// ---------------------------------------------------------------------------------------------

/// The ring supervisor: one thread that owns the sink and the restore guarantee.
pub struct RingSupervisor {
    shared: Arc<Shared>,
    handle: Mutex<Option<JoinHandle<()>>>,
    thread_id: Option<ThreadId>,
}

impl std::fmt::Debug for RingSupervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingSupervisor").finish_non_exhaustive()
    }
}

impl RingSupervisor {
    #[must_use]
    pub fn spawn<S: AudioSink>(
        sink: S,
        observer: Box<dyn RingObserver>,
        restore: RestoreFile,
    ) -> Self {
        Self::spawn_with_clock(sink, observer, restore, Arc::new(SystemClock))
    }

    #[must_use]
    pub fn spawn_with_clock<S: AudioSink>(
        sink: S,
        observer: Box<dyn RingObserver>,
        restore: RestoreFile,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                queue: VecDeque::new(),
                phase: Phase::Idle,
                abort: false,
                abort_reason: None,
                output: None,
                last_end: None,
                probe: None,
                probe_active: false,
                probe_waiters: Vec::new(),
                restore_pending: false,
                closed: false,
            }),
            changed: Condvar::new(),
            signal: Signal::default(),
            closing: AtomicBool::new(false),
            clock,
        });
        let worker = Worker {
            sink,
            observer,
            restore,
            shared: Arc::clone(&shared),
            playback: None,
            held: None,
            committed: false,
            ring: None,
        };
        let spawned = std::thread::Builder::new()
            .name("soos-ring".to_string())
            .spawn(move || worker_main(worker));
        match spawned {
            Ok(handle) => Self {
                shared,
                thread_id: Some(handle.thread().id()),
                handle: Mutex::new(Some(handle)),
            },
            Err(_) => {
                shared.mark_closed();
                Self {
                    shared,
                    handle: Mutex::new(None),
                    thread_id: None,
                }
            }
        }
    }

    fn push(&self, command: Command) -> Result<(), RingError> {
        let mut inner = self.shared.lock();
        if inner.closed || self.shared.is_closing() {
            return Err(RingError::SupervisorGone);
        }
        inner.queue.push_back(command);
        drop(inner);
        self.shared.signal.raise();
        Ok(())
    }
}

impl RingControl for RingSupervisor {
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError> {
        let (reply, answer) = mpsc::channel();
        {
            let inner = self.shared.lock();
            if inner.closed || self.shared.is_closing() {
                return Err(RingError::SupervisorGone);
            }
            match inner.phase {
                Phase::Starting | Phase::Stopping(_) => return Err(RingError::Busy),
                Phase::Ringing { .. } => return Err(RingError::AlreadyRinging),
                Phase::Idle => {}
            }
        }
        let claim = Arc::new(AtomicU8::new(CLAIM_PENDING));
        self.push(Command::Start {
            request,
            reply,
            claim: Arc::clone(&claim),
        })?;
        let bound = Duration::from_millis(START_DEADLINE_MS + STOP_DEADLINE_MS + 500);
        match answer.recv_timeout(bound) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RingError::SupervisorGone),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Abandon the queued start first: if the supervisor has not claimed it, it
                // never runs (the answer below is then final).
                if claim
                    .compare_exchange(
                        CLAIM_PENDING,
                        CLAIM_ABANDONED,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    )
                    .is_ok()
                {
                    return Err(RingError::AudioUnavailable);
                }
                // The supervisor already began it: its setup is bounded, wait for the answer
                // and never leave a ring the caller no longer knows about.
                if let Ok(result) = answer.recv_timeout(bound) {
                    return result;
                }
                self.stop(EndReason::StartFailed);
                Err(RingError::AudioUnavailable)
            }
        }
    }

    fn stop(&self, reason: EndReason) {
        let mut inner = self.shared.lock();
        match inner.phase {
            Phase::Starting => {
                inner.abort = true;
                inner.abort_reason.get_or_insert(reason);
            }
            Phase::Ringing { .. } => {
                if !inner.closed {
                    inner.queue.push_back(Command::Stop(reason));
                }
            }
            Phase::Idle | Phase::Stopping(_) => return,
        }
        drop(inner);
        self.shared.signal.raise();
    }

    fn phase(&self) -> RingPhase {
        let inner = self.shared.lock();
        self.shared.public_phase(&inner)
    }

    fn since_last_end(&self) -> Option<Duration> {
        let inner = self.shared.lock();
        inner
            .last_end
            .map(|at| self.shared.clock.now().0.saturating_sub(at.0))
    }

    fn current_output(&self) -> Result<Option<RingOutput>, RingError> {
        let (reply, answer) = mpsc::channel();
        {
            let mut inner = self.shared.lock();
            if inner.closed || self.shared.is_closing() {
                return Err(RingError::SupervisorGone);
            }
            match inner.phase {
                Phase::Starting | Phase::Stopping(_) => return Ok(None),
                Phase::Ringing { .. } => return Ok(inner.output),
                Phase::Idle => {
                    if let Some((at, output)) = inner.probe {
                        let age = self.shared.clock.now().0.saturating_sub(at.0);
                        if age < Duration::from_millis(OUTPUT_PROBE_CACHE_MS) {
                            return Ok(Some(output));
                        }
                    }
                }
            }
            // At most one probe is queued or running; later callers wait for its answer.
            inner.probe_waiters.push(reply);
            if !inner.probe_active {
                inner.probe_active = true;
                inner.queue.push_back(Command::Probe);
            }
        }
        self.shared.signal.raise();
        match answer.recv_timeout(Duration::from_millis(OUTPUT_PROBE_DEADLINE_MS)) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RingError::SupervisorGone),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
        }
    }

    fn restore_pending(&self) -> bool {
        self.shared.lock().restore_pending
    }

    fn shutdown(&self, deadline: Duration) -> bool {
        self.shared.closing.store(true, Ordering::SeqCst);
        {
            let mut inner = self.shared.lock();
            if matches!(inner.phase, Phase::Starting) {
                inner.abort = true;
                inner.abort_reason.get_or_insert(EndReason::Shutdown);
            }
            if !inner.closed {
                inner.queue.push_back(Command::Shutdown);
            }
        }
        self.shared.signal.raise();
        let started = Instant::now();
        let mut inner = self.shared.lock();
        loop {
            if matches!(inner.phase, Phase::Idle) {
                return !inner.restore_pending;
            }
            let Some(left) = deadline.checked_sub(started.elapsed()) else {
                return false;
            };
            if left.is_zero() {
                return false;
            }
            inner = self
                .shared
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for RingSupervisor {
    fn drop(&mut self) {
        if self.thread_id == Some(std::thread::current().id()) {
            // Dropped on the supervisor thread itself: never wait for oneself.
            self.shared.closing.store(true, Ordering::SeqCst);
            return;
        }
        self.shared.closing.store(true, Ordering::SeqCst);
        {
            let mut inner = self.shared.lock();
            if matches!(inner.phase, Phase::Starting) {
                inner.abort = true;
                inner.abort_reason.get_or_insert(EndReason::Shutdown);
            }
            if !inner.closed {
                inner.queue.push_back(Command::Shutdown);
            }
        }
        self.shared.signal.raise();
        let started = Instant::now();
        let bound = Duration::from_millis(DROP_JOIN_MS);
        let mut inner = self.shared.lock();
        while !inner.closed {
            let Some(left) = bound.checked_sub(started.elapsed()) else {
                break;
            };
            inner = self
                .shared
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let exited = inner.closed;
        drop(inner);
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let (true, Some(handle)) = (exited, handle) {
            // The thread already marked itself closed: this join is immediate. A thread that
            // missed the bound is detached instead of waited for.
            let _ = handle.join();
        }
    }
}
