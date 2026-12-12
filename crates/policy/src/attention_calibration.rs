//! Calibration of the presence attention window (GitHub #686, level 1 "head").
//!
//! The owner sits at the usual seat and looks at the screen while a calibration tool records
//! one head pose per camera frame. [`suggest_attention_window`] turns those samples into a
//! suggested `[presence] attention_*` window:
//!
//! - the centre is the (lower) median yaw and pitch, so a frame turned away does not move it;
//! - the spread is the median absolute deviation (MAD) of each axis; more than
//!   [`MAX_ATTENTION_CALIBRATION_SPREAD_DEG`] on either axis is refused (the owner was not
//!   still, or the pose estimate is unreliable), never widened into a loose window;
//! - the margin of each axis is [`ATTENTION_CALIBRATION_BASE_MARGIN_DEG`] plus
//!   [`ATTENTION_CALIBRATION_SPREAD_FACTOR`] times its MAD;
//! - the yaw bound is `ceil(|median yaw| + margin)` (the gate's yaw window is symmetric), the
//!   pitch window is `floor(median pitch - margin)..=ceil(median pitch + margin)`; both are
//!   clamped to the daemon's bounds (`5..=45`, `-60..=60`) and checked by
//!   [`AttentionConfig::new`], so a suggestion is always a configuration the daemon accepts;
//! - a median outside the clamped window (the owner's head was not facing the screen) is
//!   refused.
//!
//! Too few or too many samples and a non-finite angle are refused. Every error is a typed,
//! value-free [`AttentionCalibrationError`]; nothing here panics, logs or stores a sample.

use core::fmt;

use crate::attention::{
    AttentionConfig, AttentionPose, ATTENTION_PITCH_LIMIT_DEG, DEFAULT_ATTENTION_DWELL_MS,
    MAX_ATTENTION_YAW_DEG, MIN_ATTENTION_YAW_DEG,
};

/// Fewest pose samples a suggestion is built from.
pub const MIN_ATTENTION_CALIBRATION_SAMPLES: usize = 5;

/// Most pose samples accepted (bounds the sort and the memory of one calibration).
pub const MAX_ATTENTION_CALIBRATION_SAMPLES: usize = 120;

/// Fixed part of the margin added on each side of the median, in degrees: the 5-point pose
/// estimate is coarse (a few degrees of error) and the owner moves while reading.
pub const ATTENTION_CALIBRATION_BASE_MARGIN_DEG: f32 = 10.0;

/// Multiple of the median absolute deviation added to the base margin.
pub const ATTENTION_CALIBRATION_SPREAD_FACTOR: f32 = 2.0;

/// Largest median absolute deviation accepted on either axis, in degrees.
pub const MAX_ATTENTION_CALIBRATION_SPREAD_DEG: f32 = 8.0;

/// Why no window can be suggested. Carries counts at most, never an angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttentionCalibrationError {
    /// Fewer than [`MIN_ATTENTION_CALIBRATION_SAMPLES`] samples.
    TooFewSamples {
        /// Samples received.
        samples: usize,
    },
    /// More than [`MAX_ATTENTION_CALIBRATION_SAMPLES`] samples.
    TooManySamples,
    /// A sample has a non-finite yaw or pitch.
    NonFinitePose,
    /// The samples spread more than [`MAX_ATTENTION_CALIBRATION_SPREAD_DEG`] on an axis.
    TooMuchSpread,
    /// The median head pose lies outside every window the daemon accepts.
    NotFacingTheScreen,
}

impl fmt::Display for AttentionCalibrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewSamples { samples } => write!(
                f,
                "only {samples} head pose samples were measured; at least \
                 {MIN_ATTENTION_CALIBRATION_SAMPLES} are needed"
            ),
            Self::TooManySamples => write!(
                f,
                "more than {MAX_ATTENTION_CALIBRATION_SAMPLES} head pose samples were given"
            ),
            Self::NonFinitePose => f.write_str("a head pose sample is not a finite angle"),
            Self::TooMuchSpread => f.write_str(
                "your head moved too much during the calibration; keep looking at the middle \
                 of the screen and retry",
            ),
            Self::NotFacingTheScreen => f.write_str(
                "your head was not facing the screen; sit at your usual seat, look at the \
                 middle of the screen and retry",
            ),
        }
    }
}

impl std::error::Error for AttentionCalibrationError {}

/// A suggested attention window and the number of samples it was built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttentionCalibration {
    /// The suggested window, with the default dwell; accepted by [`AttentionConfig::new`].
    pub window: AttentionConfig,
    /// Samples the suggestion was built from.
    pub samples: usize,
}

/// Lower median of a non-empty slice (sorted in place); `None` when empty.
fn lower_median(values: &mut [f32]) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len().saturating_sub(1) / 2).copied()
}

