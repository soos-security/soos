//! SAH8, SAH10, SAH11: self-test and calibration flows, and the monitor loop, on the simulated
//! room. Nothing is emitted unless the route is internal; refusals are typed errors.

use soos_sonar::{CalibrationError, EchoAnalyzer, EstimatorConfig, SonarConfig};
use soos_sonar_helper::error::{AudioError, HelperError};
use soos_sonar_helper::flow::{
    calibrate, helper_config, monitor, CalibrationPlan, MonitorLimits, MAX_CONSECUTIVE_FAILURES,
    WARMUP_SAMPLES,
};
use soos_sonar_helper::message::{ReportUnknown, ReportVerdict, SonarReport};
use soos_sonar_helper::mock::{internal_route, MockAudio, MockRoom};
use soos_sonar_helper::route::{Route, RouteRefusal};

fn guard() -> usize {
    EchoAnalyzer::new(&SonarConfig::default()).guard_lags()
}

fn empty() -> MockRoom {
    MockRoom::empty(guard())
}

fn scene(room: MockRoom) -> Vec<(u64, MockRoom)> {
    vec![(0, room)]
}

/// SAH8: a still empty room calibrates; the silences run with no playback, the pings with it.
#[test]
fn test_sah8_empty_room_calibrates() {
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())]);
    let log = mock.log.clone();
    for plan in [CalibrationPlan::SELF_TEST, CalibrationPlan::CALIBRATION] {
        calibrate(&mut mock, &helper_config(), plan).unwrap();
    }
    let log = log.lock().unwrap();
    assert_eq!(log.runs, vec![false, true, false, true]);
}

/// SAH8: a refused route plays nothing at all.
#[test]
fn test_sah8_refused_route_emits_nothing() {
    for refusal in [
        RouteRefusal::SinkExternal,
        RouteRefusal::SinkUnknown,
        RouteRefusal::SourceExternal,
        RouteRefusal::SourceUnknown,
        RouteRefusal::NoDefault,
    ] {
        let mut mock = MockAudio::new(vec![Ok(Route::Refused(refusal))], vec![scene(empty())]);
        let log = mock.log.clone();
        assert_eq!(
            calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err(),
            HelperError::Route(refusal)
        );
        assert!(log.lock().unwrap().runs.is_empty());
    }
    let mut mock = MockAudio::new(vec![Err(AudioError::NotFound)], vec![scene(empty())]);
    assert_eq!(
        calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err(),
        HelperError::Audio(AudioError::NotFound)
    );
    assert!(mock.log.lock().unwrap().runs.is_empty());
}

/// SAH8: the route is checked again right before the ping run: a change while the silent run
/// was recorded (headphones plugged in, another default) plays nothing.
#[test]
fn test_sah8_route_change_before_the_ping_run_emits_nothing() {
    for second in [
        Ok(Route::Refused(RouteRefusal::SinkExternal)),
        Err(AudioError::Timeout),
    ] {
        let expected = match &second {
            Ok(_) => HelperError::Route(RouteRefusal::SinkExternal),
            Err(e) => HelperError::Audio(*e),
        };
        let mut mock = MockAudio::new(vec![Ok(internal_route()), second], vec![scene(empty())]);
        let log = mock.log.clone();
        assert_eq!(
            calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err(),
            expected
        );
        // Only the silent run (no playback process) was started.
        assert_eq!(log.lock().unwrap().runs, vec![false]);
    }
}

/// SAH8: a ping run longer than one check interval stops when the route changes during it.
#[test]
fn test_sah8_route_change_during_the_ping_run_stops_it() {
    let mut mock = MockAudio::new(
        vec![
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(Route::Refused(RouteRefusal::SinkExternal)),
        ],
        vec![scene(empty())],
    );
    let log = mock.log.clone();
    let plan = CalibrationPlan::new(64, 4).unwrap();
    assert_eq!(
        calibrate(&mut mock, &helper_config(), plan).unwrap_err(),
        HelperError::Route(RouteRefusal::Changed)
    );
    let log = log.lock().unwrap();
    assert_eq!(log.runs, vec![false, true]);
    assert_eq!(log.route_checks, 3);
}

