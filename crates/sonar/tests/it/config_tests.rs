//! SON1, SON2: validated configuration and bounded derived lengths.

use proptest::prelude::*;
use soos_sonar::{
    spectral_margin_hz, ConfigError, SampleRate, SonarConfig, BAND_FLOOR_HZ, DEFAULT_AMPLITUDE,
    DIRECT_SEARCH_LAGS, MAX_AMPLITUDE, MAX_CHIRP_MS, MAX_CHIRP_SAMPLES, MAX_ECHO_LAGS,
    MAX_FRAME_SAMPLES, MAX_GUARD_LAGS, MAX_RANGE_CM, MIN_CHIRP_MS, MIN_RANGE_CM,
};

fn cfg(
    rate: SampleRate,
    start: u32,
    end: u32,
    ms: u32,
    fade: u32,
    amp: f32,
    range: u32,
) -> Result<SonarConfig, ConfigError> {
    SonarConfig::new(rate, start, end, ms, fade, amp, range)
}

/// SON1: the band floor, the ceiling under Nyquist, the bandwidth, the amplitude cap, the chirp
/// and fade lengths and the range are all enforced; nothing is clamped silently.
#[test]
fn test_son1_config_bounds_are_enforced() {
    use SampleRate::{Hz44100, Hz48000};
    assert!(cfg(Hz48000, 18_750, 20_750, 10, 2, DEFAULT_AMPLITUDE, 120).is_ok());
    assert_eq!(
        SonarConfig::default(),
        cfg(Hz48000, 18_750, 20_750, 10, 2, 0.05, 120).unwrap()
    );
    assert_eq!(
        cfg(Hz48000, BAND_FLOOR_HZ - 1, 20_500, 10, 2, 0.05, 120),
        Err(ConfigError::BelowBandFloor)
    );
    assert_eq!(
        cfg(Hz48000, 17_000, 20_500, 10, 2, 0.05, 120),
        Err(ConfigError::BelowBandFloor)
    );
    assert_eq!(
        cfg(Hz48000, 19_000, 22_001, 10, 2, 0.05, 120),
        Err(ConfigError::AboveBandCeiling)
    );
    // 44.1 kHz: Nyquist 22 050 Hz minus the 1 kHz guard.
    assert_eq!(
        cfg(Hz44100, 19_000, 21_100, 10, 2, 0.05, 120),
        Err(ConfigError::AboveBandCeiling)
    );
    // 44.1 kHz, 2 ms fade: the top must also stay 750 Hz under 21 050 Hz.
    assert!(cfg(Hz44100, 19_000, 20_300, 10, 2, 0.05, 120).is_ok());
    assert_eq!(
        cfg(Hz44100, 19_000, 20_301, 10, 2, 0.05, 120),
        Err(ConfigError::SpectralMargin)
    );
    assert_eq!(
        cfg(Hz48000, 19_000, 19_999, 10, 2, 0.05, 120),
        Err(ConfigError::BandTooNarrow)
    );
    assert_eq!(
        cfg(Hz48000, 21_000, 19_000, 10, 2, 0.05, 120),
        Err(ConfigError::BandTooNarrow)
    );
    for amp in [
        0.0,
        -0.01,
        MAX_AMPLITUDE + 0.001,
        1.0,
        f32::NAN,
        f32::INFINITY,
    ] {
        assert_eq!(
            cfg(Hz48000, 18_750, 20_750, 10, 2, amp, 120),
            Err(ConfigError::Amplitude),
            "{amp}"
        );
    }
    assert!(cfg(Hz48000, 18_750, 20_750, 10, 2, MAX_AMPLITUDE, 120).is_ok());
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, MIN_CHIRP_MS - 1, 1, 0.05, 120),
        Err(ConfigError::ChirpLength)
    );
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, MAX_CHIRP_MS + 1, 2, 0.05, 120),
        Err(ConfigError::ChirpLength)
    );
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, 10, 0, 0.05, 120),
        Err(ConfigError::Fade),
        "no fade clicks"
    );
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, 10, 3, 0.05, 120),
        Err(ConfigError::Fade),
        "fade above a quarter"
    );
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, 10, 2, 0.05, MIN_RANGE_CM - 1),
        Err(ConfigError::Range)
    );
    assert_eq!(
        cfg(Hz48000, 18_750, 20_750, 10, 2, 0.05, MAX_RANGE_CM + 1),
        Err(ConfigError::Range)
    );
}

