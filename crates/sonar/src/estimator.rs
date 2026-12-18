//! Presence estimator: change of the echo profile against the empty-room baseline with
//! hysteresis, and a coarse approach / leave trend of the moving echo.
//!
//! The estimator answers one [`Verdict`] per frame. Any doubt (a faulty frame, a direct path
//! whose level moved because the volume changed, the output was muted or headphones were
//! plugged in, or not enough evidence yet) is [`Verdict::Unknown`], which every consumer treats
//! as "use the camera as today" (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence
//! Sensing", items (3) and (8)). A verdict says whether *something* is in front of the screen,
//! never *who*: no verdict can grant access.

use crate::calibration::{decibels, Baseline};
use crate::profile::{argmax, EchoProfile, FrameFault};

/// Default relative profile change (summed squared magnitude change over the baseline energy)
/// at or above which a frame counts towards `Present`.
pub const DEFAULT_ENTER_CHANGE: f32 = 0.25;

/// Default relative profile change at or below which a frame counts towards `Absent`.
pub const DEFAULT_EXIT_CHANGE: f32 = 0.10;

/// Largest accepted change threshold.
pub const MAX_CHANGE_THRESHOLD: f32 = 10.0;

/// Default consecutive frames above the enter threshold before `Present`.
pub const DEFAULT_ENTER_FRAMES: u32 = 3;

/// Default consecutive frames below the exit threshold before `Absent`.
pub const DEFAULT_EXIT_FRAMES: u32 = 10;

/// Largest accepted hysteresis frame count.
pub const MAX_HYSTERESIS_FRAMES: u32 = 100;

/// Frame-to-frame change, as a multiple of what noise alone produces, from which a frame
/// counts as motion.
pub const MOTION_NOISE_RATIO: f32 = 3.0;

/// Consecutive motion frames the trend fits a slope on.
pub const TREND_FRAMES: usize = 8;

/// Smallest slope of the moving echo, in lags per frame, reported as approach or leave
/// (about 2.6 mm per frame at 48 kHz, 6.5 cm/s at 25 frames per second).
pub const MIN_TREND_LAGS_PER_FRAME: f32 = 0.75;

/// Smallest change of the tracked moving echo against the baseline, as a multiple of the
/// matched-filter noise magnitude, for the frame to feed the trend (noise never forms a trend).
pub const TREND_MIN_NOISE_MULTIPLE: f32 = 8.0;

/// Smallest coefficient of determination (R squared) of the trend line: the tracked echo must
/// move steadily, not jump between unrelated bins.
pub const MIN_TREND_FIT: f32 = 0.8;

/// Largest change of the direct-path level against the baseline, in decibels, before the
/// estimator answers `Unknown` (volume changed, output muted, headphones, another sink).
pub const DIRECT_TOLERANCE_DB: f32 = 6.0;

/// Why the estimator answered [`Verdict::Unknown`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownCause {
    /// Not enough consecutive frames yet (start, or after a fault).
    Settling,
    /// The frame had the wrong length.
    WrongLength,
    /// The frame had a non-finite sample.
    NonFinite,
    /// The frame clipped.
    Clipped,
    /// The frame was digital silence (muted or missing microphone).
    Silent,
    /// The direct path moved by more than [`DIRECT_TOLERANCE_DB`]: the output was muted, the
    /// volume changed, headphones or another sink took the stream. Recalibration is needed.
    OutputChanged,
}

impl From<FrameFault> for UnknownCause {
    fn from(fault: FrameFault) -> Self {
        match fault {
            FrameFault::WrongLength => Self::WrongLength,
            FrameFault::NonFinite => Self::NonFinite,
            FrameFault::Clipped => Self::Clipped,
            FrameFault::Silent => Self::Silent,
        }
    }
}

/// The only output of the sonar: whether something is in front of the screen and whether it
/// moves closer or away. It carries no identity and no audio-derived value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The echo profile differs from the empty room and holds still.
    Present,
    /// The echo profile matches the empty room.
    Absent,
    /// A moving echo gets closer.
    Approaching,
    /// A moving echo gets further away.
    Leaving,
    /// No reliable answer; consumers fall back to the camera.
    Unknown(UnknownCause),
}

