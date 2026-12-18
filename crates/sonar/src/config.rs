//! Validated sonar configuration: band, amplitude cap, chirp length, fades and echo range.
//!
//! Every derived buffer length is bounded by a constant of this module, whatever the input, so
//! no allocation of the crate is proportional to an untrusted value (ADR 2026-12-19
//! "Experimental Ultrasonic Sonar Presence Sensing", items (2) and (6)).

/// Lowest frequency the chirp may contain, in hertz. Nothing is ever emitted below it, so the
/// fundamental of the signal stays above the hearing range of most adults (ADR item (2)).
pub const BAND_FLOOR_HZ: u32 = 18_000;

/// Highest frequency the chirp may contain, in hertz.
pub const BAND_CEILING_HZ: u32 = 22_000;

/// Distance kept between the top of the chirp and the Nyquist frequency, in hertz, so the
/// anti-aliasing filters of the sound card do not cut the band.
pub const NYQUIST_GUARD_HZ: u32 = 1_000;

/// Smallest swept bandwidth, in hertz (range resolution about 17 cm).
pub const MIN_BANDWIDTH_HZ: u32 = 1_000;

/// Hard cap of the emitted sample amplitude: 0.1 of full scale, that is -20 dBFS. The adapter
/// never raises the sink volume, so this cap bounds the emitted level at any system volume.
pub const MAX_AMPLITUDE: f32 = 0.1;

/// Default emitted amplitude: 0.05 of full scale (about -26 dBFS).
pub const DEFAULT_AMPLITUDE: f32 = 0.05;

/// Default chirp start, in hertz (the floor plus the spectral margin of the default 2 ms fade).
pub const DEFAULT_START_HZ: u32 = 18_750;

/// Default chirp end, in hertz.
pub const DEFAULT_END_HZ: u32 = 20_750;

/// Spectral margin constant, in hertz times milliseconds. A raised-cosine fade of `fade_ms`
/// spreads the chirp's energy over about `1 / fade` around its ends, so the sweep must start at
/// least [`spectral_margin_hz`]`(fade_ms) = ceil(SPECTRAL_MARGIN_HZ_MS / fade_ms)` above
/// [`BAND_FLOOR_HZ`] and end at least as far under the top limit of the rate.
pub const SPECTRAL_MARGIN_HZ_MS: u32 = 1_500;

/// The spectral guarantee every accepted configuration meets (measured, test SON4): the DFT
/// magnitude of the emitted chirp at every frequency from 100 Hz up to [`BAND_FLOOR_HZ`],
/// sampled every 50 Hz, stays at least this many decibels under its largest in-band magnitude.
pub const MIN_OUT_OF_BAND_REJECTION_DB: f32 = 40.0;

/// Shortest chirp, in milliseconds.
pub const MIN_CHIRP_MS: u32 = 5;

/// Longest chirp, in milliseconds.
pub const MAX_CHIRP_MS: u32 = 20;

/// Default chirp length, in milliseconds.
pub const DEFAULT_CHIRP_MS: u32 = 10;

/// Shortest raised-cosine fade at each end of the chirp, in milliseconds. A chirp that starts
/// or stops abruptly spreads energy into the audible band and is heard as a click.
pub const MIN_FADE_MS: u32 = 1;

/// Default fade length at each end of the chirp, in milliseconds.
pub const DEFAULT_FADE_MS: u32 = 2;

/// Shortest echo range covered after the direct path, in centimetres.
pub const MIN_RANGE_CM: u32 = 30;

/// Longest echo range covered after the direct path, in centimetres.
pub const MAX_RANGE_CM: u32 = 200;

/// Default echo range, in centimetres (a person sitting at a laptop).
pub const DEFAULT_RANGE_CM: u32 = 120;

/// Speed of sound used to convert a range into lags, in metres per second (air, about 20 °C).
pub const SPEED_OF_SOUND_M_S: u32 = 343;

/// Number of lags searched for the direct speaker-to-microphone path at the start of a frame.
/// The adapter aligns each captured frame on the emission within this many samples.
pub const DIRECT_SEARCH_LAGS: usize = 512;

/// Highest supported sample rate, in hertz.
pub const MAX_SAMPLE_RATE_HZ: u32 = 48_000;

/// Upper bound of the chirp length, in samples (`MAX_CHIRP_MS` at `MAX_SAMPLE_RATE_HZ`).
pub const MAX_CHIRP_SAMPLES: usize = 960;

/// Upper bound of the guard after the direct path, in lags (`3 * rate / MIN_BANDWIDTH_HZ`).
pub const MAX_GUARD_LAGS: usize = 144;

