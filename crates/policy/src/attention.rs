//! Presence attention tracker (GitHub #686, level 1 "head").
//!
//! Presence auto-unlock must not open a session for an owner who only walks past the desk or
//! looks at another screen. The tracker is fed one [`AttentionSample`] per evaluated capture of
//! one presence scan and returns [`AttentionState::Attending`] only after the configured dwell
//! time with **every** sample matched to the same identity and with a head pose inside the
//! configured yaw and pitch window. Any other sample resets it (fail closed).
//!
//! Attention is an intent signal, not anti-spoofing: a photo of the owner facing the camera
//! passes it, so presentation attack detection stays mandatory and unchanged.
//!
//! The tracker is clockless (caller-supplied capture timestamps), holds constant memory and
//! never stores a pose: it only keeps the dwell start, the last timestamp and the identity.

use crate::error::PolicyError;

/// Lower bound of the dwell time (`[presence] attention_dwell_ms`).
pub const MIN_ATTENTION_DWELL_MS: u64 = 300;

/// Upper bound of the dwell time.
pub const MAX_ATTENTION_DWELL_MS: u64 = 3000;

/// Default dwell time: about one second facing the screen.
pub const DEFAULT_ATTENTION_DWELL_MS: u64 = 1000;

/// Lower bound of the maximum absolute yaw (`[presence] attention_max_yaw_deg`).
pub const MIN_ATTENTION_YAW_DEG: u8 = 5;

/// Upper bound of the maximum absolute yaw.
pub const MAX_ATTENTION_YAW_DEG: u8 = 45;

/// Default maximum absolute yaw, in degrees.
pub const DEFAULT_ATTENTION_MAX_YAW_DEG: u8 = 20;

/// Bound of the pitch window ends, in degrees (the 5-point estimator clamps pitch to it).
pub const ATTENTION_PITCH_LIMIT_DEG: i8 = 60;

/// Default lower end of the pitch window (negative: head tilted up).
pub const DEFAULT_ATTENTION_MIN_PITCH_DEG: i8 = -15;

/// Default upper end of the pitch window (positive: head tilted down). The camera usually sits
/// above the screen, so looking at the screen tilts the head slightly down: the window is not
/// centred on 0.
pub const DEFAULT_ATTENTION_MAX_PITCH_DEG: i8 = 30;

/// Largest time between two consecutive samples of one dwell; a longer gap resets it.
pub const MAX_ATTENTION_SAMPLE_GAP_MS: u64 = 1000;

const NANOS_PER_MS: u64 = 1_000_000;

/// Validated attention gate parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttentionConfig {
    dwell_ms: u64,
    max_abs_yaw_deg: u8,
    min_pitch_deg: i8,
    max_pitch_deg: i8,
}

impl AttentionConfig {
    /// Builds a validated configuration.
    ///
    /// # Errors
    ///
    /// Returns [`PolicyError::InvalidAttention`] naming the setting when `dwell_ms` is outside
    /// `MIN_ATTENTION_DWELL_MS..=MAX_ATTENTION_DWELL_MS`, `max_abs_yaw_deg` outside
    /// `MIN_ATTENTION_YAW_DEG..=MAX_ATTENTION_YAW_DEG`, a pitch end outside
    /// `-ATTENTION_PITCH_LIMIT_DEG..=ATTENTION_PITCH_LIMIT_DEG`, or `min_pitch_deg >= max_pitch_deg`.
    pub fn new(
        dwell_ms: u64,
        max_abs_yaw_deg: u8,
        min_pitch_deg: i8,
        max_pitch_deg: i8,
    ) -> Result<Self, PolicyError> {
        if !(MIN_ATTENTION_DWELL_MS..=MAX_ATTENTION_DWELL_MS).contains(&dwell_ms) {
            return Err(PolicyError::InvalidAttention {
                name: "attention_dwell_ms",
                reason: "must be within 300..=3000 ms",
            });
        }
        if !(MIN_ATTENTION_YAW_DEG..=MAX_ATTENTION_YAW_DEG).contains(&max_abs_yaw_deg) {
            return Err(PolicyError::InvalidAttention {
                name: "attention_max_yaw_deg",
                reason: "must be within 5..=45 degrees",
            });
        }
        let pitch_range = -ATTENTION_PITCH_LIMIT_DEG..=ATTENTION_PITCH_LIMIT_DEG;
        if !pitch_range.contains(&min_pitch_deg) {
            return Err(PolicyError::InvalidAttention {
                name: "attention_min_pitch_deg",
                reason: "must be within -60..=60 degrees",
            });
        }
        if !pitch_range.contains(&max_pitch_deg) {
            return Err(PolicyError::InvalidAttention {
                name: "attention_max_pitch_deg",
                reason: "must be within -60..=60 degrees",
            });
        }
        if min_pitch_deg >= max_pitch_deg {
            return Err(PolicyError::InvalidAttention {
                name: "attention_min_pitch_deg",
                reason: "must be lower than attention_max_pitch_deg",
            });
        }
        Ok(Self {
            dwell_ms,
            max_abs_yaw_deg,
            min_pitch_deg,
            max_pitch_deg,
        })
    }

    /// Continuous time the head must face the screen.
    #[must_use]
    pub const fn dwell_ms(&self) -> u64 {
        self.dwell_ms
    }

    /// Largest accepted absolute yaw, in degrees (inclusive).
    #[must_use]
    pub const fn max_abs_yaw_deg(&self) -> u8 {
        self.max_abs_yaw_deg
    }

    /// Lower end of the pitch window, in degrees (inclusive).
    #[must_use]
    pub const fn min_pitch_deg(&self) -> i8 {
        self.min_pitch_deg
    }

