//! Empty-room baseline calibration with a signal-to-noise gate.
//!
//! The owner leaves the desk; the adapter records [`MIN_CALIBRATION_PINGS`] or more frames with
//! a ping and [`MIN_CALIBRATION_SILENCES`] or more frames without emission. The calibration
//! refuses to produce a [`Baseline`] (and the mode stays off) when the speaker and microphone do
//! not pass the band, when the echo is too weak against the noise, when the room or the latency
//! is not stable, or when any frame is faulty (ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", item (7)).

use crate::profile::{Bin, EchoAnalyzer, FrameFault};

/// Fewest ping frames of a calibration.
pub const MIN_CALIBRATION_PINGS: u32 = 16;

/// Most ping frames of a calibration (more are refused).
pub const MAX_CALIBRATION_PINGS: u32 = 64;

/// Fewest emission-free frames of a calibration.
pub const MIN_CALIBRATION_SILENCES: u32 = 4;

/// Most emission-free frames of a calibration (more are refused).
pub const MAX_CALIBRATION_SILENCES: u32 = 16;

/// Smallest ratio of the direct-path peak to the matched-filter noise floor, in decibels. Below
/// it the speaker or the microphone (or their DSP) does not pass the band.
pub const MIN_DIRECT_SNR_DB: f32 = 30.0;

/// Smallest ratio of the mean echo power to the matched-filter noise floor, in decibels. Below
/// it a person would not change the profile reliably.
pub const MIN_ECHO_SNR_DB: f32 = 10.0;

/// Largest relative variation of the empty-room echo profile between calibration frames
/// (root of the summed per-bin variance over the summed squared mean).
pub const MAX_BASELINE_VARIATION: f32 = 0.3;

/// Largest spread of the direct-path lag between calibration frames, in lags.
pub const MAX_DIRECT_JITTER_LAGS: usize = 2;

/// Why a calibration produced no baseline. The mode stays off in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationError {
    /// Fewer frames than [`MIN_CALIBRATION_PINGS`] or [`MIN_CALIBRATION_SILENCES`].
    NotEnoughFrames,
    /// More frames than [`MAX_CALIBRATION_PINGS`] or [`MAX_CALIBRATION_SILENCES`].
    TooManyFrames,
    /// A frame had the wrong length or a non-finite sample.
    BadFrame,
    /// A frame clipped: the input gain or the emission is too high.
    Clipped,
    /// The microphone recorded digital silence (muted or missing).
    MicrophoneSilent,
    /// The direct-path peak is below [`MIN_DIRECT_SNR_DB`]: the band does not pass.
    BandNotPassed,
    /// The echo is below [`MIN_ECHO_SNR_DB`].
    EchoTooWeak,
    /// The empty-room profile varied more than [`MAX_BASELINE_VARIATION`].
    RoomNotStill,
    /// The direct-path lag moved more than [`MAX_DIRECT_JITTER_LAGS`].
    UnstableLatency,
}

impl From<FrameFault> for CalibrationError {
    fn from(fault: FrameFault) -> Self {
        match fault {
            FrameFault::WrongLength | FrameFault::NonFinite => Self::BadFrame,
            FrameFault::Clipped => Self::Clipped,
            FrameFault::Silent => Self::MicrophoneSilent,
        }
    }
}

/// The calibrated empty-room reference of one analyser.
#[derive(Clone, PartialEq)]
pub struct Baseline {
    analyzer: EchoAnalyzer,
    direct_magnitude: f32,
    magnitudes: Vec<f32>,
    energy: f32,
    noise_power: f32,
    echo_snr_db: f32,
}

impl std::fmt::Debug for Baseline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Baseline")
            .field("bins", &self.magnitudes.len())
            .finish_non_exhaustive()
    }
}

impl Baseline {
    /// The analyser the baseline was calibrated with.
    #[must_use]
    pub const fn analyzer(&self) -> &EchoAnalyzer {
        &self.analyzer
    }

    /// Mean echo power over the noise floor, in decibels (at least [`MIN_ECHO_SNR_DB`]).
    #[must_use]
    pub const fn echo_snr_db(&self) -> f32 {
        self.echo_snr_db
    }

