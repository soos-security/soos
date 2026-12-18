//! SON7, SON8: empty-room calibration and its refusal gates.

use crate::sim::{calibrate, Rng, Scene};
use soos_sonar::{
    CalibrationError, Calibrator, EchoAnalyzer, SonarConfig, MAX_CALIBRATION_PINGS,
    MAX_CALIBRATION_SILENCES, MIN_CALIBRATION_PINGS, MIN_CALIBRATION_SILENCES, MIN_ECHO_SNR_DB,
};

fn run(
    pings: &mut dyn FnMut(&EchoAnalyzer, &mut Rng, u32) -> Vec<f32>,
    silences: &mut dyn FnMut(&EchoAnalyzer, &mut Rng) -> Vec<f32>,
) -> Result<soos_sonar::Baseline, CalibrationError> {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut rng = Rng::new(11);
    let mut calibrator = Calibrator::new(analyzer.clone());
    for i in 0..MIN_CALIBRATION_PINGS {
        calibrator.push_ping(&pings(&analyzer, &mut rng, i))?;
    }
    for _ in 0..MIN_CALIBRATION_SILENCES {
        calibrator.push_silence(&silences(&analyzer, &mut rng))?;
    }
    calibrator.finish()
}

/// SON7: a still empty room with a good echo calibrates, and the measured echo SNR passes.
#[test]
fn test_son7_still_room_calibrates() {
    let baseline = calibrate(&Scene::empty_room(), &mut Rng::new(1));
    assert!(
        baseline.echo_snr_db() >= MIN_ECHO_SNR_DB,
        "{}",
        baseline.echo_snr_db()
    );
    let debug = format!("{baseline:?}");
    assert!(
        debug.contains("bins") && !debug.contains("magnitudes"),
        "{debug}"
    );
}

/// SON8: hardware that does not pass the band (only noise reaches the microphone) refuses.
#[test]
fn test_son8_band_not_passed_refuses() {
    let scene = Scene::empty_room();
    let result = run(&mut |a, r, _| scene.silence(a, r), &mut |a, r| {
        scene.silence(a, r)
    });
    assert_eq!(result.unwrap_err(), CalibrationError::BandNotPassed);
}

/// SON8: a weak echo under heavy noise refuses with `EchoTooWeak`.
#[test]
fn test_son8_low_echo_snr_refuses() {
    let mut scene = Scene::empty_room();
    scene.noise = 0.05;
    let result = run(&mut |a, r, _| scene.render(a, r), &mut |a, r| {
        scene.silence(a, r)
    });
    assert_eq!(result.unwrap_err(), CalibrationError::EchoTooWeak);
}

/// SON8: someone moving during the calibration refuses with `RoomNotStill`.
#[test]
fn test_son8_moving_room_refuses() {
    let result = run(
        &mut |a, r, i| Scene::with_person(80.0 + 12.0 * i as f32, 0.05).render(a, r),
        &mut |a, r| Scene::empty_room().silence(a, r),
    );
    assert_eq!(result.unwrap_err(), CalibrationError::RoomNotStill);
}

/// SON8: a jittering playback-to-capture latency refuses with `UnstableLatency`.
#[test]
fn test_son8_unstable_latency_refuses() {
    let result = run(
        &mut |a, r, i| {
            let mut scene = Scene::empty_room();
            scene.direct_lag = 40.0 + (i % 2) as f32 * 5.0;
            scene.render(a, r)
        },
        &mut |a, r| Scene::empty_room().silence(a, r),
    );
    assert_eq!(result.unwrap_err(), CalibrationError::UnstableLatency);
}

/// SON8: a muted microphone, a clipped frame, a bad frame, and too few or too many frames all
/// refuse; a fault is sticky.
#[test]
fn test_son8_faulty_frames_and_counts_refuse() {
    let scene = Scene::empty_room();
    let silent = run(&mut |a, r, _| scene.render(a, r), &mut |a, _| {
        vec![0.0; a.frame_len()]
    });
    assert_eq!(silent.unwrap_err(), CalibrationError::MicrophoneSilent);

    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut rng = Rng::new(3);
    let mut calibrator = Calibrator::new(analyzer.clone());
    let mut frame = scene.render(&analyzer, &mut rng);
    frame[10] = 1.0;
    assert_eq!(calibrator.push_ping(&frame), Err(CalibrationError::Clipped));
    let good = scene.render(&analyzer, &mut rng);
    assert_eq!(
        calibrator.push_ping(&good),
        Err(CalibrationError::Clipped),
        "sticky"
    );
    assert_eq!(calibrator.finish().unwrap_err(), CalibrationError::Clipped);

    let mut calibrator = Calibrator::new(analyzer.clone());
    assert_eq!(
        calibrator.push_ping(&good[1..]),
        Err(CalibrationError::BadFrame)
    );

    let mut calibrator = Calibrator::new(analyzer.clone());
    for _ in 0..MIN_CALIBRATION_PINGS - 1 {
        calibrator.push_ping(&good).unwrap();
    }
    for _ in 0..MIN_CALIBRATION_SILENCES {
        calibrator
            .push_silence(&scene.silence(&analyzer, &mut rng))
            .unwrap();
    }
    assert_eq!(
        calibrator.finish().unwrap_err(),
        CalibrationError::NotEnoughFrames
    );

    let mut calibrator = Calibrator::new(analyzer.clone());
    let noise = scene.silence(&analyzer, &mut rng);
    for _ in 0..MAX_CALIBRATION_SILENCES {
        calibrator.push_silence(&noise).unwrap();
    }
    assert_eq!(
        calibrator.push_silence(&noise),
        Err(CalibrationError::TooManyFrames)
    );

    let mut calibrator = Calibrator::new(analyzer);
    for _ in 0..MAX_CALIBRATION_PINGS {
        calibrator.push_ping(&good).unwrap();
    }
    assert_eq!(
        calibrator.push_ping(&good),
        Err(CalibrationError::TooManyFrames)
    );
}
