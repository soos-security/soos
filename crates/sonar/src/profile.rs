//! Matched-filter echo profile of one bounded capture frame.
//!
//! A frame starts at the emission of one ping (the adapter aligns it within
//! [`DIRECT_SEARCH_LAGS`] samples). The analyser finds the direct speaker-to-microphone peak in
//! the first [`DIRECT_SEARCH_LAGS`] lags, skips the main lobe of that peak, and keeps the
//! complex correlation of the echo window that follows. The profile is therefore aligned on
//! the direct path, so a constant playback-to-capture latency does not move the echoes.

use crate::chirp::Chirp;
use crate::config::{SonarConfig, DIRECT_SEARCH_LAGS, MAX_ECHO_LAGS};

/// A sample at or above this magnitude (fraction of full scale) marks the frame as clipped.
pub const CLIP_LEVEL: f32 = 0.99;

/// A frame whose RMS level is below this value is digital silence (a muted or missing
/// microphone): a live microphone always records some noise.
pub const SILENCE_RMS: f32 = 1.0e-6;

/// Why a frame was not analysed. Every fault makes the estimator answer `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameFault {
    /// The frame does not have exactly [`EchoAnalyzer::frame_len`] samples.
    WrongLength,
    /// The frame holds a NaN or an infinite sample.
    NonFinite,
    /// The frame holds a sample at or above [`CLIP_LEVEL`].
    Clipped,
    /// The frame is digital silence (RMS below [`SILENCE_RMS`]).
    Silent,
}

/// One complex correlation value.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Bin {
    pub(crate) re: f32,
    pub(crate) im: f32,
}

impl Bin {
    pub(crate) fn magnitude(self) -> f32 {
        self.re.hypot(self.im)
    }

    pub(crate) fn distance_squared(self, other: Self) -> f32 {
        let re = self.re - other.re;
        let im = self.im - other.im;
        re * re + im * im
    }
}

/// The echo profile of one frame: the direct-path peak and the complex correlation of the
/// echo window after it. It holds no audio sample; its `Debug` output shows only sizes.
#[derive(Clone, PartialEq)]
pub struct EchoProfile {
    direct_lag: usize,
    direct_magnitude: f32,
    bins: Vec<Bin>,
}

impl std::fmt::Debug for EchoProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EchoProfile")
            .field("direct_lag", &self.direct_lag)
            .field("bins", &self.bins.len())
            .finish_non_exhaustive()
    }
}

impl EchoProfile {
    /// Lag of the direct speaker-to-microphone peak within the frame.
    #[must_use]
    pub const fn direct_lag(&self) -> usize {
        self.direct_lag
    }

    /// Magnitude of the direct-path peak.
    #[must_use]
    pub const fn direct_magnitude(&self) -> f32 {
        self.direct_magnitude
    }

    /// Number of echo bins (the echo window length in lags).
    #[must_use]
    pub fn len(&self) -> usize {
        self.bins.len()
    }

    /// Whether the echo window is empty (never for a validated configuration).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bins.is_empty()
    }

    /// Magnitude of echo bin `k`, or `None` past the window.
    #[must_use]
    pub fn magnitude(&self, k: usize) -> Option<f32> {
        self.bins.get(k).map(|b| b.magnitude())
    }

    /// Magnitude of the complex change of echo bin `k` against the same bin of `other` (for
    /// example a direct-path-only reference), or `None` past either window.
    #[must_use]
    pub fn change_magnitude(&self, other: &Self, k: usize) -> Option<f32> {
        let a = self.bins.get(k)?;
        let b = other.bins.get(k)?;
        Some(a.distance_squared(*b).sqrt())
    }

    /// The echo bin with the largest magnitude, or `None` for an empty window.
    #[must_use]
    pub fn peak_bin(&self) -> Option<usize> {
        argmax(self.bins.iter().map(|b| b.magnitude()))
    }

    pub(crate) fn bins(&self) -> &[Bin] {
        &self.bins
    }
}

/// Correlates bounded frames with the chirp of one configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct EchoAnalyzer {
    chirp: Chirp,
    guard_lags: usize,
    echo_lags: usize,
    frame_len: usize,
}

impl EchoAnalyzer {
    /// Builds the analyser and its chirp for a validated configuration.
    #[must_use]
    pub fn new(config: &SonarConfig) -> Self {
        Self {
            chirp: Chirp::generate(config),
            guard_lags: config.guard_lags(),
            echo_lags: config.echo_lags().min(MAX_ECHO_LAGS),
            frame_len: config.frame_len(),
        }
    }