    /// Mean magnitude of the direct speaker-to-microphone peak (an echo magnitude, not audio).
    #[must_use]
    pub const fn direct_magnitude(&self) -> f32 {
        self.direct_magnitude
    }

    /// Mean echo magnitude of every bin of the echo window (one value per lag, never a sample).
    #[must_use]
    pub fn magnitudes(&self) -> &[f32] {
        &self.magnitudes
    }

    /// Rebuilds a baseline kept between starts of the helper (GitHub #819 PR 4, owner decision
    /// of 2026-12-19: the echo magnitudes, never audio) and applies again every gate that the
    /// stored values allow: the window length of `analyzer`, finite non-negative magnitudes,
    /// the noise floor, the direct-path SNR and the echo SNR. The room-stillness and latency
    /// gates were applied by the calibration that produced the values.
    ///
    /// # Errors
    ///
    /// `BadFrame` for a wrong length or a non-finite or negative value, `MicrophoneSilent` for
    /// a zero noise floor, then `BandNotPassed` and `EchoTooWeak` as in [`Calibrator::finish`].
    pub fn restore(
        analyzer: EchoAnalyzer,
        direct_magnitude: f32,
        noise_power: f32,
        magnitudes: &[f32],
    ) -> Result<Self, CalibrationError> {
        if magnitudes.len() != analyzer.echo_lags()
            || !magnitudes.iter().all(|m| m.is_finite() && *m >= 0.0)
            || !(direct_magnitude.is_finite() && direct_magnitude > 0.0)
        {
            return Err(CalibrationError::BadFrame);
        }
        if !(noise_power.is_finite() && noise_power > 0.0) {
            return Err(CalibrationError::MicrophoneSilent);
        }
        if decibels(direct_magnitude * direct_magnitude / noise_power) < MIN_DIRECT_SNR_DB {
            return Err(CalibrationError::BandNotPassed);
        }
        let mut energy = 0.0_f32;
        for mean in magnitudes {
            energy += mean * mean;
        }
        let bins = magnitudes.len().max(1) as f32;
        let echo_snr_db = decibels(energy / bins / noise_power);
        if !(energy.is_finite() && energy > 0.0) || echo_snr_db < MIN_ECHO_SNR_DB {
            return Err(CalibrationError::EchoTooWeak);
        }
        Ok(Self {
            analyzer,
            direct_magnitude,
            magnitudes: magnitudes.to_vec(),
            energy,
            noise_power,
            echo_snr_db,
        })
    }

    /// Sum of the squared baseline magnitudes (strictly positive).
    pub(crate) const fn energy(&self) -> f32 {
        self.energy
    }

    /// Matched-filter noise power per lag (strictly positive).
    #[must_use]
    pub const fn noise_power(&self) -> f32 {
        self.noise_power
    }
}

/// Accumulates calibration frames; [`Calibrator::finish`] applies the gates.
#[derive(Debug, Clone)]
pub struct Calibrator {
    analyzer: EchoAnalyzer,
    pings: u32,
    silences: u32,
    sum: Vec<f32>,
    sum_squares: Vec<f32>,
    direct_sum: f32,
    direct_lag_min: usize,
    direct_lag_max: usize,
    noise_sum: f32,
    fault: Option<CalibrationError>,
}

impl Calibrator {
    /// Starts a calibration for `analyzer`. Its buffers have the analyser's echo window length.
    #[must_use]
    pub fn new(analyzer: EchoAnalyzer) -> Self {
        let bins = analyzer.echo_lags();
        Self {
            analyzer,
            pings: 0,
            silences: 0,
            sum: vec![0.0; bins],
            sum_squares: vec![0.0; bins],
            direct_sum: 0.0,
            direct_lag_min: usize::MAX,
            direct_lag_max: 0,
            noise_sum: 0.0,
            fault: None,
        }
    }