/// SAH8: the calibrator's refusals come back as typed errors (muted output: the band does not
/// pass; heavy noise: the echo is too weak).
#[test]
fn test_sah8_calibration_refusals_are_typed() {
    let mut muted = empty();
    muted.direct_gain = 0.0;
    muted.reflectors.clear();
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(muted)]);
    assert_eq!(
        calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err(),
        HelperError::Calibration(CalibrationError::BandNotPassed)
    );

    let mut noisy = empty();
    noisy.noise = 0.08;
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(noisy)]);
    let error = calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err();
    assert!(
        matches!(
            error,
            HelperError::Calibration(
                CalibrationError::EchoTooWeak | CalibrationError::BandNotPassed
            )
        ),
        "{error:?}"
    );

    let mut silent = empty();
    silent.noise = 0.0;
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(silent)]);
    assert_eq!(
        calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err(),
        HelperError::Calibration(CalibrationError::MicrophoneSilent)
    );
    assert!(error.is_refusal());
}

/// SAH8: a tool that fails to start is an audio error; plans are bounded by the calibrator.
#[test]
fn test_sah8_audio_failures_and_plan_bounds() {
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())])
        .with_start_errors(vec![Some(AudioError::Spawn)]);
    let error = calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap_err();
    assert_eq!(error, HelperError::Audio(AudioError::Spawn));
    assert!(!error.is_refusal());
    assert!(CalibrationPlan::new(15, 4).is_err());
    assert!(CalibrationPlan::new(16, 3).is_err());
    assert!(CalibrationPlan::new(65, 4).is_err());
    assert!(CalibrationPlan::new(16, 17).is_err());
    assert!(CalibrationPlan::new(64, 16).is_ok());
}

/// SAH9: the calibration reads no more than its budget: the warm-up plus the frames it needs.
#[test]
fn test_sah9_calibration_reads_a_bounded_number_of_samples() {
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())]);
    let log = mock.log.clone();
    calibrate(&mut mock, &helper_config(), CalibrationPlan::SELF_TEST).unwrap();
    let read = log.lock().unwrap().samples_read.clone();
    let frame = EchoAnalyzer::new(&SonarConfig::default()).frame_len() as u64;
    assert_eq!(read[0], WARMUP_SAMPLES as u64 + 4 * frame);
    assert!(read[1] <= WARMUP_SAMPLES as u64 + 2 * 2_304 + 17 * 2_304);
}

fn calibrated(mock: &mut MockAudio) -> soos_sonar::Baseline {
    calibrate(mock, &helper_config(), CalibrationPlan::CALIBRATION).unwrap()
}

fn run_monitor(
    mock: &mut MockAudio,
    limits: MonitorLimits,
) -> (Result<(), HelperError>, Vec<SonarReport>) {
    let baseline = calibrated(mock);
    let mut reports = Vec::new();
    let result = monitor(
        mock,
        baseline,
        EstimatorConfig::default(),
        limits,
        &mut |r| reports.push(r),
    );
    (result, reports)
}

fn limits(frames: u64) -> MonitorLimits {
    MonitorLimits {
        total_frames: Some(frames),
        run_frames: 200,
        route_check_frames: 50,
    }
}

/// SAH10: a person in front of the screen is `Present`, the empty room `Absent`; reports are
/// sent on change only, with increasing sequence numbers.
#[test]
fn test_sah10_monitor_reports_presence_and_absence() {
    let person = MockRoom::with_person(guard(), 150, 0.5);
    let mut mock = MockAudio::new(
        vec![Ok(internal_route())],
        vec![scene(empty()), scene(empty()), scene(person)],
    );
    let (result, reports) = run_monitor(&mut mock, limits(40));
    result.unwrap();
    let verdicts: Vec<ReportVerdict> = reports.iter().map(|r| r.verdict).collect();
    assert_eq!(
        verdicts.last(),
        Some(&ReportVerdict::Present),
        "{verdicts:?}"
    );
    for pair in reports.windows(2) {
        assert_eq!(pair[1].seq, pair[0].seq + 1);
        assert_ne!(pair[1].verdict, pair[0].verdict);
    }

    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())]);
    let (result, reports) = run_monitor(&mut mock, limits(40));
    result.unwrap();
    assert_eq!(
        reports.last().map(|r| r.verdict),
        Some(ReportVerdict::Absent)
    );
}

