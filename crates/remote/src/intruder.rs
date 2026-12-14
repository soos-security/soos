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
//! Every state change is serialized by one async transition lock (spec §1c.2): the engine's
//! tick and attempt hold it for their whole body, and the phone API
//! ([`IntruderRuntime::set_armed_from_phone`]) holds it across its re-read, decision, write,
//! step and stop, so the engine never audits a transition a route made. Lock order is always
//! the transition lock, then the ring's `start_lock`.
//!
//! Nothing here logs a path, an account, a typed text, a volume or a device.

use std::collections::VecDeque;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soos_intruder::alarm_signal::{write_alarm_signal, AlarmSignal, ALARM_SIGNAL_REFRESH_MS};
use soos_intruder::{
    effective_threshold, read_state, read_threshold, write_state, write_threshold, Action,
    ArmSource, ArmedState, EffectiveThreshold, FailureOutcome, IgnoreReason, Input,
    IntruderMachine, LockObservation, Phase, StopCause, Threshold, ThresholdSource,
    ALARM_DURATION_S, ALARM_VOLUME_PERCENT, THRESHOLD_FILE_NAME,
};
use soos_ring::{EndReason, RingError, RingPhase, RingRequest};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{interval, sleep, timeout, Instant, MissedTickBehavior};
use tracing::debug;

use crate::alerts::{Attempt, LiveAttemptSink};
use crate::audit;
use crate::journal::SourceClass;
use crate::push::{AlarmNotice, PushRuntime};
use crate::ring::{stop_and_wait, RingOwner, RingRuntime};
use crate::server::AuditGate;
use crate::{
    ENGINE_PANIC_LIMIT, ENGINE_PANIC_WINDOW_MS, INTRUDER_ATTEMPT_CHANNEL,
    INTRUDER_ENGINE_RESTART_MS, INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS,
    INTRUDER_ROUTE_LOCK_WAIT_MS, INTRUDER_TICK_MS,
};

/// The test hook of `ServerState::with_intruder_engine_probe`, called at every engine tick.
pub(crate) type EngineProbe = Arc<dyn Fn() + Send + Sync>;

/// Something that flashes while the alarm says so (spec §2.3 and §2b.4; PR 2: the signal
/// file; PR 3 may add more). The flash starts when the alarm fires and lasts until a disarm,
/// an observed unlock, session loss, the kill switch or a service stop.
pub(crate) trait AlarmLight: Send + Sync + 'static {
    /// The flash began at `since_unix_ms` (wall clock). Must not block beyond a bounded local
    /// write; never panics.
    fn show(&self, since_unix_ms: u64);
    /// A heartbeat while the flash lasts (spec §2b.4): `since_unix_ms` is the `show` time,
    /// `now_unix_ms` the wall clock of this refresh. The default body does nothing, so the
    /// recording doubles keep counting only `show` and `clear`.
    fn refresh(&self, since_unix_ms: u64, now_unix_ms: u64) {
        let _ = (since_unix_ms, now_unix_ms);
    }
    /// The flash ended (any end path, start-up, shutdown).
    fn clear(&self);
}

/// The production light (spec §2.3): `write_alarm_signal` in the validated runtime directory;
/// a write error gives one rate-gated `intruder alarm light failed` line and never changes the
/// alarm.
pub(crate) struct FileLight {
    dir: PathBuf,
    uid: u32,
    failed_gate: AuditGate,
}

impl FileLight {
    /// A light writing `dir/ALARM_SIGNAL_FILE_NAME` owned by `uid`.
    pub(crate) fn new(dir: PathBuf, uid: u32) -> Self {
        Self {
            dir,
            uid,
            failed_gate: AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS),
        }
    }

    /// One synchronous, bounded write (auditor constraint C11, C8 of part 2b): at most 135
    /// bytes, no fsync, no retry. A failure gives one rate-gated fixed line and never changes the alarm.
    fn write(&self, signal: &AlarmSignal) {
        if write_alarm_signal(&self.dir, self.uid, signal).is_err() && self.failed_gate.pass() {
            audit::intruder_alarm_light_failed();
        }
    }
}