    /// Upper end of the pitch window, in degrees (inclusive).
    #[must_use]
    pub const fn max_pitch_deg(&self) -> i8 {
        self.max_pitch_deg
    }

    fn dwell_ns(&self) -> u64 {
        self.dwell_ms.saturating_mul(NANOS_PER_MS)
    }

    fn contains(&self, pose: AttentionPose) -> bool {
        pose.yaw_deg.abs() <= f32::from(self.max_abs_yaw_deg)
            && pose.pitch_deg >= f32::from(self.min_pitch_deg)
            && pose.pitch_deg <= f32::from(self.max_pitch_deg)
    }
}

impl Default for AttentionConfig {
    fn default() -> Self {
        Self {
            dwell_ms: DEFAULT_ATTENTION_DWELL_MS,
            max_abs_yaw_deg: DEFAULT_ATTENTION_MAX_YAW_DEG,
            min_pitch_deg: DEFAULT_ATTENTION_MIN_PITCH_DEG,
            max_pitch_deg: DEFAULT_ATTENTION_MAX_PITCH_DEG,
        }
    }
}

/// Head pose of one capture, in degrees (sign conventions of `soos_vision::HeadPose`).
#[derive(Clone, Copy, PartialEq)]
pub struct AttentionPose {
    /// Horizontal rotation; 0 faces the camera.
    pub yaw_deg: f32,
    /// Vertical rotation; positive tilts the head down.
    pub pitch_deg: f32,
}

/// Never prints the angles: a pose is biometric-adjacent data and never logged.
impl std::fmt::Debug for AttentionPose {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AttentionPose(<redacted>)")
    }
}

/// One evaluated capture of a presence scan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttentionSample {
    /// Capture timestamp (`CLOCK_MONOTONIC` nanoseconds; `0` is unknown).
    pub timestamp_ns: u64,
    /// Identity the capture matched (live, matching the enrolled template); `None` otherwise.
    pub subject: Option<u32>,
    /// Head pose of the single face, if one was measured.
    pub pose: Option<AttentionPose>,
}

/// Why a sample is not attention (the only attention detail the daemon logs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttentionRefusal {
    /// The capture carries no timestamp.
    UnknownTimestamp,
    /// The capture is not later than the previous one.
    ClockRegression,
    /// Too long since the previous sample of the dwell (`MAX_ATTENTION_SAMPLE_GAP_MS`).
    SampleGap,
    /// The capture did not match (no face, several faces, no match, quality rejection).
    NotMatched,
    /// The capture matched another identity than the dwell's.
    IdentityChanged,
    /// No head pose was measured.
    NoPose,
    /// The measured head pose is not finite.
    NonFinitePose,
    /// The head pose is outside the yaw or pitch window.
    OutsideWindow,
}

/// Tracker state after a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttentionState {
    /// The sample was refused; the dwell restarts from the next accepted sample.
    Refused(AttentionRefusal),
    /// Inside the window, but for less than the dwell time.
    Dwelling,
    /// Inside the window, matched to one identity, for at least the dwell time.
    Attending,
}

/// Dwell tracker of one presence scan. Create one per scan.
#[derive(Debug, Clone)]
pub struct AttentionTracker {
    config: AttentionConfig,
    dwell_start_ns: Option<u64>,
    subject: Option<u32>,
    last_ns: Option<u64>,
    attending: bool,
}

impl AttentionTracker {
    /// A tracker with no sample yet.
    #[must_use]
    pub const fn new(config: AttentionConfig) -> Self {
        Self {
            config,
            dwell_start_ns: None,
            subject: None,
            last_ns: None,
            attending: false,
        }
    }

    /// Parameters in use.
    #[must_use]
    pub const fn config(&self) -> &AttentionConfig {
        &self.config
    }

    /// Whether the last sample left the tracker `Attending`.
    #[must_use]
    pub const fn is_attending(&self) -> bool {
        self.attending
    }

    fn refuse(&mut self, refusal: AttentionRefusal) -> AttentionState {
        self.dwell_start_ns = None;
        self.subject = None;
        self.attending = false;
        AttentionState::Refused(refusal)
    }

    /// Records one sample and returns the resulting state.
    pub fn observe(&mut self, sample: AttentionSample) -> AttentionState {
        let now = sample.timestamp_ns;
        if now == 0 {
            return self.refuse(AttentionRefusal::UnknownTimestamp);
        }
        let previous = self.last_ns.replace(now);
        if let Some(previous) = previous {
            if now <= previous {
                return self.refuse(AttentionRefusal::ClockRegression);
            }
            let gap_ns = now.saturating_sub(previous);
            if self.dwell_start_ns.is_some()
                && gap_ns > MAX_ATTENTION_SAMPLE_GAP_MS.saturating_mul(NANOS_PER_MS)
            {
                return self.refuse(AttentionRefusal::SampleGap);
            }
        }
        let Some(subject) = sample.subject else {
            return self.refuse(AttentionRefusal::NotMatched);
        };
        if self.dwell_start_ns.is_some() && self.subject != Some(subject) {
            return self.refuse(AttentionRefusal::IdentityChanged);
        }
        let Some(pose) = sample.pose else {
            return self.refuse(AttentionRefusal::NoPose);
        };
        if !pose.yaw_deg.is_finite() || !pose.pitch_deg.is_finite() {
            return self.refuse(AttentionRefusal::NonFinitePose);
        }
        if !self.config.contains(pose) {
            return self.refuse(AttentionRefusal::OutsideWindow);
        }
        let start = *self.dwell_start_ns.get_or_insert(now);
        self.subject = Some(subject);
        self.attending = now.saturating_sub(start) >= self.config.dwell_ns();
        if self.attending {
            AttentionState::Attending
        } else {
            AttentionState::Dwelling
        }
    }
}