    /// Adds a frame recorded while one ping played. A fault is sticky: the calibration fails.
    ///
    /// # Errors
    ///
    /// The first [`CalibrationError`] of this calibration.
    pub fn push_ping(&mut self, frame: &[f32]) -> Result<(), CalibrationError> {
        self.sticky()?;
        if self.pings >= MAX_CALIBRATION_PINGS {
            return self.fail(CalibrationError::TooManyFrames);
        }
        let profile = match self.analyzer.analyze(frame) {
            Ok(profile) => profile,
            Err(fault) => return self.fail(fault.into()),
        };
        for ((sum, sum_sq), bin) in self
            .sum
            .iter_mut()
            .zip(self.sum_squares.iter_mut())
            .zip(profile.bins().iter())
        {
            let magnitude = Bin::magnitude(*bin);
            *sum += magnitude;
            *sum_sq += magnitude * magnitude;
        }
        self.direct_sum += profile.direct_magnitude();
        self.direct_lag_min = self.direct_lag_min.min(profile.direct_lag());
        self.direct_lag_max = self.direct_lag_max.max(profile.direct_lag());
        self.pings = self.pings.saturating_add(1);
        Ok(())
    }

    /// Adds a frame recorded while nothing played (the noise floor).
    ///
    /// # Errors
    ///
    /// The first [`CalibrationError`] of this calibration.
    pub fn push_silence(&mut self, frame: &[f32]) -> Result<(), CalibrationError> {
        self.sticky()?;
        if self.silences >= MAX_CALIBRATION_SILENCES {
            return self.fail(CalibrationError::TooManyFrames);
        }
        match self.analyzer.noise_power(frame) {
            Ok(power) => {
                self.noise_sum += power;
                self.silences = self.silences.saturating_add(1);
                Ok(())
            }
            Err(fault) => self.fail(fault.into()),
        }
    }

    /// Applies every gate and returns the baseline, or the reason the mode must stay off.
    ///
    /// # Errors
    ///
    /// A [`CalibrationError`]; the gates run in the order of the enum.
    pub fn finish(self) -> Result<Baseline, CalibrationError> {
        self.sticky()?;
        if self.pings < MIN_CALIBRATION_PINGS || self.silences < MIN_CALIBRATION_SILENCES {
            return Err(CalibrationError::NotEnoughFrames);
        }
        let pings = self.pings as f32;
        let noise_power = self.noise_sum / self.silences as f32;
        if !(noise_power.is_finite() && noise_power > 0.0) {
            return Err(CalibrationError::MicrophoneSilent);
        }
        let direct_magnitude = self.direct_sum / pings;
        if decibels(direct_magnitude * direct_magnitude / noise_power) < MIN_DIRECT_SNR_DB {
            return Err(CalibrationError::BandNotPassed);
        }
        let mut magnitudes = Vec::with_capacity(self.sum.len());
        let mut energy = 0.0_f32;
        let mut variance = 0.0_f32;
        for (sum, sum_sq) in self.sum.iter().zip(self.sum_squares.iter()) {
            let mean = sum / pings;
            magnitudes.push(mean);
            energy += mean * mean;
            variance += (sum_sq / pings - mean * mean).max(0.0);
        }
        let bins = magnitudes.len().max(1) as f32;
        let echo_snr_db = decibels(energy / bins / noise_power);
        if !(energy.is_finite() && energy > 0.0) || echo_snr_db < MIN_ECHO_SNR_DB {
            return Err(CalibrationError::EchoTooWeak);
        }
        if (variance / energy).sqrt() > MAX_BASELINE_VARIATION {
            return Err(CalibrationError::RoomNotStill);
        }
        if self.direct_lag_max.saturating_sub(self.direct_lag_min) > MAX_DIRECT_JITTER_LAGS {
            return Err(CalibrationError::UnstableLatency);
        }
        Ok(Baseline {
            analyzer: self.analyzer,
            direct_magnitude,
            magnitudes,
            energy,
            noise_power,
            echo_snr_db,
        })
    }

    fn sticky(&self) -> Result<(), CalibrationError> {
        self.fault.map_or(Ok(()), Err)
    }

    fn fail(&mut self, error: CalibrationError) -> Result<(), CalibrationError> {
        self.fault = Some(error);
        Err(error)
    }
}

/// `10 * log10(ratio)`; a non-positive or non-finite ratio is minus infinity.
pub(crate) fn decibels(ratio: f32) -> f32 {
    if ratio.is_finite() && ratio > 0.0 {
        10.0 * ratio.log10()
    } else {
        f32::NEG_INFINITY
    }
}
