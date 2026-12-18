//! SON9–SON14: presence, absence, still person, approach and leave, noise, faults, output
//! changes and the hysteresis configuration.

use crate::sim::{calibrate, Rng, Scene};
use proptest::prelude::*;
use soos_sonar::{
    EstimatorConfig, EstimatorConfigError, PresenceEstimator, UnknownCause, Verdict,
    DEFAULT_ENTER_FRAMES, DEFAULT_EXIT_FRAMES, MAX_HYSTERESIS_FRAMES,
};

fn estimator(seed: u64) -> (PresenceEstimator, Rng) {
    let mut rng = Rng::new(seed);
    let baseline = calibrate(&Scene::empty_room(), &mut rng);
    (
        PresenceEstimator::new(baseline, EstimatorConfig::default()),
        rng,
    )
}

fn observe(est: &mut PresenceEstimator, rng: &mut Rng, scene: &Scene) -> Verdict {
    let analyzer = soos_sonar::EchoAnalyzer::new(&soos_sonar::SonarConfig::default());
    est.observe(&scene.render(&analyzer, rng))
}

/// SON9: the empty room is `Absent` after the exit hysteresis, `Unknown(Settling)` before.
#[test]
fn test_son9_empty_room_is_absent_after_hysteresis() {
    let (mut est, mut rng) = estimator(21);
    let room = Scene::empty_room();
    for _ in 0..DEFAULT_EXIT_FRAMES - 1 {
        assert_eq!(
            observe(&mut est, &mut rng, &room),
            Verdict::Unknown(UnknownCause::Settling)
        );
    }
    for _ in 0..5 {
        assert_eq!(observe(&mut est, &mut rng, &room), Verdict::Absent);
    }
    assert!(est.change_permille() < 100, "{}", est.change_permille());
}

/// SON10: a still person (stable echo change, with a breathing micro-motion) is `Present` after
/// the enter hysteresis and stays `Present`, never `Approaching` or `Leaving`.
#[test]
fn test_son10_still_person_is_present() {
    let (mut est, mut rng) = estimator(22);
    let mut verdicts = Vec::new();
    for i in 0..30 {
        let breathing = 0.05 * (i as f32 * 0.8).sin();
        let scene = Scene::with_person(150.0 + breathing, 0.03);
        verdicts.push(observe(&mut est, &mut rng, &scene));
    }
    let first = DEFAULT_ENTER_FRAMES as usize;
    assert!(
        verdicts[..first - 1]
            .iter()
            .all(|v| *v == Verdict::Unknown(UnknownCause::Settling)),
        "{verdicts:?}"
    );
    assert!(
        verdicts[first - 1..].iter().all(|v| *v == Verdict::Present),
        "{verdicts:?}"
    );
    assert!(est.change_permille() >= 250);
}

/// SON11: a person walking towards the screen is `Approaching`; walking away is `Leaving`,
/// then `Absent` once out of range.
#[test]
fn test_son11_approach_and_leave_trend() {
    let (mut est, mut rng) = estimator(23);
    let room = Scene::empty_room();
    for _ in 0..DEFAULT_EXIT_FRAMES {
        observe(&mut est, &mut rng, &room);
    }
    let mut approach = Vec::new();
    for i in 0..30 {
        approach.push(observe(
            &mut est,
            &mut rng,
            &Scene::with_person(250.0 - 4.0 * i as f32, 0.03),
        ));
    }
    assert!(
        approach[12..].iter().all(|v| *v == Verdict::Approaching),
        "{approach:?}"
    );
    assert!(!approach.contains(&Verdict::Leaving));
    // Sit down: the trend ends, the person is present.
    for _ in 0..10 {
        observe(&mut est, &mut rng, &Scene::with_person(134.0, 0.03));
    }
    assert_eq!(
        observe(&mut est, &mut rng, &Scene::with_person(134.0, 0.03)),
        Verdict::Present
    );
    let mut leave = Vec::new();
    for i in 0..60 {
        let bin = 134.0 + 5.0 * i as f32;
        let scene = if bin < 330.0 {
            Scene::with_person(bin, 0.03)
        } else {
            room.clone()
        };
        leave.push(observe(&mut est, &mut rng, &scene));
    }
    assert!(
        leave[10..30].iter().all(|v| *v == Verdict::Leaving),
        "{leave:?}"
    );
    assert!(!leave.contains(&Verdict::Approaching));
    assert_eq!(*leave.last().unwrap(), Verdict::Absent, "{leave:?}");
}

