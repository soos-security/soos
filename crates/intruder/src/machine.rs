//! The pure intruder alarm state machine (spec §1b.4, transition table §1b.5).
//!
//! Two clocks enter every input that needs time:
//! - `now_us`: wall time (unix µs), only to compare with journal times (`floor_us`);
//! - `mono_ms`: a monotonic reading (CLOCK_MONOTONIC, suspend excluded), only for the Q1
//!   expiry.
//!
//! TDD red phase: `step` and the accessors are deliberately incomplete.

use crate::Threshold;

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
}

impl IntruderMachine {
    /// A machine with `threshold`, armed or not, its floor at `now_us`.
    #[must_use]
    pub fn new(threshold: Threshold, armed: bool, now_us: u64) -> Self {
        // TDD red stub: `armed` is ignored.
        let _ = armed;
        Self {
            armed: false,
            threshold,
            floor_us: now_us,
            count: 0,
            last_counted_mono_ms: 0,
            lock: LockObservation::Unknown,
            phase: Phase::Watching,
            kill_switch: false,
            not_locked_seen: false,
        }
    }

    /// Applies one input (spec §1b.5).
    pub fn step(&mut self, input: Input) -> Step {
        // TDD red stub: nothing changes, nothing is reported.
        let _ = input;
        let _ = (
            self.threshold,
            self.floor_us,
            self.last_counted_mono_ms,
            self.not_locked_seen,
        );
        Step::default()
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
        // TDD red stub.
        false
    }

    /// `armed && !kill_switch && (count > 0 || phase != Watching)`.
    #[must_use]
    pub fn needs_lock_polling(&self) -> bool {
        // TDD red stub.
        false
    }
}
