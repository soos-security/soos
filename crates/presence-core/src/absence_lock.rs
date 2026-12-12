//! Absence lock of the maximum security presence mode (GitHub #811, ADR 2026-12-12 "Presence
//! Absence Lock (Maximum Security Mode)").
//!
//! While the owner's seat session is unlocked, the presence worker samples the camera; when the
//! owner has not been matched for `[presence] absence_lock_delay_s`, it locks the owner's
//! unlocked seat sessions once. This module holds the pure part: the configuration, the miss
//! causes (the only thing logged) and the [`AbsenceWatch`] state machine. It only ever decides
//! to lock; nothing here can unlock.

use std::time::Duration;

use crate::session_state::SessionId;
use crate::PresenceError;

/// Lower bound of `[presence] absence_lock_delay_s`.
pub const MIN_ABSENCE_LOCK_DELAY_S: u64 = 3;
/// Upper bound of `[presence] absence_lock_delay_s`.
pub const MAX_ABSENCE_LOCK_DELAY_S: u64 = 120;
/// Default `[presence] absence_lock_delay_s`.
pub const DEFAULT_ABSENCE_LOCK_DELAY_S: u64 = 8;
/// Bound of one whole lock action (the fresh re-check and the lock call of every target
/// session).
pub const ABSENCE_LOCK_ACTION_TIMEOUT_MS: u64 = 3000;

/// `[presence] absence_lock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AbsenceLockMode {
    /// No absence lock: presence behaves as before GitHub #811 (default).
    #[default]
    Off,
    /// Lock the owner's unlocked seat sessions once the owner has not been seen for the delay.
    On,
}

impl AbsenceLockMode {
    /// Parses exactly `"off"` or `"on"` (lower case); `None` otherwise. The caller reports the
    /// key, never the value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            _ => None,
        }
    }

    /// The configuration spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }
}

/// Validated `[presence] absence_lock*` keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsenceLockConfig {
    /// Whether the mode is on.
    pub mode: AbsenceLockMode,
    /// Seconds without the owner before the lock, `MIN_..=MAX_ABSENCE_LOCK_DELAY_S`.
    pub delay_s: u64,
}

impl Default for AbsenceLockConfig {
    fn default() -> Self {
        Self {
            mode: AbsenceLockMode::Off,
            delay_s: DEFAULT_ABSENCE_LOCK_DELAY_S,
        }
    }
}

impl AbsenceLockConfig {
    /// Checks the delay range, whatever the mode.
    ///
    /// # Errors
    ///
    /// Returns [`PresenceError::Config`] naming `[presence] absence_lock_delay_s` (never the
    /// value) when it is outside its range.
    pub fn validate(&self) -> Result<(), PresenceError> {
        if (MIN_ABSENCE_LOCK_DELAY_S..=MAX_ABSENCE_LOCK_DELAY_S).contains(&self.delay_s) {
            Ok(())
        } else {
            Err(PresenceError::Config(format!(
                "[presence] absence_lock_delay_s must be an integer from \
                 {MIN_ABSENCE_LOCK_DELAY_S} to {MAX_ABSENCE_LOCK_DELAY_S}"
            )))
        }
    }

    /// The delay.
    #[must_use]
    pub const fn delay(&self) -> Duration {
        Duration::from_secs(self.delay_s)
    }

    /// The watch the presence worker runs: `None` when the mode is off.
    #[must_use]
    pub fn watch(&self) -> Option<AbsenceWatch> {
        match self.mode {
            AbsenceLockMode::Off => None,
            AbsenceLockMode::On => Some(AbsenceWatch::new(self.delay())),
        }
    }
}

/// Why a watch sample did not see the owner. Every cause counts as absence (fail closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MissCause {
    /// No owner match: an empty room, a different face alone, several faces, a face too dark
    /// or too blurred to match.
    Absent,
    /// A capture was classified as a presentation attack.
    PresentationAttack,
    /// The camera did not become ready (missing, held by another process, in error).
    CameraUnavailable,
    /// Face authentication is suspended after a camera change, or the camera changed during
    /// the sample (GitHub #491).
    CameraUntrusted,
    /// logind reports the lid closed: the camera is not woken.
    LidClosed,
    /// The sample failed (clock, inference, vision or template store error).
    Error,
}

