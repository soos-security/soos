//! Linear FMCW chirp with raised-cosine fades and a hard amplitude cap.
//!
//! The emitted waveform is `amplitude * w(t) * cos(theta(t))`, where `theta` sweeps linearly
//! from the start to the end frequency and `w` rises and falls with a raised cosine over the
//! fade length, so the first and last samples are exactly zero: consecutive pings never click
//! (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", item (2)).

use std::f32::consts::{PI, TAU};

use crate::config::{SonarConfig, MAX_AMPLITUDE, MAX_CHIRP_SAMPLES};

/// One generated chirp: the samples the adapter plays and the unit-gain matched-filter
/// templates (in phase and in quadrature, Hann-tapered) the analyser correlates the capture with.
#[derive(Clone, PartialEq)]
pub struct Chirp {
    emission: Vec<f32>,
    template_i: Vec<f32>,
    template_q: Vec<f32>,
    config: SonarConfig,
}

impl std::fmt::Debug for Chirp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chirp")
            .field("len", &self.emission.len())
            .field("start_hz", &self.config.start_hz())
            .field("end_hz", &self.config.end_hz())
            .finish_non_exhaustive()
    }
}

impl Chirp {
    /// Generates the chirp of a validated configuration. The length is bounded by
    /// [`MAX_CHIRP_SAMPLES`]; every emitted sample is finite and at most
    /// `min(config.amplitude(), MAX_AMPLITUDE)` in magnitude.
    #[must_use]
    pub fn generate(config: &SonarConfig) -> Self {
        let len = config.chirp_len().min(MAX_CHIRP_SAMPLES);
        let amplitude = config.amplitude().clamp(0.0, MAX_AMPLITUDE);
        let mut emission = Vec::with_capacity(len);
        let mut template_i = Vec::with_capacity(len);
        let mut template_q = Vec::with_capacity(len);
        let mut window_energy = 0.0_f32;
        let last = len.saturating_sub(1).max(1) as f32;
        for n in 0..len {
            let t = n as f32;
            let w = window_at(config, t);
            let angle = phase_at(config, t);
            // The templates carry a full Hann taper on top of the fades (a mismatched filter):
            // it lowers the range sidelobes of the strong direct path under the weak echoes,
            // at the cost of a main lobe twice as wide (covered by `guard_lags`).
            let taper = 0.5 * (1.0 - (TAU * t / last).cos());
            window_energy += w * w * taper;
            emission.push(clamp_amplitude(amplitude * w * angle.cos(), amplitude));
            template_i.push(taper * w * angle.cos());
            template_q.push(taper * w * angle.sin());
        }
        // Unit gain: correlating the emission with the templates at its own lag gives a
        // magnitude close to the emitted amplitude (sum of w^2 taper cos^2 is about half of
        // the sum of w^2 taper).
        let scale = if window_energy > 0.0 {
            2.0 / window_energy
        } else {
            0.0
        };
        for value in template_i.iter_mut().chain(template_q.iter_mut()) {
            *value *= scale;
        }
        Self {
            emission,
            template_i,
            template_q,
            config: *config,
        }
    }

    /// The samples to play, one ping, mono. The adapter plays silence between pings.
    #[must_use]
    pub fn emission(&self) -> &[f32] {
        &self.emission
    }

    /// Chirp length in samples.
    #[must_use]
    pub fn len(&self) -> usize {
        self.emission.len()
    }

    /// Whether the chirp is empty (never for a validated configuration).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.emission.is_empty()
    }

    /// The configuration the chirp was generated from.
    #[must_use]
    pub const fn config(&self) -> &SonarConfig {
        &self.config
    }

    /// The continuous emitted waveform at a fractional sample time `t` (zero outside the
    /// chirp). Used by the self-test and by simulations to place an echo at a fractional delay.
    #[must_use]
    pub fn waveform_at(&self, t: f32) -> f32 {
        let last = self.emission.len().saturating_sub(1) as f32;
        if !t.is_finite() || t < 0.0 || t > last {
            return 0.0;
        }
        let amplitude = self.config.amplitude().clamp(0.0, MAX_AMPLITUDE);
        clamp_amplitude(
            amplitude * window_at(&self.config, t) * phase_at(&self.config, t).cos(),
            amplitude,
        )
    }

    /// Complex correlation of `frame` with the templates at `lag`: `sum x[lag + i] * conj(c[i])`.
    /// Returns zero when the frame is too short (the analyser checks the length first).
    pub(crate) fn correlate(&self, frame: &[f32], lag: usize) -> (f32, f32) {
        let Some(window) = frame.get(lag..) else {
            return (0.0, 0.0);
        };
        let mut re = 0.0_f32;
        let mut im = 0.0_f32;
        for ((x, ci), cq) in window
            .iter()
            .zip(self.template_i.iter())
            .zip(self.template_q.iter())
        {
            re += x * ci;
            im -= x * cq;
        }
        (re, im)
    }
}

/// Raised-cosine fade window at fractional sample time `t`.
fn window_at(config: &SonarConfig, t: f32) -> f32 {
    let fade = config.fade_len() as f32;
    let last = config.chirp_len().saturating_sub(1) as f32;
    if fade <= 0.0 || t < 0.0 || t > last {
        return 0.0;
    }
    let from_edge = t.min(last - t);
    if from_edge >= fade {
        1.0
    } else {
        0.5 * (1.0 - (PI * from_edge / fade).cos())
    }
}

/// Phase of the linear sweep at fractional sample time `t`, wrapped to one turn so the f32
/// precision does not degrade along the chirp.
fn phase_at(config: &SonarConfig, t: f32) -> f32 {
    let rate = config.sample_rate().hz() as f32;
    let start = config.start_hz() as f32;
    let end = config.end_hz() as f32;
    let duration = config.chirp_len().saturating_sub(1).max(1) as f32 / rate;
    let seconds = t / rate;
    let sweep = (end - start) / duration;
    let cycles = start * seconds + 0.5 * sweep * seconds * seconds;
    TAU * (cycles - cycles.floor())
}

/// Final guard of the amplitude cap (also maps a non-finite value to silence).
fn clamp_amplitude(value: f32, cap: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-cap, cap)
    } else {
        0.0
    }
}
