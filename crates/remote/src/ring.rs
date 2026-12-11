//! Find-my-PC ring of `soos-remote` (GitHub #678, spec `AI/architect_spec_remote_ring.md`
//! sections 6 to 8; GitHub #739 removed its cooldown and hourly cap): the runtime handed to the server, the fixed vocabulary of the
//! answers and the pure mapping of a ring error to an HTTP status.
//!
//! The route handlers and the session watcher live in `server/ring_handlers.rs` (they need the
//! private server state); nothing here names a device, a sink, a tool or a volume of the audio
//! server: the phone is told one of two output words, never more.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant as StdInstant};

use serde_json::{json, Value};
use soos_ring::{
    RingControl, RingError, RingOutput, RingPhase, DEFAULT_DURATION_S, DEFAULT_VOLUME_PERCENT,
    MAX_DURATION_S, MAX_VOLUME_PERCENT, MIN_DURATION_S, MIN_VOLUME_PERCENT, STOP_DEADLINE_MS,
};
use tokio::task::AbortHandle;

use crate::RING_SESSION_CHECK_MS;

/// Wiring of the ring in `ServerState::with_ring`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingSettings {
    /// Interval of the unlock-edge watcher (default [`RING_SESSION_CHECK_MS`]).
    pub watch_interval: Duration,
}

impl Default for RingSettings {
    fn default() -> Self {
        Self {
            watch_interval: Duration::from_millis(RING_SESSION_CHECK_MS),
        }
    }
}

/// Whole seconds in `d`, rounded up.
pub(crate) fn ceil_secs(d: Duration) -> u64 {
    d.as_secs().saturating_add(u64::from(d.subsec_nanos() > 0))
}

/// Who started the ring that plays (GitHub #743, spec §1b.6): changed only under
/// [`RingRuntime::start_lock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingOwner {
    /// A find-my-PC start from the phone.
    Find,
    /// The intruder alarm.
    Intruder,
}

/// The ring as the server holds it: the supervisor handle, the start serialiser and the one
/// session watcher.
pub struct RingRuntime {
    control: Arc<dyn RingControl>,
    settings: RingSettings,
    /// Held across the busy re-check and the start, so two valid starts in flight resolve to one
    /// ring and one `409` (audit constraint 21 of #678; the cooldown it once guarded is gone, #739).
    start_lock: tokio::sync::Mutex<()>,
    watcher: Mutex<Option<AbortHandle>>,
    /// Who started the ring that plays (GitHub #743); set and cleared under `start_lock`,
    /// except the compare-then-clear of a find watcher on exit.
    owner: Mutex<Option<RingOwner>>,
}

impl std::fmt::Debug for RingRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingRuntime").finish_non_exhaustive()
    }
}

impl RingRuntime {
    #[must_use]
    pub fn new(settings: RingSettings, control: Arc<dyn RingControl>) -> Self {
        Self {
            control,
            settings,
            start_lock: tokio::sync::Mutex::new(()),
            watcher: Mutex::new(None),
            owner: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn control(&self) -> &Arc<dyn RingControl> {
        &self.control
    }

    #[must_use]
    pub fn settings(&self) -> RingSettings {
        self.settings
    }

    #[must_use]
    pub fn start_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.start_lock
    }

    /// Sets the owner of the ring (call under [`RingRuntime::start_lock`]).
    pub fn set_owner(&self, owner: Option<RingOwner>) {
        *self.owner.lock().unwrap_or_else(PoisonError::into_inner) = owner;
    }

    /// Clears the owner only while it is still `owner` (compare-then-clear): a stale clear
    /// never removes someone else's ring.
    pub fn clear_owner_if(&self, owner: RingOwner) {
        let mut held = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        if *held == Some(owner) {
            *held = None;
        }
    }

    /// The owner of the ring, if any.
    #[must_use]
    pub fn owner(&self) -> Option<RingOwner> {
        *self.owner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Remembers the watcher of the running ring (the previous one, if any, is aborted).
    pub fn set_watcher(&self, handle: AbortHandle) {
        let previous = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(handle);
        if let Some(previous) = previous {
            previous.abort();
        }
    }

    /// Aborts the watcher (shutdown).
    pub fn abort_watcher(&self) {
        let handle = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            handle.abort();
        }
    }
}

/// The wire word of an output: the whole vocabulary the phone ever sees.
#[must_use]
pub fn output_word(output: RingOutput) -> &'static str {
    match output {
        RingOutput::InternalSpeaker => "internal_speaker",
        RingOutput::DefaultOutput => "default_output",
    }
}

/// HTTP status and fixed `result` code of a refused start (spec 6.3).
#[must_use]
pub fn start_error_response(error: &RingError) -> (u16, &'static str) {
    match error {
        RingError::AlreadyRinging => (409, "already_ringing"),
        RingError::Busy => (409, "ring_busy"),
        RingError::NoAudioTool
        | RingError::NoDefaultSink
        | RingError::AudioUnavailable
        | RingError::SupervisorGone => (503, "audio_unavailable"),
        RingError::RestorePending => (503, "restore_pending"),
        RingError::StartFailed => (503, "ring_failed"),
        RingError::Aborted => (409, "ring_aborted"),
    }
}

/// The pre-check answer for a phase that cannot start a ring.
#[must_use]
pub fn busy_response(phase: RingPhase) -> Option<(u16, &'static str)> {
    match phase {
        RingPhase::Idle => None,
        RingPhase::Ringing { .. } => Some((409, "already_ringing")),
        RingPhase::Starting | RingPhase::Stopping(_) => Some((409, "ring_busy")),
    }
}

/// The `GET /api/ring` document (spec 6.3). `output` is `None` when unknown or while a start or
/// a stop is in flight. There is no wait between rings (GitHub #739).
#[must_use]
pub fn status_document(enabled: bool, phase: RingPhase, output: Option<RingOutput>) -> Value {
    let (state, remaining) = match phase {
        RingPhase::Idle => ("idle", None),
        RingPhase::Starting => ("starting", None),
        RingPhase::Ringing { remaining } => ("ringing", Some(ceil_secs(remaining))),
        RingPhase::Stopping(_) => ("stopping", None),
    };
    json!({
        "enabled": enabled,
        "reachable": enabled,
        "state": state,
        "remaining_s": remaining,
        "min_volume_percent": MIN_VOLUME_PERCENT,
        "max_volume_percent": MAX_VOLUME_PERCENT,
        "default_volume_percent": DEFAULT_VOLUME_PERCENT,
        "min_duration_s": MIN_DURATION_S,
        "max_duration_s": MAX_DURATION_S,
        "default_duration_s": DEFAULT_DURATION_S,
        "output": output.map(output_word),
    })
}

/// Blocking: asks the ring to stop, then waits (real time, at most `STOP_DEADLINE_MS`) for the
/// supervisor to be idle. `true` when the previous volume is back.
#[must_use]
pub fn stop_and_wait(control: &dyn RingControl) -> bool {
    control.stop(soos_ring::EndReason::Stopped);
    let started = StdInstant::now();
    let bound = Duration::from_millis(STOP_DEADLINE_MS);
    while control.phase() != RingPhase::Idle {
        if started.elapsed() >= bound {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    !control.restore_pending()
}
