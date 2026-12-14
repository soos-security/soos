//! The pure intruder alarm state machine (spec §1b.4, transition table §1b.5).
//!
//! Two clocks enter every input that needs time:
//! - `now_us`: wall time (unix µs), only to compare with journal times (`floor_us`);
//! - `mono_ms`: a monotonic reading (CLOCK_MONOTONIC, suspend excluded), only for the Q1
//!   expiry.
//!
//! The machine is pure and total: no I/O, no clock, no allocation, no panic.
//!
//! Threshold change (GitHub #839, D-4): in any state, `set_threshold(t)` stores `t`; while
//! Watching, a count at or above `t` becomes `t - 1`. It never yields an action: a change
//! never starts or stops a ring, and a lowered threshold already reached fires at the next
//! counted failure.

use crate::{Threshold, PARTIAL_COUNT_EXPIRY_MS};

/// What logind last said about the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockObservation {
    /// Nothing observed since arming or since the session went away.
    Unknown,
    /// `LockedHint` true.
    Locked,
    /// `LockedHint` false.
    Unlocked,
}

/// Where the alarm is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Counting lock-screen failures.
    Watching,
    /// Fired; the ring start is in flight.
    Triggered,
    /// The ring plays.
    Ringing,
}

/// Why a ring is stopped by the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopCause {
    /// An observed unlock.
    Unlocked,
    /// The alarm was disarmed.
    Disarmed,
    /// The kill switch was engaged.
    KillSwitch,
    /// The session went away.
    SessionGone,
}

/// Why a lock-screen failure was not counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    /// The alarm is disarmed.
    Disarmed,
    /// The session is not observed locked.
    NotLocked,
    /// The failure is at or before the floor (a late or replayed line).
    BeforeFloor,
    /// The kill switch is engaged.
    KillSwitch,
    /// A ring is already triggered or playing (D3).
    Busy,
}

/// What happened to one lock-screen failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutcome {
    /// Not counted.
    Ignored(IgnoreReason),
    /// Counted; the count after it.
    Counted {
        /// The partial count (below the threshold).
        count: u8,
    },
    /// The threshold was reached.
    Fired,
}

/// What the engine must do after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Start the alarm ring.
    StartRing,
    /// Stop the alarm ring.
    StopRing(StopCause),
}

/// The result of one [`IntruderMachine::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Step {
    /// At most one action.
    pub action: Option<Action>,
    /// Set iff the input was a lock-screen failure.
    pub failure: Option<FailureOutcome>,
    /// The partial count expired during this step (Q1).
    pub expired: bool,
}

/// One input of the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Arm (from the state file).
    Arm {
        /// Wall clock, unix µs.
        now_us: u64,
        /// Monotonic clock, ms.
        mono_ms: u64,
    },
    /// Disarm (from the state file).
    Disarm,
    /// A fresh logind observation.
    Lock {
        /// `LockedHint`.
        locked: bool,
        /// Wall clock, unix µs.
        now_us: u64,
    },
    /// The logind read failed (the previous observation is kept).
    LockReadFailed,
    /// The session is gone.
    SessionGone {
        /// Wall clock, unix µs.
        now_us: u64,
    },
    /// The kill switch state.
    KillSwitch {
        /// `/etc/soos/disabled` is present.
        engaged: bool,
        /// Wall clock, unix µs.
        now_us: u64,
    },
    /// A lock-screen failure from the journal.
    LockScreenFailure {
        /// Journal time of the attempt, unix µs.
        at_us: u64,
        /// Wall clock, unix µs.
        now_us: u64,
        /// Monotonic clock, ms.
        mono_ms: u64,
    },
    /// The engine tick.
    Tick {
        /// Monotonic clock, ms.
        mono_ms: u64,
    },
    /// The ring started.
    RingStarted,
    /// The ring could not start.
    RingStartFailed {
        /// Wall clock, unix µs.
        now_us: u64,
    },
    /// The ring ended (timeout, external stop or owner change).
    RingEnded {
        /// Wall clock, unix µs.
        now_us: u64,
    },
}

/// The intruder alarm state machine.
#[derive(Debug, Clone)]
pub struct IntruderMachine {
    armed: bool,
    threshold: Threshold,
    floor_us: u64,
    count: u8,
    last_counted_mono_ms: u64,
    lock: LockObservation,
    phase: Phase,
    kill_switch: bool,
    not_locked_seen: bool,
    /// The lights should flash: set when the alarm fires (siren or not), kept after the siren
    /// ends, cleared only by a disarm, an observed unlock, session loss or the kill switch
    /// (owner decision 2026-12-12, spec §2b.2).
    flashing: bool,
}