/// Upper bound of the echo window, in lags (`MAX_RANGE_CM` round trip at the highest rate).
pub const MAX_ECHO_LAGS: usize = 576;

/// Upper bound of one analysed frame, in samples.
pub const MAX_FRAME_SAMPLES: usize = 2_304;

/// Supported capture and playback sample rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleRate {
    /// 44.1 kHz.
    Hz44100,
    /// 48 kHz.
    Hz48000,
}

impl SampleRate {
    /// The rate in hertz.
    #[must_use]
    pub const fn hz(self) -> u32 {
        match self {
            Self::Hz44100 => 44_100,
            Self::Hz48000 => 48_000,
        }
    }

    /// Highest chirp frequency this rate supports, in hertz.
    #[must_use]
    pub const fn max_chirp_hz(self) -> u32 {
        let limit = (self.hz() / 2).saturating_sub(NYQUIST_GUARD_HZ);
        if limit < BAND_CEILING_HZ {
            limit
        } else {
            BAND_CEILING_HZ
        }
    }
}

/// Why a [`SonarConfig`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    /// The chirp starts below [`BAND_FLOOR_HZ`].
    BelowBandFloor,
    /// The chirp ends above [`BAND_CEILING_HZ`] or too close to the Nyquist frequency.
    AboveBandCeiling,
    /// The swept bandwidth is below [`MIN_BANDWIDTH_HZ`] or the band is reversed.
    BandTooNarrow,
    /// The amplitude is not finite, not positive, or above [`MAX_AMPLITUDE`].
    Amplitude,
    /// The chirp length is outside `MIN_CHIRP_MS..=MAX_CHIRP_MS`.
    ChirpLength,
    /// The fade is shorter than [`MIN_FADE_MS`] or longer than a quarter of the chirp.
    Fade,
    /// The sweep starts less than [`spectral_margin_hz`] above [`BAND_FLOOR_HZ`], or ends less
    /// than that under the top limit of the rate: the fades would leak under the band floor
    /// (or past the Nyquist guard) more than [`MIN_OUT_OF_BAND_REJECTION_DB`] allows.
    SpectralMargin,
    /// The echo range is outside `MIN_RANGE_CM..=MAX_RANGE_CM`.
    Range,
}

/// A validated sonar configuration. Build it with [`SonarConfig::new`] or take the default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarConfig {
    sample_rate: SampleRate,
    start_hz: u32,
    end_hz: u32,
    chirp_ms: u32,
    fade_ms: u32,
    amplitude: f32,
    range_cm: u32,
}

impl Default for SonarConfig {
    fn default() -> Self {
        Self {
            sample_rate: SampleRate::Hz48000,
            start_hz: DEFAULT_START_HZ,
            end_hz: DEFAULT_END_HZ,
            chirp_ms: DEFAULT_CHIRP_MS,
            fade_ms: DEFAULT_FADE_MS,
            amplitude: DEFAULT_AMPLITUDE,
            range_cm: DEFAULT_RANGE_CM,
        }
    }
}

impl SonarConfig {
    /// Validates every bound; nothing out of range is ever clamped silently.
    ///
    /// # Errors
    ///
    /// The first [`ConfigError`] found, in the order of the parameters.
    pub fn new(
        sample_rate: SampleRate,
        start_hz: u32,
        end_hz: u32,
        chirp_ms: u32,
        fade_ms: u32,
        amplitude: f32,
        range_cm: u32,
    ) -> Result<Self, ConfigError> {
        if start_hz < BAND_FLOOR_HZ {
            return Err(ConfigError::BelowBandFloor);
        }
        if end_hz > sample_rate.max_chirp_hz() {
            return Err(ConfigError::AboveBandCeiling);
        }
        if end_hz.saturating_sub(start_hz) < MIN_BANDWIDTH_HZ {
            return Err(ConfigError::BandTooNarrow);
        }
        if !amplitude.is_finite() || amplitude <= 0.0 || amplitude > MAX_AMPLITUDE {
            return Err(ConfigError::Amplitude);
        }
        if !(MIN_CHIRP_MS..=MAX_CHIRP_MS).contains(&chirp_ms) {
            return Err(ConfigError::ChirpLength);
        }
        if fade_ms < MIN_FADE_MS || fade_ms > chirp_ms / 4 {
            return Err(ConfigError::Fade);
        }
        let margin = spectral_margin_hz(fade_ms);
        if start_hz < BAND_FLOOR_HZ.saturating_add(margin)
            || end_hz > sample_rate.max_chirp_hz().saturating_sub(margin)
        {
            return Err(ConfigError::SpectralMargin);
        }
        if !(MIN_RANGE_CM..=MAX_RANGE_CM).contains(&range_cm) {
            return Err(ConfigError::Range);
        }
        Ok(Self {
            sample_rate,
            start_hz,
            end_hz,
            chirp_ms,
            fade_ms,
            amplitude,
            range_cm,
        })
    }