impl MissCause {
    /// Stable log spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::PresentationAttack => "presentation_attack",
            Self::CameraUnavailable => "camera_unavailable",
            Self::CameraUntrusted => "camera_untrusted",
            Self::LidClosed => "lid_closed",
            Self::Error => "error",
        }
    }
}

/// One watch sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchSample {
    /// The consensus allowed the owner.
    Seen,
    /// The owner was not seen.
    Missed(MissCause),
}

/// What the worker does after a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchDecision {
    /// Nothing to do.
    Keep,
    /// Lock the owner's unlocked seat sessions once, for this cause (the last miss).
    Lock(MissCause),
    /// The owner was seen after a lock decision: the watch is armed again.
    Rearmed,
}

/// The followed unlocked period.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Followed {
    session: SessionId,
    uid: u32,
    last_seen_ns: u64,
    last_sample_ns: Option<u64>,
    fired: bool,
}

/// The absence watch: one unlocked period of one owner at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsenceWatch {
    delay_ns: u64,
    followed: Option<Followed>,
}

impl AbsenceWatch {
    /// A watch firing after `delay` without the owner (saturating at `u64::MAX` ns).
    #[must_use]
    pub fn new(delay: Duration) -> Self {
        Self {
            delay_ns: u64::try_from(delay.as_nanos()).unwrap_or(u64::MAX),
            followed: None,
        }
    }

    /// The delay.
    #[must_use]
    pub const fn delay(&self) -> Duration {
        Duration::from_nanos(self.delay_ns)
    }

    /// Follows the unlocked period of `session` owned by `uid`. Another session or owner than
    /// the followed one starts a new period in which the owner counts as seen at `now_ns` (the
    /// session was just unlocked, or just appeared). Returns `true` when a new period starts.
    pub fn follow(&mut self, session: &SessionId, uid: u32, now_ns: u64) -> bool {
        if self
            .followed
            .as_ref()
            .is_some_and(|f| f.session == *session && f.uid == uid)
        {
            return false;
        }
        self.followed = Some(Followed {
            session: session.clone(),
            uid,
            last_seen_ns: now_ns,
            last_sample_ns: None,
            fired: false,
        });
        true
    }

    /// Forgets the followed period (the session locked, the kill switch, no owner).
    pub fn reset(&mut self) {
        self.followed = None;
    }

    /// Whether a period is followed.
    #[must_use]
    pub const fn is_following(&self) -> bool {
        self.followed.is_some()
    }

    /// Whether the followed period already decided to lock (and was not re-armed since).
    #[must_use]
    pub fn has_fired(&self) -> bool {
        self.followed.as_ref().is_some_and(|f| f.fired)
    }

    /// Whether the next sample is due: `true` for the first sample of a period, then once
    /// `interval` has passed since the previous recorded sample. `false` without a period.
    #[must_use]
    pub fn sample_due(&self, now_ns: u64, interval: Duration) -> bool {
        let interval_ns = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
        match &self.followed {
            None => false,
            Some(Followed {
                last_sample_ns: None,
                ..
            }) => true,
            Some(Followed {
                last_sample_ns: Some(last),
                ..
            }) => now_ns.saturating_sub(*last) >= interval_ns,
        }
    }

    /// Folds one sample in. `Seen` refreshes the last-seen instant (and re-arms a fired watch);
    /// `Missed` decides `Lock` once, when at least the delay has passed since the owner was last
    /// seen. A fired watch never decides `Lock` again until the owner is seen or a new period
    /// starts. Without a followed period nothing happens.
    pub fn record(&mut self, now_ns: u64, sample: WatchSample) -> WatchDecision {
        let delay_ns = self.delay_ns;
        let Some(followed) = self.followed.as_mut() else {
            return WatchDecision::Keep;
        };
        followed.last_sample_ns = Some(now_ns);
        match sample {
            WatchSample::Seen => {
                followed.last_seen_ns = followed.last_seen_ns.max(now_ns);
                if followed.fired {
                    followed.fired = false;
                    WatchDecision::Rearmed
                } else {
                    WatchDecision::Keep
                }
            }
            WatchSample::Missed(cause) => {
                if followed.fired {
                    return WatchDecision::Keep;
                }
                if now_ns.saturating_sub(followed.last_seen_ns) >= delay_ns {
                    followed.fired = true;
                    WatchDecision::Lock(cause)
                } else {
                    WatchDecision::Keep
                }
            }
        }
    }
}
