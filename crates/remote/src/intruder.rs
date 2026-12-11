//! Intruder alarm engine of `soos-remote` (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.6): the runtime that feeds the pure
//! [`soos_intruder::IntruderMachine`] from the failed-password alerts, the armed-state file,
//! the kill switch and logind, and that starts and stops the ring.
//!
//! The only passkey-free ring start of the companion lives here, reachable only from the
//! journal: a live lock-screen attempt goes through the intruder sink of the alerts runtime
//! ([`attempt_channel`]) to the engine, the machine returns `StartRing`, and the private
//! [`IntruderRuntime::trigger`] starts the ring at `ALARM_VOLUME_PERCENT` for
//! `ALARM_DURATION_S`. The sender of the attempt channel lives only in that sink.
//!
//! The engine runs outside the supervised task set of `serve`: a wrapper restarts it after a
//! panic and gives up after `ENGINE_PANIC_LIMIT` panics within `ENGINE_PANIC_WINDOW_MS`
//! (status reason `engine_failed`); it never ends `serve`. Every state that must survive a
//! panic (the machine, the attempt receiver, the monotonic epoch, the audit gates) lives in
//! [`IntruderRuntime`].
//!
//! Nothing here logs a path, an account, a typed text, a volume or a device.

use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soos_intruder::{
    read_state, Action, ArmSource, ArmedState, FailureOutcome, IgnoreReason, Input,
    IntruderMachine, LockObservation, Phase, StopCause, Threshold, ALARM_DURATION_S,
    ALARM_VOLUME_PERCENT,
};
use soos_ring::{EndReason, RingError, RingPhase, RingRequest};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{interval, sleep, Instant, MissedTickBehavior};
use tracing::debug;

use crate::alerts::{Attempt, LiveAttemptSink};
use crate::audit;
use crate::journal::SourceClass;
use crate::push::{AlarmNotice, PushRuntime};
use crate::ring::{stop_and_wait, RingOwner, RingRuntime};
use crate::server::AuditGate;
use crate::{
    ENGINE_PANIC_LIMIT, ENGINE_PANIC_WINDOW_MS, INTRUDER_ATTEMPT_CHANNEL,
    INTRUDER_ENGINE_RESTART_MS, INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS, INTRUDER_TICK_MS,
};

/// The test hook of `ServerState::with_intruder_engine_probe`, called at every engine tick.
pub(crate) type EngineProbe = Arc<dyn Fn() + Send + Sync>;

/// One fresh logind observation of the owner's session.
pub(crate) enum LockRead {
    /// The session's `LockedHint`.
    Locked(bool),
    /// The read failed; the previous observation is kept.
    Failed,
    /// No owner session.
    SessionGone,
}

/// What the engine needs from the server (implemented by the server state).
pub(crate) trait IntruderHost: Send + Sync + 'static {
    /// Wall clock in unix µs (the injected clock of the server, the clock of the journal times).
    fn now_us(&self) -> u64;
    /// Whether the kill switch is engaged (an unreadable flag counts as engaged).
    fn kill_switch_engaged(&self) -> bool;
    /// One bounded fresh logind read.
    fn read_lock(&self) -> impl Future<Output = LockRead> + Send;
    /// Raised to `true` at shutdown.
    fn closing(&self) -> watch::Receiver<bool>;
}

/// The intruder sink of the alerts runtime and the receiving end of its bounded channel: the
/// sink forwards lock-screen attempts (both kinds) with `try_send` only, and a full or closed
/// channel drops the attempt with one rate-gated audit line.
pub(crate) fn attempt_channel() -> (LiveAttemptSink, mpsc::Receiver<Attempt>) {
    let (sender, receiver) = mpsc::channel(INTRUDER_ATTEMPT_CHANNEL);
    let gate = AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS);
    let sink: LiveAttemptSink = Arc::new(move |attempt: Attempt| {
        if attempt.class != SourceClass::LockScreen {
            return;
        }
        if sender.try_send(attempt).is_err() && gate.pass() {
            audit::intruder_alarm_attempt_dropped();
        }
    });
    (sink, receiver)
}