/// SAH10: when the output changes (muted, headphones plugged) the run stops at once; when the
/// route is then refused, no further run plays anything.
#[test]
fn test_sah10_output_change_stops_the_emission() {
    let mut gone = empty();
    gone.direct_gain = 0.0;
    gone.reflectors.clear();
    let change_at = (WARMUP_SAMPLES + 20 * 2_304) as u64;
    let run = vec![(0, empty()), (change_at, gone)];
    let mut mock = MockAudio::new(
        vec![
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(Route::Refused(RouteRefusal::SinkExternal)),
        ],
        vec![scene(empty()), scene(empty()), run],
    );
    let log = mock.log.clone();
    let (result, reports) = run_monitor(&mut mock, limits(400));
    result.unwrap();
    let verdicts: Vec<ReportVerdict> = reports.iter().map(|r| r.verdict).collect();
    assert!(
        verdicts.contains(&ReportVerdict::Unknown(ReportUnknown::OutputChanged)),
        "{verdicts:?}"
    );
    assert_eq!(
        verdicts.last(),
        Some(&ReportVerdict::Unknown(ReportUnknown::RouteNotInternal))
    );
    let log = log.lock().unwrap();
    // Two calibration runs, then exactly one monitor run: nothing plays after the refusal.
    assert_eq!(log.runs, vec![false, true, true], "{:?}", log.runs);
    assert!(!log.pauses.is_empty());
}

/// SAH10: a route that stops being internal during a run ends the run at the next check.
#[test]
fn test_sah10_route_check_during_a_run() {
    let mut mock = MockAudio::new(
        vec![
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(internal_route()),
            Ok(Route::Refused(RouteRefusal::SinkExternal)),
        ],
        vec![scene(empty())],
    );
    let log = mock.log.clone();
    let (result, reports) = run_monitor(
        &mut mock,
        MonitorLimits {
            total_frames: Some(300),
            run_frames: 200,
            route_check_frames: 10,
        },
    );
    result.unwrap();
    let log = log.lock().unwrap();
    assert_eq!(log.runs, vec![false, true, true]);
    // The run stopped at the second check (frame 20), long before its 200 frames.
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let period = soos_sonar_helper::audio::PingTrain::new(&analyzer)
        .unwrap()
        .period_len() as u64;
    let preamble = (WARMUP_SAMPLES
        + soos_sonar_helper::sync::sync_len(period as usize, analyzer.frame_len()))
        as u64;
    let ping_frames = (log.samples_read[2] - preamble) / period;
    assert!((19..=21).contains(&ping_frames), "{ping_frames}");
    assert_eq!(
        reports.last().map(|r| r.verdict),
        Some(ReportVerdict::Unknown(ReportUnknown::RouteNotInternal))
    );
}

/// SAH11: the monitor is bounded: runs restart after `run_frames`, the total budget ends it,
/// and repeated audio failures end it with the error.
#[test]
fn test_sah11_monitor_is_bounded() {
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())]);
    let log = mock.log.clone();
    let (result, _) = run_monitor(
        &mut mock,
        MonitorLimits {
            total_frames: Some(50),
            run_frames: 20,
            route_check_frames: 10,
        },
    );
    result.unwrap();
    assert_eq!(log.lock().unwrap().runs.len(), 2 + 3);

    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![scene(empty())]);
    let baseline = calibrated(&mut mock);
    let mut mock = mock.with_start_errors(vec![Some(AudioError::Timeout); 10]);
    let mut reports = Vec::new();
    let result = monitor(
        &mut mock,
        baseline,
        EstimatorConfig::default(),
        MonitorLimits::SERVICE,
        &mut |r| reports.push(r),
    );
    assert_eq!(result, Err(HelperError::Audio(AudioError::Timeout)));
    assert_eq!(
        mock.log.lock().unwrap().pauses.len(),
        (MAX_CONSECUTIVE_FAILURES - 1) as usize
    );
    assert_eq!(
        reports.iter().map(|r| r.verdict).collect::<Vec<_>>(),
        vec![ReportVerdict::Unknown(ReportUnknown::AudioUnavailable)]
    );
    assert_eq!(MonitorLimits::seconds(2).total_frames, Some(50));
    assert_eq!(
        MonitorLimits::seconds(u32::MAX).total_frames,
        Some(86_400 * 25)
    );
}