/// SON12: noise alone (several seeds, four times the calibration noise floor in amplitude
/// variance) never makes the empty room `Present`, `Approaching` or `Leaving`.
#[test]
fn test_son12_noise_never_reads_as_presence() {
    for seed in [31, 32, 33] {
        let (mut est, mut rng) = estimator(seed);
        let mut room = Scene::empty_room();
        room.noise *= 2.0;
        for _ in 0..40 {
            let v = observe(&mut est, &mut rng, &room);
            assert!(
                matches!(
                    v,
                    Verdict::Absent | Verdict::Unknown(UnknownCause::Settling)
                ),
                "seed {seed}: {v:?}"
            );
        }
    }
}

/// SON13: clipping, silence, a non-finite sample, a wrong length, a muted output and a volume
/// change are `Unknown` with their cause, and clear the evidence (settling again after).
#[test]
fn test_son13_faults_and_output_changes_are_unknown() {
    let (mut est, mut rng) = estimator(41);
    let analyzer = soos_sonar::EchoAnalyzer::new(&soos_sonar::SonarConfig::default());
    let present = Scene::with_person(150.0, 0.03);
    for _ in 0..5 {
        observe(&mut est, &mut rng, &present);
    }
    assert_eq!(observe(&mut est, &mut rng, &present), Verdict::Present);

    let mut clipped = present.render(&analyzer, &mut rng);
    clipped[100] = 1.0;
    assert_eq!(
        est.observe(&clipped),
        Verdict::Unknown(UnknownCause::Clipped)
    );
    assert_eq!(
        observe(&mut est, &mut rng, &present),
        Verdict::Unknown(UnknownCause::Settling),
        "evidence cleared"
    );

    assert_eq!(
        est.observe(&vec![0.0; est.frame_len()]),
        Verdict::Unknown(UnknownCause::Silent)
    );
    let mut nan = present.render(&analyzer, &mut rng);
    nan[0] = f32::INFINITY;
    assert_eq!(est.observe(&nan), Verdict::Unknown(UnknownCause::NonFinite));
    assert_eq!(
        est.observe(&nan[..10]),
        Verdict::Unknown(UnknownCause::WrongLength)
    );

    // Output muted or headphones: no direct path at the microphone.
    let mut muted = present.clone();
    muted.direct_amp = 0.0;
    muted.reflectors.clear();
    assert_eq!(
        observe(&mut est, &mut rng, &muted),
        Verdict::Unknown(UnknownCause::OutputChanged)
    );
    // System volume doubled (+6.02 dB) or halved.
    for gain in [2.0f32, 0.45] {
        let mut louder = present.clone();
        louder.gain = gain;
        assert_eq!(
            observe(&mut est, &mut rng, &louder),
            Verdict::Unknown(UnknownCause::OutputChanged),
            "{gain}"
        );
    }
    assert_eq!(est.change_permille(), 0);
}

/// SON14: the hysteresis configuration needs exit strictly below enter and bounded counts.
#[test]
fn test_son14_estimator_config_is_validated() {
    assert!(EstimatorConfig::new(0.25, 0.10, 3, 10).is_ok());
    assert_eq!(
        EstimatorConfig::new(0.10, 0.10, 3, 10),
        Err(EstimatorConfigError::Thresholds)
    );
    assert_eq!(
        EstimatorConfig::new(0.10, 0.25, 3, 10),
        Err(EstimatorConfigError::Thresholds)
    );
    assert_eq!(
        EstimatorConfig::new(f32::NAN, 0.1, 3, 10),
        Err(EstimatorConfigError::Thresholds)
    );
    assert_eq!(
        EstimatorConfig::new(11.0, 0.1, 3, 10),
        Err(EstimatorConfigError::Thresholds)
    );
    assert_eq!(
        EstimatorConfig::new(0.25, 0.0, 3, 10),
        Err(EstimatorConfigError::Thresholds)
    );
    assert_eq!(
        EstimatorConfig::new(0.25, 0.1, 0, 10),
        Err(EstimatorConfigError::Frames)
    );
    assert_eq!(
        EstimatorConfig::new(0.25, 0.1, 3, MAX_HYSTERESIS_FRAMES + 1),
        Err(EstimatorConfigError::Frames)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// SON13: arbitrary frames never panic and abnormal ones are `Unknown`.
    #[test]
    fn test_son13_arbitrary_frames_never_panic(
        scale in prop_oneof![Just(0.0f32), 0.0001f32..0.5, Just(f32::NAN), 1.0f32..10.0],
        cut in 0usize..3,
    ) {
        let (mut est, mut rng) = estimator(51);
        let len = est.frame_len() - cut;
        let frame: Vec<f32> = (0..len).map(|_| scale * rng.gaussian()).collect();
        let verdict = est.observe(&frame);
        if cut > 0 || !scale.is_finite() || scale == 0.0 || scale >= 1.0 {
            prop_assert!(matches!(verdict, Verdict::Unknown(_)), "{:?}", verdict);
        }
    }
}