impl IntruderMachine {
    /// A machine with `threshold`, armed or not, its floor at `now_us`.
    #[must_use]
    pub fn new(threshold: Threshold, armed: bool, now_us: u64) -> Self {
        Self {
            armed,
            threshold,
            floor_us: now_us,
            count: 0,
            last_counted_mono_ms: 0,
            lock: LockObservation::Unknown,
            phase: Phase::Watching,
            kill_switch: false,
            not_locked_seen: false,
            flashing: false,
        }
    }

    /// Applies one input (spec §1b.5).
    pub fn step(&mut self, input: Input) -> Step {
        let mut step = Step::default();
        // Clock rule (wall): a backward wall clock lowers the floor. A lock-screen failure is
        // judged against the floor as it stands: its own `now_us` never moves the floor, so a
        // late line cannot pull the floor below itself (test 3); the engine feeds a wall
        // clock with every tick, which catches a backward step within one tick.
        if let Some(now_us) = input_now_us(input) {
            if now_us < self.floor_us {
                self.floor_us = now_us;
            }
        }
        // Expiry rule (Q1, monotonic), before any counting.
        if let Some(mono_ms) = input_mono_ms(input) {
            step.expired = self.expire(mono_ms);
        }
        match input {
            Input::Arm { now_us, mono_ms } => {
                if !self.armed {
                    self.armed = true;
                    self.count = 0;
                    self.floor_us = now_us;
                    self.lock = LockObservation::Unknown;
                    self.phase = Phase::Watching;
                    self.last_counted_mono_ms = mono_ms;
                    self.not_locked_seen = false;
                }
            }
            Input::Disarm => {
                if self.armed {
                    step.action = self.stop(StopCause::Disarmed);
                    self.armed = false;
                    self.count = 0;
                    self.phase = Phase::Watching;
                    self.not_locked_seen = false;
                    self.flashing = false;
                }
            }
            Input::KillSwitch { engaged, now_us } => {
                let was = self.kill_switch;
                self.kill_switch = engaged;
                if engaged {
                    self.count = 0;
                    step.action = self.stop(StopCause::KillSwitch);
                    self.phase = Phase::Watching;
                    self.flashing = false;
                } else if !engaged && was {
                    self.floor_us = now_us;
                }
            }
            Input::Lock { locked, now_us } => {
                if self.armed {
                    if locked {
                        self.lock = LockObservation::Locked;
                        self.not_locked_seen = false;
                    } else {
                        // An observed unlock (after a locked observation, or with a ring in
                        // flight) resets the count and moves the floor. A first "unlocked"
                        // read after Unknown is not an unlock edge: the count is already 0,
                        // and a failure judged right after it is NotLocked (F7), never
                        // BeforeFloor.
                        let edge =
                            self.lock == LockObservation::Locked || self.phase != Phase::Watching;
                        self.lock = LockObservation::Unlocked;
                        // An observed unlock ends the flash (owner decision 2026-12-12). While
                        // flashing the observation is always Locked, so this equals the edge
                        // rule; the unconditional form is the specified one.
                        self.flashing = false;
                        if edge {
                            self.count = 0;
                            self.floor_us = now_us;
                            step.action = self.stop(StopCause::Unlocked);
                            self.phase = Phase::Watching;
                        }
                    }
                }
            }
            Input::LockReadFailed | Input::Tick { .. } => {}
            Input::SessionGone { now_us } => {
                if self.armed {
                    self.lock = LockObservation::Unknown;
                    self.count = 0;
                    self.floor_us = now_us;
                    step.action = self.stop(StopCause::SessionGone);
                    self.phase = Phase::Watching;
                    self.flashing = false;
                }
            }
            Input::LockScreenFailure { at_us, mono_ms, .. } => {
                let (outcome, action) = self.failure(at_us, mono_ms);
                step.failure = Some(outcome);
                step.action = action;
            }
            Input::RingStarted => {
                if self.armed && self.phase == Phase::Triggered {
                    self.phase = Phase::Ringing;
                }
            }
            Input::RingStartFailed { now_us } => {
                if self.armed && self.phase == Phase::Triggered {
                    self.rearm(now_us);
                }
            }
            Input::RingEnded { now_us } => {
                if self.armed && self.phase == Phase::Ringing {
                    self.rearm(now_us);
                }
            }
        }
        step
    }

    /// The Q1 expiry: `true` when a partial count expired now.
    fn expire(&mut self, mono_ms: u64) -> bool {
        if self.count > 0
            && mono_ms.saturating_sub(self.last_counted_mono_ms) >= PARTIAL_COUNT_EXPIRY_MS
        {
            self.count = 0;
            true
        } else {
            false
        }
    }

    /// `StopRing(cause)` iff a ring is triggered or playing.
    fn stop(&self, cause: StopCause) -> Option<Action> {
        (self.phase != Phase::Watching).then_some(Action::StopRing(cause))
    }