/// The machine state as the status route sees it (a snapshot; no I/O).
#[derive(Debug, Clone)]
pub(crate) struct IntruderSnapshot {
    pub(crate) armed: bool,
    pub(crate) phase: Phase,
    pub(crate) count: u8,
    pub(crate) threshold: Threshold,
    pub(crate) kill_switch: bool,
    pub(crate) lock_state_not_reported: bool,
    pub(crate) engine_failed: bool,
    pub(crate) state_unreadable: bool,
    pub(crate) ring: Option<Arc<RingRuntime>>,
}

/// The runtime of the alarm, shared by the engine and the status route.
pub(crate) struct IntruderRuntime {
    threshold: Threshold,
    machine: Mutex<IntruderMachine>,
    state_path: Option<PathBuf>,
    file_owner_uid: u32,
    ring: Option<Arc<RingRuntime>>,
    push: Option<Arc<PushRuntime>>,
    attempts: tokio::sync::Mutex<mpsc::Receiver<Attempt>>,
    /// Origin of `mono_ms`: fixed once, so a restarted engine keeps a monotonic clock.
    epoch: Instant,
    engine_failed: AtomicBool,
    state_unreadable: AtomicBool,
    not_reported_gate: AuditGate,
    restarted_gate: AuditGate,
    probe: Option<EngineProbe>,
}

impl std::fmt::Debug for IntruderRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntruderRuntime").finish_non_exhaustive()
    }
}

/// Everything [`IntruderRuntime::new`] needs.
pub(crate) struct IntruderWiring {
    pub(crate) threshold: Threshold,
    pub(crate) state_path: Option<PathBuf>,
    pub(crate) file_owner_uid: u32,
    pub(crate) ring: Option<Arc<RingRuntime>>,
    pub(crate) push: Option<Arc<PushRuntime>>,
    pub(crate) attempts: mpsc::Receiver<Attempt>,
    pub(crate) probe: Option<EngineProbe>,
    pub(crate) now_us: u64,
}

