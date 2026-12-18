//! SON5, SON6: echo profile at known delays and frame faults.

use crate::sim::{Rng, Scene, DIRECT_LAG};
use proptest::prelude::*;
use soos_sonar::{EchoAnalyzer, FrameFault, SonarConfig, CLIP_LEVEL, MAX_FRAME_SAMPLES};

/// SON5: the direct path is found at its lag, and an echo placed at a known bin peaks there. The
/// first bins after the guard hold the static tail of the direct path (about -25 dB), which the
/// empty-room baseline absorbs: the raw peak is checked from bin 150 on, and a nearer echo (bin
/// 60, about 21 cm) is located against a direct-path-only reference, as the estimator does.
#[test]
fn test_son5_echo_peaks_at_the_simulated_delay() {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut rng = Rng::new(5);
    for bin in [150.0f32, 290.5] {
        let mut scene = Scene::empty_room();
        scene.reflectors = vec![(bin, 0.03)];
        let profile = analyzer
            .analyze(&scene.render(&analyzer, &mut rng))
            .unwrap();
        assert_eq!(profile.direct_lag(), DIRECT_LAG as usize);
        assert!(
            (profile.direct_magnitude() - 0.3).abs() < 0.03,
            "{}",
            profile.direct_magnitude()
        );
        assert_eq!(profile.len(), analyzer.echo_lags());
        let peak = profile.peak_bin().unwrap() as f32;
        assert!((peak - bin).abs() <= 1.0, "bin {bin}: peak {peak}");
        assert!((profile.magnitude(peak as usize).unwrap() - 0.03).abs() < 0.01);
        assert_eq!(profile.magnitude(profile.len()), None);
    }
    let mut reference = Scene::empty_room();
    reference.reflectors.clear();
    reference.noise = 0.0;
    let direct_only = analyzer
        .analyze(&reference.render(&analyzer, &mut rng))
        .unwrap();
    let mut near = reference.clone();
    near.reflectors = vec![(60.0, 0.03)];
    let profile = analyzer.analyze(&near.render(&analyzer, &mut rng)).unwrap();
    let change: Vec<f32> = (0..profile.len())
        .map(|k| profile.change_magnitude(&direct_only, k).unwrap())
        .collect();
    assert_eq!(profile.change_magnitude(&direct_only, profile.len()), None);
    let peak = change
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    assert!((peak as f32 - 60.0).abs() <= 1.0, "near echo: peak {peak}");
    let debug = format!(
        "{:?}",
        analyzer
            .analyze(&Scene::empty_room().render(&analyzer, &mut rng))
            .unwrap()
    );
    assert!(debug.contains("bins") && !debug.contains("re:"), "{debug}");
}

/// SON5: a constant latency moves the direct path and the echo together; the profile, aligned
/// on the direct path, keeps the echo at the same bin.
#[test]
fn test_son5_profile_is_aligned_on_the_direct_path() {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut rng = Rng::new(6);
    let mut scene = Scene::with_person(120.0, 0.03);
    scene.reflectors = vec![(120.0, 0.03)];
    for lag in [0.0f32, 40.0, 300.0, 500.0] {
        scene.direct_lag = lag;
        let profile = analyzer
            .analyze(&scene.render(&analyzer, &mut rng))
            .unwrap();
        assert_eq!(profile.direct_lag(), lag as usize);
        assert_eq!(profile.peak_bin(), Some(120));
    }
}

/// SON6: wrong length, non-finite, clipped and silent frames are refused, before any analysis.
#[test]
fn test_son6_frame_faults() {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut rng = Rng::new(7);
    let good = Scene::empty_room().render(&analyzer, &mut rng);
    assert!(analyzer.analyze(&good).is_ok());
    assert_eq!(
        analyzer.analyze(&good[1..]).unwrap_err(),
        FrameFault::WrongLength
    );
    assert_eq!(analyzer.analyze(&[]).unwrap_err(), FrameFault::WrongLength);
    let huge = vec![0.0f32; MAX_FRAME_SAMPLES * 10];
    assert_eq!(
        analyzer.analyze(&huge).unwrap_err(),
        FrameFault::WrongLength
    );
    let mut nan = good.clone();
    nan[700] = f32::NAN;
    assert_eq!(analyzer.analyze(&nan).unwrap_err(), FrameFault::NonFinite);
    let mut clipped = good.clone();
    clipped[3] = -CLIP_LEVEL;
    assert_eq!(analyzer.analyze(&clipped).unwrap_err(), FrameFault::Clipped);
    let silent = vec![0.0f32; analyzer.frame_len()];
    assert_eq!(analyzer.analyze(&silent).unwrap_err(), FrameFault::Silent);
    assert_eq!(
        analyzer.noise_power(&silent).unwrap_err(),
        FrameFault::Silent
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// SON6: arbitrary input of any length never panics; the result is a profile of the fixed
    /// window length or a fault.
    #[test]
    fn test_son6_arbitrary_frames_never_panic(
        len_delta in -3i64..3,
        values in prop::collection::vec(prop_oneof![
            -2.0f32..2.0,
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(0.0f32),
        ], 1..64),
    ) {
        let analyzer = EchoAnalyzer::new(&SonarConfig::default());
        let len = (analyzer.frame_len() as i64 + len_delta) as usize;
        let frame: Vec<f32> = (0..len).map(|i| values[i % values.len()] * 0.4).collect();
        if let Ok(profile) = analyzer.analyze(&frame) {
            prop_assert_eq!(profile.len(), analyzer.echo_lags());
        }
    }
}