    /// The sample rate.
    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    /// Chirp start frequency, in hertz.
    #[must_use]
    pub const fn start_hz(&self) -> u32 {
        self.start_hz
    }

    /// Chirp end frequency, in hertz.
    #[must_use]
    pub const fn end_hz(&self) -> u32 {
        self.end_hz
    }

    /// Emitted amplitude (fraction of full scale, at most [`MAX_AMPLITUDE`]).
    #[must_use]
    pub const fn amplitude(&self) -> f32 {
        self.amplitude
    }

    /// Echo range covered after the direct path, in centimetres.
    #[must_use]
    pub const fn range_cm(&self) -> u32 {
        self.range_cm
    }

    /// Chirp length in samples (at most [`MAX_CHIRP_SAMPLES`]).
    #[must_use]
    pub fn chirp_len(&self) -> usize {
        ms_to_samples(self.sample_rate.hz(), self.chirp_ms).min(MAX_CHIRP_SAMPLES)
    }

    /// Length of each raised-cosine fade in samples (at most a quarter of the chirp).
    #[must_use]
    pub fn fade_len(&self) -> usize {
        ms_to_samples(self.sample_rate.hz(), self.fade_ms).min(self.chirp_len() / 4)
    }

    /// Lags skipped after the direct-path peak: the half main lobe of the Hann-tapered matched
    /// filter (`2 * rate / bandwidth`) plus a half of it again for its first sidelobes,
    /// `3 * rate / bandwidth`, rounded up (at most [`MAX_GUARD_LAGS`]).
    #[must_use]
    pub fn guard_lags(&self) -> usize {
        let bandwidth = self.end_hz.saturating_sub(self.start_hz).max(1);
        let lags = self.sample_rate.hz().saturating_mul(3).div_ceil(bandwidth);
        usize::try_from(lags)
            .unwrap_or(MAX_GUARD_LAGS)
            .min(MAX_GUARD_LAGS)
    }

    /// Lags of the echo window: the round trip of `range_cm` (at most [`MAX_ECHO_LAGS`]).
    #[must_use]
    pub fn echo_lags(&self) -> usize {
        // 2 * range_cm * rate / (343 m/s * 100 cm/m), rounded up; at most 2 * 200 * 48_000.
        let numerator = u64::from(self.range_cm)
            .saturating_mul(2)
            .saturating_mul(u64::from(self.sample_rate.hz()));
        let denominator = u64::from(SPEED_OF_SOUND_M_S).saturating_mul(100);
        let lags = numerator.div_ceil(denominator);
        usize::try_from(lags)
            .unwrap_or(MAX_ECHO_LAGS)
            .min(MAX_ECHO_LAGS)
    }

    /// Samples of one analysed frame: the direct-path search, the guard, the echo window and
    /// the chirp itself (at most [`MAX_FRAME_SAMPLES`]).
    #[must_use]
    pub fn frame_len(&self) -> usize {
        DIRECT_SEARCH_LAGS
            .saturating_add(self.guard_lags())
            .saturating_add(self.echo_lags())
            .saturating_add(self.chirp_len())
            .saturating_sub(1)
            .min(MAX_FRAME_SAMPLES)
    }
}

/// Distance the sweep keeps from [`BAND_FLOOR_HZ`] and from the top limit of the rate for a
/// fade of `fade_ms`: `ceil(SPECTRAL_MARGIN_HZ_MS / fade_ms)` (1 500 Hz at 1 ms, 750 Hz at 2 ms,
/// 500 Hz at 3 ms). A zero fade gets the 1 ms margin.
#[must_use]
pub const fn spectral_margin_hz(fade_ms: u32) -> u32 {
    let fade = if fade_ms == 0 { 1 } else { fade_ms };
    SPECTRAL_MARGIN_HZ_MS.div_ceil(fade)
}

/// `rate * ms / 1000` without overflow.
fn ms_to_samples(rate_hz: u32, ms: u32) -> usize {
    let samples = u64::from(rate_hz).saturating_mul(u64::from(ms)) / 1_000;
    usize::try_from(samples).unwrap_or(usize::MAX)
}
