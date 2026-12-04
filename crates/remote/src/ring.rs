//! Find-my-PC ring of `soos-remote` (GitHub #678, spec `AI/architect_spec_remote_ring.md`
//! sections 6 to 8): the rate gate, the runtime handed to the server, the fixed vocabulary of the
//! answers and the pure mapping of a ring error to an HTTP status.
//!
//! The route handlers and the session watcher live in `server/ring_handlers.rs` (they need the
//! private server state); nothing here names a device, a sink, a tool or a volume of the audio
//! server: the phone is told one of two output words, never more.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant as StdInstant};

use serde_json::{json, Value};
use soos_ring::{
    RingControl, RingError, RingOutput, RingPhase, DEFAULT_DURATION_S, DEFAULT_VOLUME_PERCENT,
    MAX_DURATION_S, MAX_VOLUME_PERCENT, MIN_DURATION_S, MIN_VOLUME_PERCENT, STOP_DEADLINE_MS,
};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::{MAX_RINGS_PER_HOUR, RING_COOLDOWN_MS, RING_HOURLY_WINDOW_S, RING_SESSION_CHECK_MS};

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

/// Why the gate refuses a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateRefusal {
    /// Within `RING_COOLDOWN_MS` of the previous end; seconds to wait, rounded up.
    Cooldown { retry_after_s: u64 },
    /// `MAX_RINGS_PER_HOUR` starts inside the sliding hour.
    HourlyCap,
}

/// Cooldown and hourly cap (spec section 7); explicit times, never a wall clock.
#[derive(Debug, Default)]
pub struct RingGate {
    starts: Mutex<VecDeque<Instant>>,
}

/// Whole seconds in `d`, rounded up.
fn ceil_secs(d: Duration) -> u64 {
    d.as_secs().saturating_add(u64::from(d.subsec_nanos() > 0))
}

impl RingGate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops the starts that left the sliding window.
    fn prune(starts: &mut VecDeque<Instant>, now: Instant) {
        let window = Duration::from_secs(RING_HOURLY_WINDOW_S);
        while starts
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= window)
        {
            starts.pop_front();
        }
    }

    /// Refuses a start inside the cooldown of `since_last_end` or over the hourly cap. Never
    /// records anything: a refusal burns no budget.
    pub fn check(
        &self,
        now: Instant,
        since_last_end: Option<Duration>,
    ) -> Result<(), GateRefusal> {
        let cooldown = Duration::from_millis(RING_COOLDOWN_MS);
        if let Some(since) = since_last_end {
            if since < cooldown {
                return Err(GateRefusal::Cooldown {
                    retry_after_s: ceil_secs(cooldown.saturating_sub(since)),
                });
            }
        }
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        Self::prune(&mut starts, now);
        if starts.len() >= MAX_RINGS_PER_HOUR {
            return Err(GateRefusal::HourlyCap);
        }
        Ok(())
    }

    /// Counts one accepted start (only `Ok(RingStarted)` calls this); the history never grows
    /// past the cap.
    pub fn record_start(&self, now: Instant) {
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        Self::prune(&mut starts, now);
        starts.push_back(now);
        while starts.len() > MAX_RINGS_PER_HOUR {
            starts.pop_front();
        }
    }
}

/// The ring as the server holds it: the supervisor handle, the gate, the start serialiser and
/// the one session watcher.
pub struct RingRuntime {
    control: Arc<dyn RingControl>,
    settings: RingSettings,
    gate: RingGate,
    /// Held across the gate re-check and the start, so two valid starts cannot both pass a
    /// cooldown that the first one's end creates (audit constraint 21).
    start_lock: tokio::sync::Mutex<()>,
    watcher: Mutex<Option<AbortHandle>>,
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
            gate: RingGate::new(),
            start_lock: tokio::sync::Mutex::new(()),
            watcher: Mutex::new(None),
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
    pub fn gate(&self) -> &RingGate {
        &self.gate
    }

    #[must_use]
    pub fn start_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.start_lock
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

/// The body of a gate refusal.
#[must_use]
pub fn gate_refusal_body(refusal: GateRefusal) -> (u16, Value) {
    match refusal {
        GateRefusal::Cooldown { retry_after_s } => (
            429,
            json!({"result": "ring_cooldown", "retry_after_s": retry_after_s}),
        ),
        GateRefusal::HourlyCap => (429, json!({"result": "ring_hourly_cap"})),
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
/// a stop is in flight; `cooldown_s` is the whole seconds left of the cooldown, rounded up.
#[must_use]
pub fn status_document(
    enabled: bool,
    phase: RingPhase,
    output: Option<RingOutput>,
    since_last_end: Option<Duration>,
) -> Value {
    let (state, remaining) = match phase {
        RingPhase::Idle => ("idle", None),
        RingPhase::Starting => ("starting", None),
        RingPhase::Ringing { remaining } => ("ringing", Some(ceil_secs(remaining))),
        RingPhase::Stopping(_) => ("stopping", None),
    };
    let cooldown = Duration::from_millis(RING_COOLDOWN_MS);
    let cooldown_s = match (phase, since_last_end) {
        (RingPhase::Idle, Some(since)) => ceil_secs(cooldown.saturating_sub(since)),
        _ => 0,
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
        "cooldown_s": cooldown_s,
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
