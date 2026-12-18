//! SON3, SON4: amplitude cap, click-free fades and no energy in the audible band.

use proptest::prelude::*;
use soos_sonar::{
    Chirp, SampleRate, SonarConfig, BAND_FLOOR_HZ, MAX_AMPLITUDE, MIN_OUT_OF_BAND_REJECTION_DB,
};

/// Magnitude of the DFT of `x` at `freq` (single bin, direct sum).
fn dft_magnitude(x: &[f32], freq: f32, rate: f32) -> f32 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &v) in x.iter().enumerate() {
        let a = -2.0 * std::f64::consts::PI * f64::from(freq) * n as f64 / f64::from(rate);
        re += f64::from(v) * a.cos();
        im += f64::from(v) * a.sin();
    }
    re.hypot(im) as f32
}

/// SON3: the default chirp starts and ends at zero, never exceeds the configured amplitude,
/// and peaks close to it.
#[test]
fn test_son3_chirp_is_capped_and_starts_and_ends_at_zero() {
    let config = SonarConfig::default();
    let chirp = Chirp::generate(&config);
    let s = chirp.emission();
    assert_eq!(s.len(), config.chirp_len());
    assert!(
        s[0].abs() < 1e-6 && s[s.len() - 1].abs() < 1e-6,
        "raised-cosine fade ends at zero"
    );
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(
        peak <= config.amplitude() && peak > 0.9 * config.amplitude(),
        "peak {peak}"
    );
    assert_eq!(chirp.waveform_at(-1.0), 0.0);
    assert_eq!(chirp.waveform_at(s.len() as f32), 0.0);
    assert_eq!(chirp.waveform_at(f32::NAN), 0.0);
    assert!(
        (chirp.waveform_at(200.0) - s[200]).abs() < 1e-4,
        "continuous form matches"
    );
    let debug = format!("{chirp:?}");
    assert!(
        debug.contains("len") && !debug.contains("emission"),
        "{debug}"
    );
}

/// Rejection, in decibels, of the chirp under the band floor: the largest DFT magnitude from
/// 100 Hz up to `BAND_FLOOR_HZ` (every 50 Hz) against the largest in-band one (every 50 Hz).
fn rejection_db(config: &SonarConfig) -> f32 {
    let chirp = Chirp::generate(config);
    let hz = config.sample_rate().hz() as f32;
    let in_band = (config.start_hz()..=config.end_hz())
        .step_by(50)
        .map(|f| dft_magnitude(chirp.emission(), f as f32, hz))
        .fold(0.0f32, f32::max);
    let audible = (100..=BAND_FLOOR_HZ)
        .step_by(50)
        .map(|f| dft_magnitude(chirp.emission(), f as f32, hz))
        .fold(0.0f32, f32::max);
    20.0 * (audible / in_band).log10()
}

/// SON4: the default chirp, and the narrowest margin at 44.1 kHz, keep every frequency from
/// 100 Hz up to the 18 kHz floor at least `MIN_OUT_OF_BAND_REJECTION_DB` (40 dB) under the
/// in-band peak: the fades leave no click and no audible tail.
#[test]
fn test_son4_no_audible_energy_below_the_band_floor() {
    let cases = [
        SonarConfig::default(),
        SonarConfig::new(SampleRate::Hz44100, 18_750, 20_300, 10, 2, 0.05, 120).unwrap(),
        SonarConfig::new(SampleRate::Hz48000, 19_500, 20_500, 5, 1, 0.05, 120).unwrap(),
        SonarConfig::new(SampleRate::Hz48000, 18_375, 21_625, 19, 4, 0.05, 120).unwrap(),
    ];
    for config in cases {
        let db = rejection_db(&config);
        assert!(
            db <= -MIN_OUT_OF_BAND_REJECTION_DB,
            "{config:?}: leakage {db:.1} dB"
        );
    }
}

/// SON4: the three configurations of the candid review leak far above the bound when built
/// without validation's margin; validation now refuses them (SON1), so here only the measured
/// leakage of the closest accepted neighbour (the same chirp moved up by the margin) is checked.
#[test]
fn test_son4_review_configurations_are_refused_and_their_valid_neighbours_pass() {
    for (rate, start, end, ms) in [
        (SampleRate::Hz48000, 18_000, 19_000, 5),
        (SampleRate::Hz48000, 18_000, 20_000, 10),
        (SampleRate::Hz44100, 18_000, 19_050, 5),
    ] {
        assert!(SonarConfig::new(rate, start, end, ms, 1, 0.05, 120).is_err());
        let shifted = SonarConfig::new(rate, start + 1_500, end + 1_500, ms, 1, 0.05, 120);
        if let Ok(config) = shifted {
            let db = rejection_db(&config);
            assert!(
                db <= -MIN_OUT_OF_BAND_REJECTION_DB,
                "{config:?}: {db:.1} dB"
            );
        }
    }
}

fn any_valid_config() -> impl Strategy<Value = SonarConfig> {
    (
        prop::bool::ANY,
        18_000u32..21_500,
        1_000u32..3_500,
        5u32..=20,
        1u32..=5,
        0.001f32..=MAX_AMPLITUDE,
    )
        .prop_filter_map("valid", |(r, start, width, ms, fade, amp)| {
            let rate = if r {
                SampleRate::Hz48000
            } else {
                SampleRate::Hz44100
            };
            SonarConfig::new(rate, start, start + width, ms, fade, amp, 100).ok()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// SON3: for any valid configuration every sample is finite and within the amplitude cap.
    #[test]
    fn test_son3_any_chirp_respects_the_cap(config in any_valid_config()) {
        let amp = config.amplitude();
        let chirp = Chirp::generate(&config);
        for &v in chirp.emission() {
            prop_assert!(v.is_finite());
            prop_assert!(v.abs() <= amp && v.abs() <= MAX_AMPLITUDE);
        }
        prop_assert!(chirp.emission()[0].abs() < 1e-6);
    }

    /// SON4: every valid configuration, at 44.1 and 48 kHz, keeps 100 Hz up to the band floor
    /// at least `MIN_OUT_OF_BAND_REJECTION_DB` under the in-band peak.
    #[test]
    fn test_son4_any_valid_chirp_meets_the_spectral_bound(config in any_valid_config()) {
        let db = rejection_db(&config);
        prop_assert!(db <= -MIN_OUT_OF_BAND_REJECTION_DB, "{:?}: leakage {:.1} dB", config, db);
    }
}