impl AlarmLight for FileLight {
    fn show(&self, since_unix_ms: u64) {
        self.write(&AlarmSignal::flashing(since_unix_ms, since_unix_ms));
    }

    fn refresh(&self, since_unix_ms: u64, now_unix_ms: u64) {
        self.write(&AlarmSignal::flashing(since_unix_ms, now_unix_ms));
    }

    fn clear(&self) {
        self.write(&AlarmSignal::idle());
    }
}

/// What the light shows, kept under one mutex (spec §2.3, Revision 7b; §2b.4): the flash
/// start (`since`, ms), the last heartbeat (ms) and the closed flag of the server exit, so no
/// code can read `closed` without the guard.
#[derive(Debug, Default)]
struct LightState {
    /// The `since` of the shown flash; `None` when not shown.
    shown: Option<u64>,
    /// Wall clock of the last `show` or `refresh`, unix ms.
    refreshed_ms: u64,
    closed: bool,
}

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
    /// The lights should flash (spec §2b.4); the status says `flashing` only without
    /// `engine_failed`.
    pub(crate) flashing: bool,
    pub(crate) engine_failed: bool,
    pub(crate) state_unreadable: bool,
    pub(crate) ring: Option<Arc<RingRuntime>>,
}

/// What a phone arm or disarm did (spec §1c.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhoneArmOutcome {
    /// The file says armed and the machine is armed.
    Armed,
    /// Already armed under the lock; nothing written.
    AlreadyArmed,
    /// The file says disarmed and the machine is disarmed; `stopped` when an alarm ring was
    /// asked to stop, `restored` when the previous volume is back (`true` when nothing stopped).
    Disarmed { stopped: bool, restored: bool },
    /// Already disarmed under the lock; nothing written.
    AlreadyDisarmed,
    /// `write_state` failed; machine and file unchanged.
    NotSaved,
    /// No state path, or the transition lock was not obtained within
    /// `INTRUDER_ROUTE_LOCK_WAIT_MS`; nothing changed.
    Unavailable,
}

/// The runtime of the alarm, shared by the engine, the status route and the phone routes.
pub(crate) struct IntruderRuntime {
    /// `intruder_alarm_threshold` of `remote.toml` (read at start-up) and the phone-set
    /// threshold file next to the state file (GitHub #839).
    config_threshold: Threshold,
    threshold_path: Option<PathBuf>,
    threshold_unreadable: AtomicBool,
    machine: Mutex<IntruderMachine>,
    /// Serializes every state change (spec §1c.2; auditor constraint C1 of part 1c): taken only
    /// at the top of `on_tick`, `on_attempt`, `set_armed_from_phone` and
    /// `set_threshold_from_phone`; never reentered.
    transition: tokio::sync::Mutex<()>,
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
    /// The alarm light (spec §2.3); `None` without a runtime directory.
    light: Option<Arc<dyn AlarmLight>>,
    /// The light state (spec §2.3, Revision 7b). Lock order: `light_shown`, then `machine`,
    /// then the ring owner (auditor constraint C7).
    light_shown: Mutex<LightState>,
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
    /// The alarm light (spec §2.3).
    pub(crate) light: Option<Arc<dyn AlarmLight>>,
}