/// SON1: the spectral margin `ceil(1500 / fade_ms)` above the floor and under the top limit.
/// The three configurations of the candid review that leaked -8 to -12 dB under 18 kHz (start
/// at the floor, 1 ms fade) are refused.
#[test]
fn test_son1_spectral_margin_is_enforced() {
    use SampleRate::{Hz44100, Hz48000};
    assert_eq!(spectral_margin_hz(1), 1_500);
    assert_eq!(spectral_margin_hz(2), 750);
    assert_eq!(spectral_margin_hz(3), 500);
    assert_eq!(spectral_margin_hz(4), 375);
    assert_eq!(spectral_margin_hz(5), 300);
    assert_eq!(spectral_margin_hz(0), 1_500);
    for (rate, start, end, ms, fade) in [
        (Hz48000, 18_000, 19_000, 5, 1),
        (Hz48000, 18_000, 20_000, 10, 1),
        (Hz44100, 18_000, 19_050, 5, 1),
    ] {
        assert_eq!(
            cfg(rate, start, end, ms, fade, 0.05, 120),
            Err(ConfigError::SpectralMargin),
            "{rate:?} {start}-{end} {ms} ms fade {fade} ms"
        );
    }
    assert_eq!(
        cfg(Hz48000, 19_499, 21_000, 10, 1, 0.05, 120),
        Err(ConfigError::SpectralMargin)
    );
    assert!(cfg(Hz48000, 19_500, 20_500, 10, 1, 0.05, 120).is_ok());
    assert_eq!(
        cfg(Hz48000, 18_749, 20_750, 10, 2, 0.05, 120),
        Err(ConfigError::SpectralMargin)
    );
    assert_eq!(
        cfg(Hz48000, 19_000, 21_251, 10, 2, 0.05, 120),
        Err(ConfigError::SpectralMargin)
    );
    assert!(cfg(Hz48000, 19_000, 21_250, 10, 2, 0.05, 120).is_ok());
    let d = SonarConfig::default();
    assert_eq!(
        SonarConfig::new(Hz48000, d.start_hz(), d.end_hz(), 10, 2, d.amplitude(), 120),
        Ok(d),
        "the default stays valid"
    );
}

/// SON1: the default lengths (48 kHz, 10 ms, 2 kHz sweep, 120 cm).
#[test]
fn test_son1_default_derived_lengths() {
    let c = SonarConfig::default();
    assert_eq!(c.chirp_len(), 480);
    assert_eq!(c.fade_len(), 96);
    assert_eq!(c.guard_lags(), 72);
    assert_eq!(c.echo_lags(), 336);
    assert_eq!(c.frame_len(), DIRECT_SEARCH_LAGS + 72 + 336 + 480 - 1);
}

fn any_config() -> impl Strategy<Value = SonarConfig> {
    (
        prop::bool::ANY,
        18_000u32..21_000,
        1_000u32..4_000,
        MIN_CHIRP_MS..=MAX_CHIRP_MS,
        1u32..=5,
        0.001f32..=MAX_AMPLITUDE,
        MIN_RANGE_CM..=MAX_RANGE_CM,
    )
        .prop_filter_map("valid", |(r, start, width, ms, fade, amp, range)| {
            let rate = if r {
                SampleRate::Hz48000
            } else {
                SampleRate::Hz44100
            };
            SonarConfig::new(rate, start, start + width, ms, fade, amp, range).ok()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// SON2: every buffer length derived from any valid configuration is under its constant.
    #[test]
    fn test_son2_derived_lengths_are_bounded(c in any_config()) {
        prop_assert!(c.chirp_len() <= MAX_CHIRP_SAMPLES && c.chirp_len() > 0);
        prop_assert!(c.fade_len() >= 1 && c.fade_len() * 4 <= c.chirp_len());
        prop_assert!(c.guard_lags() <= MAX_GUARD_LAGS && c.guard_lags() > 0);
        prop_assert!(c.echo_lags() <= MAX_ECHO_LAGS && c.echo_lags() > 0);
        prop_assert_eq!(
            c.frame_len(),
            DIRECT_SEARCH_LAGS + c.guard_lags() + c.echo_lags() + c.chirp_len() - 1
        );
        prop_assert!(c.frame_len() <= MAX_FRAME_SAMPLES);
    }
}