/// Median absolute deviation of `values` around `centre`.
fn median_abs_deviation(values: &[f32], centre: f32) -> Option<f32> {
    let mut deviations: Vec<f32> = values.iter().map(|v| (v - centre).abs()).collect();
    lower_median(&mut deviations)
}

/// Smallest pitch degree in `-60..=60` at or above `target` (60 when none).
fn ceil_pitch(target: f32) -> i8 {
    (-ATTENTION_PITCH_LIMIT_DEG..=ATTENTION_PITCH_LIMIT_DEG)
        .find(|d| f32::from(*d) >= target)
        .unwrap_or(ATTENTION_PITCH_LIMIT_DEG)
}

/// Largest pitch degree in `-60..=60` at or below `target` (-60 when none).
fn floor_pitch(target: f32) -> i8 {
    (-ATTENTION_PITCH_LIMIT_DEG..=ATTENTION_PITCH_LIMIT_DEG)
        .rev()
        .find(|d| f32::from(*d) <= target)
        .unwrap_or(-ATTENTION_PITCH_LIMIT_DEG)
}

/// Smallest yaw bound in `5..=45` at or above `target` (45 when none).
fn ceil_yaw(target: f32) -> u8 {
    (MIN_ATTENTION_YAW_DEG..=MAX_ATTENTION_YAW_DEG)
        .find(|d| f32::from(*d) >= target)
        .unwrap_or(MAX_ATTENTION_YAW_DEG)
}

/// Suggests a `[presence] attention_*` window from head poses recorded while the owner looks
/// at the screen (see the module documentation for the rule).
///
/// # Errors
///
/// [`AttentionCalibrationError::TooFewSamples`], [`AttentionCalibrationError::TooManySamples`],
/// [`AttentionCalibrationError::NonFinitePose`], [`AttentionCalibrationError::TooMuchSpread`]
/// and [`AttentionCalibrationError::NotFacingTheScreen`].
pub fn suggest_attention_window(
    samples: &[AttentionPose],
) -> Result<AttentionCalibration, AttentionCalibrationError> {
    let count = samples.len();
    if count < MIN_ATTENTION_CALIBRATION_SAMPLES {
        return Err(AttentionCalibrationError::TooFewSamples { samples: count });
    }
    if count > MAX_ATTENTION_CALIBRATION_SAMPLES {
        return Err(AttentionCalibrationError::TooManySamples);
    }
    if samples
        .iter()
        .any(|p| !p.yaw_deg.is_finite() || !p.pitch_deg.is_finite())
    {
        return Err(AttentionCalibrationError::NonFinitePose);
    }

    let mut yaws: Vec<f32> = samples.iter().map(|p| p.yaw_deg).collect();
    let mut pitches: Vec<f32> = samples.iter().map(|p| p.pitch_deg).collect();
    let too_few = AttentionCalibrationError::TooFewSamples { samples: count };
    let yaw = lower_median(&mut yaws).ok_or(too_few)?;
    let pitch = lower_median(&mut pitches).ok_or(too_few)?;
    let yaw_spread = median_abs_deviation(&yaws, yaw).ok_or(too_few)?;
    let pitch_spread = median_abs_deviation(&pitches, pitch).ok_or(too_few)?;
    if yaw_spread > MAX_ATTENTION_CALIBRATION_SPREAD_DEG
        || pitch_spread > MAX_ATTENTION_CALIBRATION_SPREAD_DEG
    {
        return Err(AttentionCalibrationError::TooMuchSpread);
    }

    let yaw_margin =
        ATTENTION_CALIBRATION_BASE_MARGIN_DEG + ATTENTION_CALIBRATION_SPREAD_FACTOR * yaw_spread;
    let pitch_margin =
        ATTENTION_CALIBRATION_BASE_MARGIN_DEG + ATTENTION_CALIBRATION_SPREAD_FACTOR * pitch_spread;
    let max_abs_yaw_deg = ceil_yaw(yaw.abs() + yaw_margin);
    let min_pitch_deg = floor_pitch(pitch - pitch_margin);
    let max_pitch_deg = ceil_pitch(pitch + pitch_margin);

    // The clamp may cut the window: the owner's own median pose must still be inside it.
    let inside = yaw.abs() <= f32::from(max_abs_yaw_deg)
        && pitch >= f32::from(min_pitch_deg)
        && pitch <= f32::from(max_pitch_deg);
    if !inside {
        return Err(AttentionCalibrationError::NotFacingTheScreen);
    }
    let window = AttentionConfig::new(
        DEFAULT_ATTENTION_DWELL_MS,
        max_abs_yaw_deg,
        min_pitch_deg,
        max_pitch_deg,
    )
    .map_err(|_| AttentionCalibrationError::NotFacingTheScreen)?;
    Ok(AttentionCalibration {
        window,
        samples: count,
    })
}