impl IntruderRuntime {
    /// A disarmed runtime; the first engine tick reads the state file.
    pub(crate) fn new(wiring: IntruderWiring) -> Self {
        Self {
            threshold: wiring.threshold,
            machine: Mutex::new(IntruderMachine::new(wiring.threshold, false, wiring.now_us)),
            state_path: wiring.state_path,
            file_owner_uid: wiring.file_owner_uid,
            ring: wiring.ring,
            push: wiring.push,
            attempts: tokio::sync::Mutex::new(wiring.attempts),
            epoch: Instant::now(),
            engine_failed: AtomicBool::new(false),
            state_unreadable: AtomicBool::new(false),
            not_reported_gate: AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS),
            restarted_gate: AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS),
            probe: wiring.probe,
        }
    }

    /// The machine; a poisoned mutex (a panic in a step) is recovered.
    fn machine(&self) -> MutexGuard<'_, IntruderMachine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The status snapshot (read-only).
    pub(crate) fn snapshot(&self) -> IntruderSnapshot {
        let machine = self.machine();
        IntruderSnapshot {
            armed: machine.armed(),
            phase: machine.phase(),
            count: machine.count(),
            threshold: self.threshold,
            kill_switch: machine.kill_switch(),
            lock_state_not_reported: machine.lock_state_not_reported(),
            engine_failed: self.engine_failed.load(Ordering::SeqCst),
            state_unreadable: self.state_unreadable.load(Ordering::SeqCst),
            ring: self.ring.clone(),
        }
    }

    /// Milliseconds since the runtime epoch (tokio clock: monotonic, suspend excluded).
    fn mono_ms(&self) -> u64 {
        u64::try_from(
            Instant::now()
                .saturating_duration_since(self.epoch)
                .as_millis(),
        )
        .unwrap_or(u64::MAX)
    }

    /// Reads the state file (every tick, auditor constraint C6); `None` when missing or
    /// unreadable. The unreadable state is recorded and audited once per transition.
    fn read_armed(&self) -> Option<ArmedState> {
        let result = match self.state_path.as_deref() {
            Some(path) => read_state(path, self.file_owner_uid).map(|read| read.map(|(s, _)| s)),
            None => Err(soos_intruder::StateFileError::Io),
        };
        let unreadable = result.is_err();
        let was = self.state_unreadable.swap(unreadable, Ordering::SeqCst);
        if unreadable && !was {
            audit::intruder_alarm_state_unreadable();
        }
        result.ok().flatten()
    }

    /// One engine tick (spec §1b.6 "Tick").
    async fn on_tick<H: IntruderHost>(&self, host: &H) {
        if let Some(probe) = &self.probe {
            probe();
        }
        let file = self.read_armed();
        let kill_switch = host.kill_switch_engaged();
        let now_us = host.now_us();
        let mono_ms = self.mono_ms();
        let mut actions = Vec::new();
        let poll = {
            let mut machine = self.machine();
            let was_armed = machine.armed();
            let input = match file {
                Some(state) if state.armed => Input::Arm { now_us, mono_ms },
                _ => Input::Disarm,
            };
            collect(&mut actions, machine.step(input));
            if machine.armed() != was_armed {
                if let Some(state) = file {
                    audit_arm_change(machine.armed(), state.by);
                }
            }
            collect(
                &mut actions,
                machine.step(Input::KillSwitch {
                    engaged: kill_switch,
                    now_us,
                }),
            );
            collect(&mut actions, machine.step(Input::Tick { mono_ms }));
            machine.needs_lock_polling()
        };
        if poll {
            let read = host.read_lock().await;
            let now_us = host.now_us();
            collect(&mut actions, self.machine().step(lock_input(read, now_us)));
        }
        self.apply(host, actions).await;
        self.detect_ring_end(host.now_us()).await;
    }

    /// One live lock-screen attempt (spec §1b.6 "Inputs").
    async fn on_attempt<H: IntruderHost>(&self, host: &H, attempt: Attempt) {
        let kill_switch = host.kill_switch_engaged();
        let now_us = host.now_us();
        let mut actions = Vec::new();
        let read_needed = {
            let mut machine = self.machine();
            if !machine.armed() {
                return;
            }
            collect(
                &mut actions,
                machine.step(Input::KillSwitch {
                    engaged: kill_switch,
                    now_us,
                }),
            );
            machine.lock() != LockObservation::Locked
        };
        if read_needed {
            let read = host.read_lock().await;
            let now_us = host.now_us();
            collect(&mut actions, self.machine().step(lock_input(read, now_us)));
        }
        let now_us = host.now_us();
        let mono_ms = self.mono_ms();
        {
            let mut machine = self.machine();
            let flagged = machine.lock_state_not_reported();
            let step = machine.step(Input::LockScreenFailure {
                at_us: attempt.at_us,
                now_us,
                mono_ms,
            });
            if step.failure == Some(FailureOutcome::Ignored(IgnoreReason::NotLocked))
                && !flagged
                && machine.lock_state_not_reported()
                && self.not_reported_gate.pass()
            {
                audit::intruder_alarm_lock_state_not_reported();
            }
            collect(&mut actions, step);
        }
        self.apply(host, actions).await;
    }

    /// Runs the actions of the machine, in order.
    async fn apply<H: IntruderHost>(&self, host: &H, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::StartRing => self.trigger(host).await,
                Action::StopRing(cause) => {
                    if self.stop_owned(end_reason(cause)).await {
                        audit::intruder_alarm_ring_ended();
                    }
                }
            }
        }
    }

    /// The only passkey-free ring start (spec §1b.6 "Trigger"; auditor constraints C1, C8).
    async fn trigger<H: IntruderHost>(&self, host: &H) {
        audit::intruder_alarm_triggered();
        let Some(ring) = self.ring.as_ref() else {
            self.start_failed(host.now_us());
            return;
        };
        let _serial = ring.start_lock().lock().await;
        let control = Arc::clone(ring.control());
        let owner = ring.owner();
        let busy = control.phase() != RingPhase::Idle;
        // An alarm ring of ours still stopping (a disarm and a re-arm within a tick) keeps its
        // owner whatever this start gives.
        let ours_still_playing = busy && owner == Some(RingOwner::Intruder);
        if busy && owner != Some(RingOwner::Intruder) {
            // One ring at a time (Q5): a find ring, playing or already stopping, gives way.
            ring.abort_watcher();
            let stopping = Arc::clone(&control);
            let _ = tokio::task::spawn_blocking(move || stop_and_wait(stopping.as_ref())).await;
            ring.clear_owner_if(RingOwner::Find);
            if owner == Some(RingOwner::Find) {
                audit::intruder_alarm_preempted_find_ring();
            }
        }
        if host.kill_switch_engaged() {
            // No ring of ours exists yet: the resulting stop is a no-op.
            let now_us = host.now_us();
            let _ = self.machine().step(Input::KillSwitch {
                engaged: true,
                now_us,
            });
            return;
        }
        // A find watcher left behind must never stop the alarm.
        ring.abort_watcher();
        ring.set_owner(Some(RingOwner::Intruder));
        let started =
            match RingRequest::new(u64::from(ALARM_VOLUME_PERCENT), u64::from(ALARM_DURATION_S)) {
                Ok(request) => {
                    let starting = Arc::clone(&control);
                    tokio::task::spawn_blocking(move || starting.start(request))
                        .await
                        .unwrap_or(Err(RingError::AudioUnavailable))
                        .map(|_| ())
                        .inspect_err(|error| debug!(?error, "alarm ring start refused"))
                }
                Err(_) => Err(RingError::StartFailed),
            };
        match started {
            Ok(()) => {
                let _ = self.machine().step(Input::RingStarted);
                audit::intruder_alarm_ring_started();
                self.note_push(AlarmNotice {
                    alarms: 1,
                    silent: 0,
                });
            }
            Err(_) => {
                if !ours_still_playing {
                    ring.clear_owner_if(RingOwner::Intruder);
                }
                self.start_failed(host.now_us());
            }
        }
    }

    /// The alarm fired but could not ring: re-arm, audit, silent push.
    fn start_failed(&self, now_us: u64) {
        let _ = self.machine().step(Input::RingStartFailed { now_us });
        audit::intruder_alarm_ring_failed();
        self.note_push(AlarmNotice {
            alarms: 0,
            silent: 1,
        });
    }

    fn note_push(&self, alarm: AlarmNotice) {
        if let Some(push) = self.push.as_ref() {
            push.note_alarm(alarm);
        }
    }

    /// Stops the ring only while the alarm owns it (under `start_lock`); `true` when a stop
    /// was asked. Never stops a find ring.
    async fn stop_owned(&self, reason: EndReason) -> bool {
        let Some(ring) = self.ring.as_ref() else {
            return false;
        };
        let _serial = ring.start_lock().lock().await;
        if ring.owner() != Some(RingOwner::Intruder) {
            return false;
        }
        let control = ring.control();
        if control.phase() == RingPhase::Idle {
            ring.clear_owner_if(RingOwner::Intruder);
            return false;
        }
        control.stop(reason);
        true
    }

    /// Ring-end detection (F10, R5): while the machine is Triggered or Ringing, the ring ended
    /// when the alarm no longer owns it or the supervisor is idle. An idle alarm ring loses
    /// its owner (compare-then-clear, under `start_lock`).
    async fn detect_ring_end(&self, now_us: u64) {
        let Some(ring) = self.ring.as_ref() else {
            return;
        };
        let in_flight = self.machine().phase() != Phase::Watching;
        if !in_flight && ring.owner() != Some(RingOwner::Intruder) {
            return;
        }
        let ended = {
            let _serial = ring.start_lock().lock().await;
            let owner = ring.owner();
            let idle = ring.control().phase() == RingPhase::Idle;
            if owner == Some(RingOwner::Intruder) && idle {
                ring.clear_owner_if(RingOwner::Intruder);
            }
            owner != Some(RingOwner::Intruder) || idle
        };
        if in_flight && ended {
            let mut machine = self.machine();
            let was = machine.phase();
            let _ = machine.step(Input::RingEnded { now_us });
            if was == Phase::Ringing && machine.phase() == Phase::Watching {
                audit::intruder_alarm_ring_ended();
            }
        }
    }
}