/// Why an [`EstimatorConfig`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstimatorConfigError {
    /// A threshold is not finite, not positive, above [`MAX_CHANGE_THRESHOLD`], or the exit
    /// threshold is not strictly below the enter threshold (no hysteresis).
    Thresholds,
    /// A frame count is zero or above [`MAX_HYSTERESIS_FRAMES`].
    Frames,
}

/// Validated hysteresis of the presence decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EstimatorConfig {
    enter_change: f32,
    exit_change: f32,
    enter_frames: u32,
    exit_frames: u32,
}

impl Default for EstimatorConfig {
    fn default() -> Self {
        Self {
            enter_change: DEFAULT_ENTER_CHANGE,
            exit_change: DEFAULT_EXIT_CHANGE,
            enter_frames: DEFAULT_ENTER_FRAMES,
            exit_frames: DEFAULT_EXIT_FRAMES,
        }
    }
}

impl EstimatorConfig {
    /// Validates the thresholds and frame counts.
    ///
    /// # Errors
    ///
    /// An [`EstimatorConfigError`].
    pub fn new(
        enter_change: f32,
        exit_change: f32,
        enter_frames: u32,
        exit_frames: u32,
    ) -> Result<Self, EstimatorConfigError> {
        let valid = |t: f32| t.is_finite() && t > 0.0 && t <= MAX_CHANGE_THRESHOLD;
        if !valid(enter_change) || !valid(exit_change) || exit_change >= enter_change {
            return Err(EstimatorConfigError::Thresholds);
        }
        let frames = 1..=MAX_HYSTERESIS_FRAMES;
        if !frames.contains(&enter_frames) || !frames.contains(&exit_frames) {
            return Err(EstimatorConfigError::Frames);
        }
        Ok(Self {
            enter_change,
            exit_change,
            enter_frames,
            exit_frames,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Undecided,
    Present,
    Absent,
}

/// Turns frames into verdicts against one calibrated baseline. Its memory is fixed at
/// construction: one previous profile and a [`TREND_FRAMES`] ring.
#[derive(Debug, Clone)]
pub struct PresenceEstimator {
    baseline: Baseline,
    config: EstimatorConfig,
    state: State,
    above: u32,
    below: u32,
    previous: Option<EchoProfile>,
    trend: [f32; TREND_FRAMES],
    trend_len: usize,
    last_change: f32,
}

impl PresenceEstimator {
    /// Starts undecided: the first verdicts are `Unknown(Settling)`.
    #[must_use]
    pub fn new(baseline: Baseline, config: EstimatorConfig) -> Self {
        Self {
            baseline,
            config,
            state: State::Undecided,
            above: 0,
            below: 0,
            previous: None,
            trend: [0.0; TREND_FRAMES],
            trend_len: 0,
            last_change: 0.0,
        }
    }

    /// The frame length the adapter must deliver.
    #[must_use]
    pub fn frame_len(&self) -> usize {
        self.baseline.analyzer().frame_len()
    }

    /// Analyses one frame and returns the verdict. Never panics; every abnormal frame is
    /// `Unknown` and clears the accumulated evidence.
    pub fn observe(&mut self, frame: &[f32]) -> Verdict {
        let profile = match self.baseline.analyzer().analyze(frame) {
            Ok(profile) => profile,
            Err(fault) => return self.unknown(fault.into()),
        };
        let level = profile.direct_magnitude() / self.baseline.direct_magnitude();
        if decibels(level * level).abs() > DIRECT_TOLERANCE_DB {
            return self.unknown(UnknownCause::OutputChanged);
        }
        let change = self.change(&profile);
        self.last_change = change;
        let moving = self.motion_ratio(&profile) >= MOTION_NOISE_RATIO;
        let tracked = if moving {
            self.tracked_echo(&profile)
        } else {
            None
        };
        match tracked {
            Some(bin) => self.push_trend(bin as f32),
            None => self.trend_len = 0,
        }
        self.previous = Some(profile);
        self.update_state(change);
        match self.trend_slope() {
            Some(slope) if slope <= -MIN_TREND_LAGS_PER_FRAME => Verdict::Approaching,
            Some(slope) if slope >= MIN_TREND_LAGS_PER_FRAME => Verdict::Leaving,
            _ => match self.state {
                State::Present => Verdict::Present,
                State::Absent => Verdict::Absent,
                State::Undecided => Verdict::Unknown(UnknownCause::Settling),
            },
        }
    }

    /// The bounded scalar presence estimate of the last analysed frame: the relative profile
    /// change in thousandths, clamped to `0..=10_000`.
    #[must_use]
    pub fn change_permille(&self) -> u16 {
        let scaled = (self.last_change * 1_000.0).round();
        if scaled.is_nan() || scaled <= 0.0 {
            0
        } else if scaled >= 10_000.0 {
            10_000
        } else {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the value is finite and within 0..10_000 here"
            )]
            let permille = scaled as u16;
            permille
        }
    }

    fn unknown(&mut self, cause: UnknownCause) -> Verdict {
        self.state = State::Undecided;
        self.above = 0;
        self.below = 0;
        self.previous = None;
        self.trend_len = 0;
        self.last_change = 0.0;
        Verdict::Unknown(cause)
    }

    /// The echo bin that changed most against the baseline, if that change stands clearly
    /// above the noise.
    fn tracked_echo(&self, profile: &EchoProfile) -> Option<usize> {
        let deviations = || {
            profile
                .bins()
                .iter()
                .zip(self.baseline.magnitudes().iter())
                .map(|(bin, base)| (bin.magnitude() - base).abs())
        };
        let bin = argmax(deviations())?;
        let deviation = deviations().nth(bin)?;
        let floor = TREND_MIN_NOISE_MULTIPLE * self.baseline.noise_power().sqrt();
        (deviation >= floor).then_some(bin)
    }

    /// Summed squared magnitude change against the baseline, over the baseline energy.
    fn change(&self, profile: &EchoProfile) -> f32 {
        let diff: f32 = profile
            .bins()
            .iter()
            .zip(self.baseline.magnitudes().iter())
            .map(|(bin, base)| {
                let d = bin.magnitude() - base;
                d * d
            })
            .sum();
        let change = diff / self.baseline.energy();
        if change.is_finite() {
            change
        } else {
            0.0
        }
    }

    /// Frame-to-frame complex change over what noise alone gives (two noise powers per bin).
    fn motion_ratio(&self, profile: &EchoProfile) -> f32 {
        let Some(previous) = &self.previous else {
            return 0.0;
        };
        let diff: f32 = profile
            .bins()
            .iter()
            .zip(previous.bins().iter())
            .map(|(a, b)| a.distance_squared(*b))
            .sum();
        let expected = 2.0 * self.baseline.noise_power() * profile.len().max(1) as f32;
        let ratio = diff / expected;
        if ratio.is_finite() {
            ratio
        } else {
            0.0
        }
    }

    fn update_state(&mut self, change: f32) {
        if change >= self.config.enter_change {
            self.above = self.above.saturating_add(1);
            self.below = 0;
        } else if change <= self.config.exit_change {
            self.below = self.below.saturating_add(1);
            self.above = 0;
        } else {
            self.above = 0;
            self.below = 0;
        }
        if self.above >= self.config.enter_frames {
            self.state = State::Present;
        } else if self.below >= self.config.exit_frames {
            self.state = State::Absent;
        }
    }

    fn push_trend(&mut self, lag: f32) {
        if self.trend_len >= TREND_FRAMES {
            self.trend.copy_within(1.., 0);
            if let Some(last) = self.trend.last_mut() {
                *last = lag;
            }
        } else {
            if let Some(slot) = self.trend.get_mut(self.trend_len) {
                *slot = lag;
            }
            self.trend_len = self.trend_len.saturating_add(1);
        }
    }

    /// Least-squares slope of the tracked lag over the last [`TREND_FRAMES`] motion frames, if
    /// the line fits at least [`MIN_TREND_FIT`].
    fn trend_slope(&self) -> Option<f32> {
        if self.trend_len < TREND_FRAMES {
            return None;
        }
        let n = TREND_FRAMES as f32;
        let mean_x = (n - 1.0) / 2.0;
        let mean_y = self.trend.iter().sum::<f32>() / n;
        let mut num = 0.0_f32;
        let mut den = 0.0_f32;
        let mut total = 0.0_f32;
        for (i, y) in self.trend.iter().enumerate() {
            let dx = i as f32 - mean_x;
            let dy = y - mean_y;
            num += dx * dy;
            den += dx * dx;
            total += dy * dy;
        }
        let slope = num / den;
        // R squared of the fitted line; a still echo (no variance) has no trend.
        let fit = if total > 0.0 {
            slope * num / total
        } else {
            0.0
        };
        (slope.is_finite() && fit >= MIN_TREND_FIT).then_some(slope)
    }
}
