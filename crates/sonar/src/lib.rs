//! Pure DSP of the experimental, opt-in ultrasonic sonar presence sensing (GitHub #819; ADR
//! 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing"; `Docs/SONAR_CRATE.md`).
//!
//! - [`config`]: validated band (never below [`BAND_FLOOR_HZ`], with a spectral margin that
//!   keeps the fades' leakage under the floor [`MIN_OUT_OF_BAND_REJECTION_DB`] down), amplitude cap
//!   ([`MAX_AMPLITUDE`]), chirp and fade lengths, echo range; every buffer bound.
//! - [`chirp`]: [`Chirp`], the linear FMCW chirp with raised-cosine fades and its matched-filter
//!   templates.
//! - [`profile`]: [`EchoAnalyzer`] and [`EchoProfile`], the complex matched-filter echo profile
//!   of one bounded frame, aligned on the direct speaker-to-microphone path.
//! - [`calibration`]: [`Calibrator`] and [`Baseline`], the empty-room reference and its gates
//!   (band passed, echo SNR, still room, stable latency).
//! - [`estimator`]: [`PresenceEstimator`], the [`Verdict`] with hysteresis and the coarse
//!   approach / leave trend.
//! - [`hint`]: [`SonarHint`], the only actions a verdict may ask for. The sonar never unlocks.
//!
//! `std` only: no dependency, no audio, file or network I/O, no clock, no thread, no logging.
//! The crate reads the frames it is given and keeps no audio sample; only a [`Verdict`] and a
//! bounded scalar ([`PresenceEstimator::change_permille`]) leave it.

#![forbid(unsafe_code)]

pub mod calibration;
pub mod chirp;
pub mod config;
pub mod estimator;
pub mod hint;
pub mod profile;

pub use calibration::{
    Baseline, CalibrationError, Calibrator, MAX_BASELINE_VARIATION, MAX_CALIBRATION_PINGS,
    MAX_CALIBRATION_SILENCES, MAX_DIRECT_JITTER_LAGS, MIN_CALIBRATION_PINGS,
    MIN_CALIBRATION_SILENCES, MIN_DIRECT_SNR_DB, MIN_ECHO_SNR_DB,
};
pub use chirp::Chirp;
pub use config::{
    spectral_margin_hz, ConfigError, SampleRate, SonarConfig, BAND_CEILING_HZ, BAND_FLOOR_HZ,
    DEFAULT_AMPLITUDE, DEFAULT_CHIRP_MS, DEFAULT_END_HZ, DEFAULT_FADE_MS, DEFAULT_RANGE_CM,
    DEFAULT_START_HZ, DIRECT_SEARCH_LAGS, MAX_AMPLITUDE, MAX_CHIRP_MS, MAX_CHIRP_SAMPLES,
    MAX_ECHO_LAGS, MAX_FRAME_SAMPLES, MAX_GUARD_LAGS, MAX_RANGE_CM, MAX_SAMPLE_RATE_HZ,
    MIN_BANDWIDTH_HZ, MIN_CHIRP_MS, MIN_FADE_MS, MIN_OUT_OF_BAND_REJECTION_DB, MIN_RANGE_CM,
    NYQUIST_GUARD_HZ, SPECTRAL_MARGIN_HZ_MS, SPEED_OF_SOUND_M_S,
};
pub use estimator::{
    EstimatorConfig, EstimatorConfigError, PresenceEstimator, UnknownCause, Verdict,
    DEFAULT_ENTER_CHANGE, DEFAULT_ENTER_FRAMES, DEFAULT_EXIT_CHANGE, DEFAULT_EXIT_FRAMES,
    DIRECT_TOLERANCE_DB, MAX_CHANGE_THRESHOLD, MAX_HYSTERESIS_FRAMES, MIN_TREND_FIT,
    MIN_TREND_LAGS_PER_FRAME, MOTION_NOISE_RATIO, TREND_FRAMES, TREND_MIN_NOISE_MULTIPLE,
};
pub use hint::{hint_for, SonarHint};
pub use profile::{EchoAnalyzer, EchoProfile, FrameFault, CLIP_LEVEL, SILENCE_RMS};