/// Collects the action of a step.
fn collect(actions: &mut Vec<Action>, step: soos_intruder::Step) {
    if let Some(action) = step.action {
        actions.push(action);
    }
}

/// The machine input of a logind read.
fn lock_input(read: LockRead, now_us: u64) -> Input {
    match read {
        LockRead::Locked(locked) => Input::Lock { locked, now_us },
        LockRead::Failed => Input::LockReadFailed,
        LockRead::SessionGone => Input::SessionGone { now_us },
    }
}

/// The ring end reason of a machine stop.
fn end_reason(cause: StopCause) -> EndReason {
    match cause {
        StopCause::Unlocked => EndReason::Unlocked,
        StopCause::Disarmed => EndReason::Stopped,
        StopCause::KillSwitch => EndReason::KillSwitch,
        StopCause::SessionGone => EndReason::SessionGone,
    }
}

fn audit_arm_change(armed: bool, by: ArmSource) {
    if armed {
        audit::intruder_alarm_armed(by);
    } else {
        audit::intruder_alarm_disarmed(by);
    }
}

/// Aborts the engine task when the wrapper is dropped or aborted (shutdown).
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Spawns the engine wrapper (auditor constraint C12): restarts the engine after a panic,
/// gives up after `ENGINE_PANIC_LIMIT` panics within `ENGINE_PANIC_WINDOW_MS`, never ends
/// `serve`, and returns when `closing` is raised.
pub(crate) fn spawn_engine<H: IntruderHost>(
    runtime: Arc<IntruderRuntime>,
    host: Arc<H>,
) -> JoinHandle<()> {
    tokio::spawn(supervise(runtime, host))
}