    /// Back to Watching after a ring: count 0, floor at `now_us` (D3).
    fn rearm(&mut self, now_us: u64) {
        self.phase = Phase::Watching;
        self.count = 0;
        self.floor_us = now_us;
    }

    /// One lock-screen failure, after the shared rules.
    fn failure(&mut self, at_us: u64, mono_ms: u64) -> (FailureOutcome, Option<Action>) {
        if !self.armed {
            return (FailureOutcome::Ignored(IgnoreReason::Disarmed), None);
        }
        if self.phase != Phase::Watching {
            return (FailureOutcome::Ignored(IgnoreReason::Busy), None);
        }
        if self.kill_switch {
            return (FailureOutcome::Ignored(IgnoreReason::KillSwitch), None);
        }
        if at_us <= self.floor_us {
            return (FailureOutcome::Ignored(IgnoreReason::BeforeFloor), None);
        }
        if self.lock != LockObservation::Locked {
            if self.lock == LockObservation::Unlocked {
                self.not_locked_seen = true;
            }
            return (FailureOutcome::Ignored(IgnoreReason::NotLocked), None);
        }
        let next = self.count.saturating_add(1);
        if next < self.threshold.get() {
            self.count = next;
            self.last_counted_mono_ms = mono_ms;
            (FailureOutcome::Counted { count: next }, None)
        } else {
            self.count = 0;
            self.phase = Phase::Triggered;
            // The flash starts at the fire, siren or not (QF1).
            self.flashing = true;
            (FailureOutcome::Fired, Some(Action::StartRing))
        }
    }

    /// The threshold in use.
    #[must_use]
    pub fn threshold(&self) -> Threshold {
        self.threshold
    }

    /// D-4 (GitHub #839): stores `threshold`; while Watching, a count at or above it becomes
    /// `threshold - 1`, so the next counted failure fires. Never returns an action and never
    /// fires; returns whether the value changed.
    pub fn set_threshold(&mut self, threshold: Threshold) -> bool {
        let changed = self.threshold != threshold;
        self.threshold = threshold;
        if self.phase == Phase::Watching && self.count >= threshold.get() {
            self.count = threshold.get().saturating_sub(1);
        }
        changed
    }

    /// Whether the alarm is armed.
    #[must_use]
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// The phase.
    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The partial count.
    #[must_use]
    pub fn count(&self) -> u8 {
        self.count
    }

    /// The last lock observation.
    #[must_use]
    pub fn lock(&self) -> LockObservation {
        self.lock
    }

    /// The last kill-switch state.
    #[must_use]
    pub fn kill_switch(&self) -> bool {
        self.kill_switch
    }

    /// A lock-screen failure was ignored as `NotLocked` while the last observation was
    /// `Unlocked`, and no `Locked` observation has come since (F7).
    #[must_use]
    pub fn lock_state_not_reported(&self) -> bool {
        self.armed && self.not_locked_seen
    }

    /// The lights should flash (spec §2b.2): set at the fire, kept after the siren ends,
    /// cleared by a disarm, an observed unlock, session loss or the kill switch.
    #[must_use]
    pub fn flashing(&self) -> bool {
        self.flashing
    }

    /// `armed && !kill_switch && (count > 0 || phase != Watching || flashing)`: while
    /// flashing, the unlock that ends the flash must be observed.
    #[must_use]
    pub fn needs_lock_polling(&self) -> bool {
        self.armed
            && !self.kill_switch
            && (self.count > 0 || self.phase != Phase::Watching || self.flashing)
    }
}

/// The wall clock of `input` that the clock rule applies to, if any.
fn input_now_us(input: Input) -> Option<u64> {
    match input {
        Input::Arm { now_us, .. }
        | Input::Lock { now_us, .. }
        | Input::SessionGone { now_us }
        | Input::KillSwitch { now_us, .. }
        | Input::RingStartFailed { now_us }
        | Input::RingEnded { now_us } => Some(now_us),
        Input::Disarm
        | Input::LockReadFailed
        | Input::LockScreenFailure { .. }
        | Input::Tick { .. }
        | Input::RingStarted => None,
    }
}

/// The monotonic clock carried by `input`, if any.
fn input_mono_ms(input: Input) -> Option<u64> {
    match input {
        Input::Arm { mono_ms, .. }
        | Input::LockScreenFailure { mono_ms, .. }
        | Input::Tick { mono_ms } => Some(mono_ms),
        Input::Disarm
        | Input::Lock { .. }
        | Input::LockReadFailed
        | Input::SessionGone { .. }
        | Input::KillSwitch { .. }
        | Input::RingStarted
        | Input::RingStartFailed { .. }
        | Input::RingEnded { .. } => None,
    }
}