impl IntruderRuntime {
    /// A disarmed runtime; the first engine tick reads the state file (the threshold file is
    /// read here). The light is cleared once, unconditionally (start-up crash recovery).
    pub(crate) fn new(wiring: IntruderWiring) -> Self {
        let threshold_path = wiring
            .state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join(THRESHOLD_FILE_NAME));
        let runtime = Self {
            config_threshold: wiring.threshold,
            threshold_path,
            threshold_unreadable: AtomicBool::new(false),
            machine: Mutex::new(IntruderMachine::new(wiring.threshold, false, wiring.now_us)),
            transition: tokio::sync::Mutex::new(()),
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
            light: wiring.light,
            light_shown: Mutex::new(LightState::default()),
        };
        runtime.sync_threshold(false);
        if let Some(light) = runtime.light.as_ref() {
            light.clear();
        }
        runtime
    }

    /// The light state; a poisoned mutex is recovered.
    fn light_state(&self) -> MutexGuard<'_, LightState> {
        self.light_shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The one sync point of the light (spec §2.3, §2b.4): `desired` is the machine's
    /// `flashing()` flag; `show(now_ms)` when the flash begins, `refresh(since, now_ms)` every
    /// `ALARM_SIGNAL_REFRESH_MS` (or at once after a backward clock step) while it lasts, and
    /// `clear()` plus the `flash ended` line when it ends; nothing once closed. At most one
    /// light call per sync, under the `light_shown` mutex. Never called while a machine guard
    /// is alive (auditor constraint C7).
    fn sync_light(&self, now_us: u64) {
        let Some(light) = self.light.as_ref() else {
            return;
        };
        let mut state = self.light_state();
        if state.closed {
            return;
        }
        // Computed under the guard, so a stale `desired` can never write a late `show`.
        let desired = self.machine().flashing();
        let now_ms = now_us.saturating_div(1000);
        match (desired, state.shown) {
            (true, None) => {
                state.shown = Some(now_ms);
                state.refreshed_ms = now_ms;
                light.show(now_ms);
            }
            (true, Some(since)) => {
                let due = now_ms >= state.refreshed_ms.saturating_add(ALARM_SIGNAL_REFRESH_MS)
                    || now_ms < state.refreshed_ms;
                if due {
                    // No retry: a failed write expires at the readers' TTL (fail-off).
                    state.refreshed_ms = now_ms;
                    light.refresh(since, now_ms);
                }
            }
            (false, Some(_)) => {
                state.shown = None;
                light.clear();
                audit::intruder_alarm_flash_ended();
            }
            (false, None) => {}
        }
    }

    /// The server exit (spec §2.3): under the `light_shown` mutex, sets `closed` and calls
    /// `clear()` unconditionally (auditor constraint C10). Never takes the transition lock.
    pub(crate) fn clear_light_final(&self) {
        let mut state = self.light_state();
        state.closed = true;
        state.shown = None;
        if let Some(light) = self.light.as_ref() {
            light.clear();
        }
    }

    /// The engine's terminal paths (shutdown, `engine_failed`; auditor constraint C9): the
    /// machine may still say `Ringing` or flashing there, so the light is closed for good and cleared,
    /// once; a no-op when already closed.
    fn close_light(&self) {
        let mut state = self.light_state();
        if state.closed {
            return;
        }
        state.closed = true;
        state.shown = None;
        if let Some(light) = self.light.as_ref() {
            light.clear();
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
            threshold: machine.threshold(),
            kill_switch: machine.kill_switch(),
            lock_state_not_reported: machine.lock_state_not_reported(),
            flashing: machine.flashing(),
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

    /// Applies the threshold file (bounded synchronous read like `read_armed`, rule D-1) to
    /// the machine, never an action (D-4); WARN once per unreadable transition.
    fn sync_threshold(&self, audit_change: bool) -> EffectiveThreshold {
        let file = match self.threshold_path.as_deref() {
            Some(path) => read_threshold(path, self.file_owner_uid).map(|r| r.map(|(_, t)| t)),
            None => Ok(None),
        };
        let effective = effective_threshold(self.config_threshold, file);
        let unreadable = effective.file_unreadable;
        if !self.threshold_unreadable.swap(unreadable, Ordering::SeqCst) && unreadable {
            audit::intruder_alarm_threshold_unreadable();
        }
        if self.machine().set_threshold(effective.threshold) && audit_change {
            audit::intruder_alarm_threshold_changed(effective.source, effective.threshold.get());
        }
        effective
    }

    /// One engine tick (spec §1b.6 "Tick").
    async fn on_tick<H: IntruderHost>(&self, host: &H) {
        let _transition = self.transition.lock().await;
        if let Some(probe) = &self.probe {
            probe();
        }
        let now_us = host.now_us();
        let mono_ms = self.mono_ms();
        let mut actions = Vec::new();
        self.sync_file(now_us, mono_ms, &mut actions);
        self.sync_threshold(true);
        let kill_switch = host.kill_switch_engaged();
        let poll = {
            let mut machine = self.machine();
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
        self.sync_light(host.now_us());
    }

    /// The file-sync step shared by the tick and the phone API (R4b-4; auditor constraint C4
    /// of part 1c): reads the state file and steps `Arm` or `Disarm`. When `armed()` flips, a
    /// readable file gives its `source=pc|phone` line, and a missing or unreadable file (which
    /// can only disarm) gives `intruder alarm disarmed source=file` (F-3), once per transition.
    fn sync_file(&self, now_us: u64, mono_ms: u64, actions: &mut Vec<Action>) {
        let file = self.read_armed();
        let mut machine = self.machine();
        let was_armed = machine.armed();
        let input = match file {
            Some(state) if state.armed => Input::Arm { now_us, mono_ms },
            _ => Input::Disarm,
        };
        collect(actions, machine.step(input));
        if machine.armed() != was_armed {
            match file {
                Some(state) => audit_arm_change(machine.armed(), state.by),
                None => audit::intruder_alarm_disarmed_by_file(),
            }
        }
    }

    /// One live lock-screen attempt (spec §1b.6 "Inputs"); the light is synced on every
    /// return, still under the transition lock (auditor constraint C8).
    async fn on_attempt<H: IntruderHost>(&self, host: &H, attempt: Attempt) {
        let _transition = self.transition.lock().await;
        self.attempt_locked(host, attempt).await;
        self.sync_light(host.now_us());
    }

    /// The body of [`Self::on_attempt`], under the transition lock.
    async fn attempt_locked<H: IntruderHost>(&self, host: &H, attempt: Attempt) {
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
        if busy {
            // One ring at a time (Q5): whatever plays or is still stopping (a find ring, or our
            // own alarm ring after a disarm and a re-arm within a tick) is stopped and waited
            // for, bounded by `STOP_DEADLINE_MS` (F-2: the trigger is never skipped).
            if owner == Some(RingOwner::Find) {
                ring.abort_watcher();
            }
            let stopping = Arc::clone(&control);
            let _ = tokio::task::spawn_blocking(move || stop_and_wait(stopping.as_ref())).await;
            if let Some(previous) = owner {
                ring.clear_owner_if(previous);
            }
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
                ring.clear_owner_if(RingOwner::Intruder);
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

    /// The phone arm or disarm (spec §1c.2), serialized with the engine by the transition
    /// lock; `now_us` from the server clock. Waits at most `INTRUDER_ROUTE_LOCK_WAIT_MS` for
    /// the lock, re-reads the state file under it (R4b-4), decides, writes the file on the
    /// blocking pool, then steps the machine; a disarm stops an alarm ring and waits for it.
    pub(crate) async fn set_armed_from_phone(&self, armed: bool, now_us: u64) -> PhoneArmOutcome {
        let wait = Duration::from_millis(INTRUDER_ROUTE_LOCK_WAIT_MS);
        let Ok(_transition) = timeout(wait, self.transition.lock()).await else {
            return PhoneArmOutcome::Unavailable;
        };
        let Some(path) = self.state_path.clone() else {
            return PhoneArmOutcome::Unavailable;
        };
        let outcome = self.set_armed_locked(path, armed, now_us).await;
        self.sync_light(now_us);
        outcome
    }

    /// The phone threshold change (GitHub #839, §4.2), serialized like the arm: `Ok(true)` set
    /// (written, a corrupt file repaired, then applied); `Ok(false)` unchanged, only for a
    /// readable phone file holding `threshold`; `Err` the fixed `503` word, nothing changed.
    pub(crate) async fn set_threshold_from_phone(
        &self,
        threshold: Threshold,
        now_us: u64,
    ) -> Result<bool, &'static str> {
        let wait = Duration::from_millis(INTRUDER_ROUTE_LOCK_WAIT_MS);
        let Ok(_transition) = timeout(wait, self.transition.lock()).await else {
            return Err("unavailable");
        };
        let Some(path) = self.threshold_path.clone() else {
            return Err("unavailable");
        };
        let mut outside = Vec::new();
        self.sync_file(now_us, self.mono_ms(), &mut outside);
        self.apply_outside(outside).await;
        let current = self.sync_threshold(true);
        let outcome = if current.source == ThresholdSource::Phone && current.threshold == threshold
        {
            Ok(false)
        } else {
            let (uid, now_ms) = (self.file_owner_uid, now_us.saturating_div(1000));
            let saved = tokio::task::spawn_blocking(move || {
                write_threshold(&path, uid, threshold, ArmSource::Phone, now_ms)
            })
            .await;
            if matches!(saved, Ok(Ok(()))) {
                self.machine().set_threshold(threshold);
                Ok(true)
            } else {
                debug!("intruder alarm threshold not saved");
                Err("state_not_saved")
            }
        };
        self.sync_light(now_us);
        outcome
    }

    /// The body of [`Self::set_armed_from_phone`], under the transition lock.
    async fn set_armed_locked(&self, path: PathBuf, armed: bool, now_us: u64) -> PhoneArmOutcome {
        let mut outside = Vec::new();
        self.sync_file(now_us, self.mono_ms(), &mut outside);
        self.apply_outside(outside).await;
        let currently = self.machine().armed();
        if armed && currently {
            return PhoneArmOutcome::AlreadyArmed;
        }
        if !armed && !currently {
            return PhoneArmOutcome::AlreadyDisarmed;
        }
        let uid = self.file_owner_uid;
        let now_ms = now_us.saturating_div(1000);
        let saved = tokio::task::spawn_blocking(move || {
            write_state(&path, uid, armed, ArmSource::Phone, now_ms)
        })
        .await;
        if !matches!(saved, Ok(Ok(()))) {
            debug!("intruder alarm state not saved");
            return PhoneArmOutcome::NotSaved;
        }
        let step = {
            let mut machine = self.machine();
            if armed {
                let mono_ms = self.mono_ms();
                machine.step(Input::Arm { now_us, mono_ms })
            } else {
                machine.step(Input::Disarm)
            }
        };
        let mut stopped = false;
        let mut restored = true;
        if let Some(action) = step.action {
            match action {
                Action::StopRing(StopCause::Disarmed) => {
                    (stopped, restored) = self.stop_and_wait_owned(now_us).await;
                }
                Action::StopRing(cause) => {
                    if self.stop_owned(end_reason(cause)).await {
                        audit::intruder_alarm_ring_ended();
                    }
                }
                // Arm and Disarm never fire the alarm (machine transition table §1b.5).
                Action::StartRing => {}
            }
        }
        if armed {
            PhoneArmOutcome::Armed
        } else {
            PhoneArmOutcome::Disarmed { stopped, restored }
        }
    }

    /// The actions of a state-file change found by the phone API's re-read: the same
    /// non-waiting stop as the engine's `apply` (an `Arm` or `Disarm` never fires the alarm).
    async fn apply_outside(&self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::StopRing(cause) => {
                    if self.stop_owned(end_reason(cause)).await {
                        audit::intruder_alarm_ring_ended();
                    }
                }
                Action::StartRing => {}
            }
        }
    }

    /// The waiting stop of a phone disarm (spec §1c.2 step 6; auditor constraint C6): under
    /// `start_lock`, an alarm ring (never a find ring) is stopped and waited for on the
    /// blocking pool, its owner cleared, and the machine fed `RingEnded`. Returns
    /// `(stopped, restored)`; `restored` is `true` when nothing was stopped.
    async fn stop_and_wait_owned(&self, now_us: u64) -> (bool, bool) {
        let Some(ring) = self.ring.as_ref() else {
            return (false, true);
        };
        let (stopped, restored) = {
            let _serial = ring.start_lock().lock().await;
            let control = Arc::clone(ring.control());
            let ours = ring.owner() == Some(RingOwner::Intruder);
            let outcome = if ours && control.phase() != RingPhase::Idle {
                let restored = tokio::task::spawn_blocking(move || stop_and_wait(control.as_ref()))
                    .await
                    .unwrap_or(false);
                (true, restored)
            } else {
                (false, true)
            };
            ring.clear_owner_if(RingOwner::Intruder);
            outcome
        };
        let _ = self.machine().step(Input::RingEnded { now_us });
        if stopped {
            audit::intruder_alarm_ring_ended();
        }
        (stopped, restored)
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
                    runtime.close_light();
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
    runtime.close_light();
}

#[cfg(test)]
mod light_tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Contractual unit tests utilize direct assertions, unwrap, and indexing"
    )]
    //! The closed flag of the alarm light (GitHub #743, spec §2.3 and §2.6 tests 8(h'') and
    //! 8(h'''); Revision 7b; matrix ITA27). `sync_light` and `clear_light_final` are private
    //! to the crate, so these two contracts are unit tests: the integration test of 8(h''')
    //! through `serve` is only a smoke test.

    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::PathBuf;
    use std::sync::{Arc, Barrier, Mutex};
    use std::time::Duration;

    use soos_intruder::{write_state, ArmSource, Input, Phase, Threshold, STATE_FILE_NAME};
    use soos_ring::{
        EndReason, RingControl, RingError, RingOutput, RingPhase, RingRequest, RingStarted,
    };
    use tokio::sync::mpsc;

    use super::{AlarmLight, IntruderRuntime, IntruderWiring, PhoneArmOutcome};
    use crate::ring::{RingOwner, RingRuntime, RingSettings};

    /// Wall clock of the scenario, unix µs.
    const T0: u64 = 1_765_450_000_000_000;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Call {
        Show(u64),
        Clear,
    }

    /// A light that records every call.
    #[derive(Default)]
    struct Recording(Mutex<Vec<Call>>);

    impl Recording {
        fn calls(&self) -> Vec<Call> {
            self.0.lock().unwrap().clone()
        }
    }

    impl AlarmLight for Recording {
        fn show(&self, started_unix_ms: u64) {
            self.0.lock().unwrap().push(Call::Show(started_unix_ms));
        }

        fn clear(&self) {
            self.0.lock().unwrap().push(Call::Clear);
        }
    }

    /// A ring that always plays.
    struct Playing;

    impl RingControl for Playing {
        fn start(&self, request: RingRequest) -> Result<RingStarted, RingError> {
            Ok(RingStarted {
                output: RingOutput::DefaultOutput,
                volume_percent: request.volume_percent(),
                duration: request.duration(),
            })
        }

        fn stop(&self, _reason: EndReason) {}

        fn phase(&self) -> RingPhase {
            RingPhase::Ringing {
                remaining: Duration::from_secs(30),
            }
        }

        fn since_last_end(&self) -> Option<Duration> {
            None
        }

        fn current_output(&self) -> Result<Option<RingOutput>, RingError> {
            Ok(Some(RingOutput::DefaultOutput))
        }

        fn shutdown(&self, _deadline: Duration) -> bool {
            true
        }
    }

    /// An armed runtime whose machine is `Ringing` and whose ring is owned by the intruder
    /// alarm: `desired` of §2.3 is true. No sync ran yet.
    fn ringing_runtime(
        light: &Arc<Recording>,
        state_path: Option<PathBuf>,
        uid: u32,
    ) -> IntruderRuntime {
        let ring = Arc::new(RingRuntime::new(RingSettings::default(), Arc::new(Playing)));
        ring.set_owner(Some(RingOwner::Intruder));
        let (_sender, attempts) = mpsc::channel(1);
        let shared: Arc<dyn AlarmLight> = Arc::clone(light) as Arc<dyn AlarmLight>;
        let runtime = IntruderRuntime::new(IntruderWiring {
            threshold: Threshold::new(1).unwrap(),
            state_path,
            file_owner_uid: uid,
            ring: Some(ring),
            push: None,
            attempts,
            probe: None,
            now_us: T0,
            light: Some(shared),
        });
        {
            let mut machine = runtime.machine();
            let _ = machine.step(Input::Arm {
                now_us: T0,
                mono_ms: 0,
            });
            let _ = machine.step(Input::Lock {
                locked: true,
                now_us: T0,
            });
            let _ = machine.step(Input::LockScreenFailure {
                at_us: T0 + 1_000_000,
                now_us: T0 + 1_000_000,
                mono_ms: 1_000,
            });
            let _ = machine.step(Input::RingStarted);
            assert_eq!(machine.phase(), Phase::Ringing, "scenario precondition");
        }
        runtime
    }

    /// ITA27 (test 8(h''), Revision 6): after `clear_light_final()`, with the machine still
    /// `Ringing` and the ring owned by the alarm, a phone `already_armed` request (it ends
    /// with `sync_light`) records no `show`: only the start-up clear and the final clear.
    #[tokio::test]
    async fn test_ita27_closed_light_never_shows_after_the_final_clear() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let uid = std::fs::metadata(dir.path()).unwrap().uid();
        let path = dir.path().join(STATE_FILE_NAME);
        write_state(&path, uid, true, ArmSource::Pc, 1_700_000_000_000).unwrap();
        let light = Arc::new(Recording::default());
        let runtime = ringing_runtime(&light, Some(path), uid);
        assert_eq!(light.calls(), vec![Call::Clear], "the start-up clear");

        runtime.clear_light_final();
        let outcome = runtime.set_armed_from_phone(true, T0 + 2_000_000).await;
        assert_eq!(outcome, PhoneArmOutcome::AlreadyArmed);
        assert_eq!(
            light.calls(),
            vec![Call::Clear, Call::Clear],
            "start-up clear, final clear, and never a show once closed"
        );
    }

    /// ITA27 (test 8(h'''), Revision 7b): `sync_light` and `clear_light_final` released
    /// together through a two-thread barrier; whatever the order, the light ends cleared and
    /// shows at most once; a later sync shows nothing.
    #[test]
    fn test_ita27_final_clear_wins_the_race_with_sync_light() {
        for round in 0..200 {
            let light = Arc::new(Recording::default());
            let runtime = Arc::new(ringing_runtime(&light, None, 0));
            let barrier = Arc::new(Barrier::new(2));
            let syncing = {
                let runtime = Arc::clone(&runtime);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    runtime.sync_light(T0 + 2_000_000);
                })
            };
            let closing = {
                let runtime = Arc::clone(&runtime);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    runtime.clear_light_final();
                })
            };
            syncing.join().unwrap();
            closing.join().unwrap();
            let calls = light.calls();
            assert_eq!(
                calls.first(),
                Some(&Call::Clear),
                "round {round}: the start-up clear: {calls:?}"
            );
            assert_eq!(
                calls.last(),
                Some(&Call::Clear),
                "round {round}: the light ends cleared: {calls:?}"
            );
            assert!(
                calls.len() >= 2,
                "round {round}: the final clear is recorded: {calls:?}"
            );
            let shows: Vec<&Call> = calls
                .iter()
                .filter(|c| matches!(c, Call::Show(_)))
                .collect();
            assert!(shows.len() <= 1, "round {round}: {calls:?}");
            for show in shows {
                assert_eq!(*show, Call::Show(T0 / 1000 + 2_000), "round {round}");
            }
            runtime.sync_light(T0 + 3_000_000);
            assert_eq!(
                light.calls(),
                calls,
                "round {round}: nothing after the final clear"
            );
        }
    }
}
