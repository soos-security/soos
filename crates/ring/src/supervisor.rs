//! Supervisor thread, clock seam and control trait (spec section 3.5). Red stub: the
//! supervisor refuses every start; `Signal` and the manual clock are complete test seams.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::request::RingRequest;
use crate::restore_file::RestoreFile;
use crate::sink::{AudioSink, RingOutput};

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

#[allow(
    dead_code,
    reason = "used by the supervisor loop implemented in Phase 4"
)]
impl Signal {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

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
    /// `true` when `signal` was raised, `false` once `timeout` of THIS clock's time elapsed.
    fn wait_signal(&self, signal: &Signal, timeout: Duration) -> bool;
}

/// `Instant`-based production clock. Red stub: time never moves, nothing is ever signalled.
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> ClockTime {
        ClockTime(Duration::ZERO)
    }

    fn wait_signal(&self, _signal: &Signal, _timeout: Duration) -> bool {
        false
    }
}

/// Virtual clock of the tests: time moves only through [`ManualClock::advance`].
#[cfg(feature = "mock-audio")]
#[derive(Debug, Default)]
pub struct ManualClock {
    now: Mutex<Duration>,
    condvar: Condvar,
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

    fn current(&self) -> Duration {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(feature = "mock-audio")]
impl Clock for ManualClock {
    fn now(&self) -> ClockTime {
        ClockTime(self.current())
    }

    fn wait_signal(&self, signal: &Signal, timeout: Duration) -> bool {
        let start = self.current();
        let target = start.saturating_add(timeout);
        loop {
            if signal.take() {
                return true;
            }
            if self.current() >= target {
                return false;
            }
            // Re-check in 5 ms real-time slices (spec 3.5).
            signal.wait_real(Duration::from_millis(5));
        }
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
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError>;
    fn stop(&self, reason: EndReason);
    fn phase(&self) -> RingPhase;
    fn since_last_end(&self) -> Option<Duration>;
    fn current_output(&self) -> Result<Option<RingOutput>, RingError>;
    fn shutdown(&self, deadline: Duration) -> bool;
}

/// Red stub: no thread, every start answers `SupervisorGone`.
#[derive(Debug)]
pub struct RingSupervisor {
    _private: (),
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
        _sink: S,
        _observer: Box<dyn RingObserver>,
        _restore: RestoreFile,
        _clock: Arc<dyn Clock>,
    ) -> Self {
        Self { _private: () }
    }
}

impl RingControl for RingSupervisor {
    fn start(&self, _request: RingRequest) -> Result<RingStarted, RingError> {
        Err(RingError::SupervisorGone)
    }

    fn stop(&self, _reason: EndReason) {}

    fn phase(&self) -> RingPhase {
        RingPhase::Idle
    }

    fn since_last_end(&self) -> Option<Duration> {
        None
    }

    fn current_output(&self) -> Result<Option<RingOutput>, RingError> {
        Ok(None)
    }

    fn shutdown(&self, _deadline: Duration) -> bool {
        false
    }
}
