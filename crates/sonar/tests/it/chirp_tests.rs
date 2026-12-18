//! SON3, SON4: amplitude cap, click-free fades and no energy in the audible band.

use proptest::prelude::*;
use soos_sonar::{Chirp, SampleRate, SonarConfig, MAX_AMPLITUDE};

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

/// SON4: the spectrum below the band floor (audible band, 100 Hz to 17 kHz) stays at least
/// 40 dB under the in-band peak: the fades leave no click.
#[test]
fn test_son4_no_audible_energy_below_the_band_floor() {
    for rate in [SampleRate::Hz48000, SampleRate::Hz44100] {
        let config = SonarConfig::new(rate, 18_500, 20_500, 10, 2, 0.05, 120).unwrap();
        let chirp = Chirp::generate(&config);
        let hz = rate.hz() as f32;
        let in_band = (18_500..=20_500)
            .step_by(100)
            .map(|f| dft_magnitude(chirp.emission(), f as f32, hz))
            .fold(0.0f32, f32::max);
        let audible = (100..=17_000)
            .step_by(100)
            .map(|f| dft_magnitude(chirp.emission(), f as f32, hz))
            .fold(0.0f32, f32::max);
        let db = 20.0 * (audible / in_band).log10();
        assert!(db <= -40.0, "{rate:?}: audible leakage {db:.1} dB");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// SON3: for any valid configuration every sample is finite and within the amplitude cap.
    #[test]
    fn test_son3_any_chirp_respects_the_cap(
        start in 18_000u32..20_000,
        width in 1_000u32..2_000,
        ms in 5u32..=20,
        amp in 0.001f32..=MAX_AMPLITUDE,
    ) {
        let config = SonarConfig::new(SampleRate::Hz48000, start, start + width, ms, 1, amp, 100).unwrap();
        let chirp = Chirp::generate(&config);
        for &v in chirp.emission() {
            prop_assert!(v.is_finite());
            prop_assert!(v.abs() <= amp && v.abs() <= MAX_AMPLITUDE);
        }
        prop_assert!(chirp.emission()[0].abs() < 1e-6);
    }
}