async fn supervise<H: IntruderHost>(runtime: Arc<IntruderRuntime>, host: Arc<H>) {
    let mut panics: VecDeque<Instant> = VecDeque::with_capacity(ENGINE_PANIC_LIMIT);
    let mut closing = host.closing();
    let window = Duration::from_millis(ENGINE_PANIC_WINDOW_MS);
    loop {
        let mut engine = AbortOnDrop(tokio::spawn(run_engine(
            Arc::clone(&runtime),
            Arc::clone(&host),
        )));
        let outcome = (&mut engine.0).await;
        match outcome {
            Ok(()) => return,
            Err(err) if err.is_panic() => {
                if panics.len() >= ENGINE_PANIC_LIMIT {
                    let _ = panics.pop_front();
                }
                panics.push_back(Instant::now());
                let span = match (panics.front(), panics.back()) {
                    (Some(oldest), Some(newest)) => newest.saturating_duration_since(*oldest),
                    _ => Duration::ZERO,
                };
                if panics.len() >= ENGINE_PANIC_LIMIT && span < window {
                    runtime.engine_failed.store(true, Ordering::SeqCst);
                    audit::intruder_alarm_engine_failed();
                    let _ = runtime.stop_owned(EndReason::Shutdown).await;
                    return;
                }
                if runtime.restarted_gate.pass() {
                    audit::intruder_alarm_engine_restarted();
                }
                tokio::select! {
                    () = sleep(Duration::from_millis(INTRUDER_ENGINE_RESTART_MS)) => {}
                    _ = closing.wait_for(|closed| *closed) => return,
                }
            }
            Err(_) => return,
        }
    }
}

/// The engine loop: ticks and attempts until `closing`; then an alarm ring is stopped.
async fn run_engine<H: IntruderHost>(runtime: Arc<IntruderRuntime>, host: Arc<H>) {
    let mut attempts = runtime.attempts.lock().await;
    let mut closing = host.closing();
    let mut tick = interval(Duration::from_millis(INTRUDER_TICK_MS));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut open = true;
    loop {
        if *closing.borrow() {
            break;
        }
        tokio::select! {
            biased;
            changed = closing.changed() => {
                if changed.is_err() || *closing.borrow() {
                    break;
                }
            }
            _ = tick.tick() => runtime.on_tick(host.as_ref()).await,
            attempt = attempts.recv(), if open => match attempt {
                Some(attempt) => runtime.on_attempt(host.as_ref(), attempt).await,
                None => open = false,
            },
        }
    }
    let _ = runtime.stop_owned(EndReason::Shutdown).await;
}