    /// The chirp the adapter plays once per frame.
    #[must_use]
    pub const fn chirp(&self) -> &Chirp {
        &self.chirp
    }

    /// Exact number of samples of one frame.
    #[must_use]
    pub const fn frame_len(&self) -> usize {
        self.frame_len
    }

    /// Number of echo bins of every profile.
    #[must_use]
    pub const fn echo_lags(&self) -> usize {
        self.echo_lags
    }

    /// Lags skipped after the direct-path peak.
    #[must_use]
    pub const fn guard_lags(&self) -> usize {
        self.guard_lags
    }

    /// Lag within the frame of echo bin `k` for a direct path at `direct_lag`.
    #[must_use]
    pub fn lag_of_bin(&self, direct_lag: usize, k: usize) -> usize {
        direct_lag.saturating_add(self.guard_lags).saturating_add(k)
    }

    /// Checks the frame, then computes its echo profile. Reads the frame only; keeps no sample.
    ///
    /// # Errors
    ///
    /// A [`FrameFault`] when the frame has the wrong length, a non-finite or clipped sample, or
    /// is digital silence.
    pub fn analyze(&self, frame: &[f32]) -> Result<EchoProfile, FrameFault> {
        self.check(frame)?;
        let (direct_lag, direct_magnitude) = self.direct_path(frame);
        let mut bins = Vec::with_capacity(self.echo_lags);
        for k in 0..self.echo_lags {
            let (re, im) = self.chirp.correlate(frame, self.lag_of_bin(direct_lag, k));
            bins.push(Bin { re, im });
        }
        Ok(EchoProfile {
            direct_lag,
            direct_magnitude,
            bins,
        })
    }

    /// Mean correlation power per lag of a frame recorded without emission: the noise floor
    /// of the matched filter, used by the calibration SNR gate.
    ///
    /// # Errors
    ///
    /// The same [`FrameFault`]s as [`EchoAnalyzer::analyze`].
    pub fn noise_power(&self, frame: &[f32]) -> Result<f32, FrameFault> {
        self.check(frame)?;
        let lags = self
            .frame_len
            .saturating_sub(self.chirp.len())
            .saturating_add(1);
        let mut sum = 0.0_f32;
        for lag in 0..lags {
            let (re, im) = self.chirp.correlate(frame, lag);
            sum += re * re + im * im;
        }
        Ok(sum / lags.max(1) as f32)
    }

    fn check(&self, frame: &[f32]) -> Result<(), FrameFault> {
        if frame.len() != self.frame_len {
            return Err(FrameFault::WrongLength);
        }
        let mut energy = 0.0_f32;
        for &x in frame {
            if !x.is_finite() {
                return Err(FrameFault::NonFinite);
            }
            if x.abs() >= CLIP_LEVEL {
                return Err(FrameFault::Clipped);
            }
            energy += x * x;
        }
        let rms = (energy / frame.len().max(1) as f32).sqrt();
        if rms < SILENCE_RMS {
            return Err(FrameFault::Silent);
        }
        Ok(())
    }

    /// The strongest correlation in the first [`DIRECT_SEARCH_LAGS`] lags. On a laptop the
    /// speaker-to-microphone path is a few centimetres and dominates every echo; if a reflector
    /// ever won instead, the calibration refuses with `UnstableLatency` when the pick moves
    /// between frames, and at run time a level change over `DIRECT_TOLERANCE_DB` is `Unknown`
    /// (ADR 2026-12-19 item (8)); PR 5 checks the assumption on real hardware.
    fn direct_path(&self, frame: &[f32]) -> (usize, f32) {
        let magnitudes = (0..DIRECT_SEARCH_LAGS).map(|lag| {
            let (re, im) = self.chirp.correlate(frame, lag);
            re.hypot(im)
        });
        let mut best = (0, 0.0_f32);
        for (lag, magnitude) in magnitudes.enumerate() {
            if magnitude > best.1 {
                best = (lag, magnitude);
            }
        }
        best
    }
}

/// Index of the largest finite value, or `None` when there is none.
pub(crate) fn argmax(values: impl Iterator<Item = f32>) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, v) in values.enumerate() {
        if !v.is_finite() {
            continue;
        }
        match best {
            Some((_, b)) if b >= v => {}
            _ => best = Some((i, v)),
        }
    }
    best.map(|(i, _)| i)
}
