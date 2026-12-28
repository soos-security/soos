//! Audit 2026-12-24, verifier V-med-H-full: unit-level proofs on the `mock-audio` seam for the
//! findings sonar-X-01 and sonar-X-02. No sound device is opened, nothing is played.
//!
//! Every assertion states the DEFECTIVE behaviour: a passing test means the defect is present.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::print_stdout,
    reason = "Audit proof test: direct assertions and printed counters on bounded test values"
)]

use soos_sonar::{EchoAnalyzer, EstimatorConfig, SonarConfig};
use soos_sonar_helper::audio::PingTrain;
use soos_sonar_helper::cli::{run, Mode, EXIT_REFUSED};
use soos_sonar_helper::error::{HelperError, SyncError};
use soos_sonar_helper::flow::{
    calibrate, helper_config, monitor, CalibrationPlan, MonitorLimits, WARMUP_SAMPLES,
};
use soos_sonar_helper::message::{ReportUnknown, ReportVerdict, SonarReport};
use soos_sonar_helper::mock::{internal_route, MemoryStore, MockAudio, MockRoom};
use soos_sonar_helper::sync::sync_len;

fn guard() -> usize {
    EchoAnalyzer::new(&SonarConfig::default()).guard_lags()
}

fn empty() -> MockRoom {
    MockRoom::empty(guard())
}

/// A microphone that delivers digital silence whatever is played.
fn muted_microphone() -> MockRoom {
    MockRoom {
        latency: 7_013,
        direct_gain: 0.0,
        reflectors: Vec::new(),
        noise: 0.0,
    }
}

fn lengths() -> (u64, u64) {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let period = PingTrain::new(&analyzer).unwrap().period_len();
    (period as u64, sync_len(period, analyzer.frame_len()) as u64)
}

/// sonar-X-01. The route stays internal for the whole test. The output "changes" in a way the
/// route rule cannot see: (a) the speaker is muted (no direct path, the microphone still hears
/// room noise), (b) the volume was lowered by about 7.6 dB after the calibration.
/// `--monitor --seconds 1` (25 frames of budget) then restarts both streams once per frame of
/// budget, with no pause at all, and reads more than 15 s of audio.
#[test]
fn audit_sonar_x01_output_change_on_internal_route_restarts_forever_without_pause() {
    let mut muted_speaker = empty();
    muted_speaker.direct_gain = 0.0;
    muted_speaker.reflectors.clear();

    let mut lowered = empty();
    let factor = 2.5 / lowered.direct_gain;
    lowered.direct_gain = 2.5;
    for reflector in &mut lowered.reflectors {
        reflector.1 *= factor;
    }

    let (period, sync) = lengths();
    for (name, changed) in [("muted speaker", muted_speaker), ("volume -7.6 dB", lowered)] {
        // Run 1 and 2: the calibration (silent run, ping run) in the empty room. Every later
        // run (the monitor) sees the changed output. The route answer is always internal.
        let mut mock = MockAudio::new(
            vec![Ok(internal_route())],
            vec![vec![(0, empty())], vec![(0, empty())], vec![(0, changed)]],
        );
        let log = mock.log.clone();
        let baseline =
            calibrate(&mut mock, &helper_config(), CalibrationPlan::CALIBRATION).unwrap();
        let checks_before = log.lock().unwrap().route_checks;

        let limits = MonitorLimits::seconds(1);
        assert_eq!(limits.total_frames, Some(25));
        let mut reports: Vec<SonarReport> = Vec::new();
        monitor(
            &mut mock,
            baseline,
            EstimatorConfig::default(),
            limits,
            &mut |r| reports.push(r),
        )
        .unwrap();

        let log = log.lock().unwrap();
        let monitor_runs = &log.runs[2..];
        let read = &log.samples_read[2..];
        let total: u64 = read.iter().sum();
        println!(
            "[{name}] monitor runs = {}, pauses = {}, route checks = {}, samples per run = {}..{}, \
             total = {} samples = {:.1} s of streams for a 1 s budget, reports = {:?}",
            monitor_runs.len(),
            log.pauses.len(),
            log.route_checks - checks_before,
            read.iter().min().unwrap(),
            read.iter().max().unwrap(),
            total,
            total as f64 / 48_000.0,
            reports.iter().map(|r| r.verdict).collect::<Vec<_>>(),
        );

        // One complete restart (route check, new capture and playback) per frame of budget.
        assert_eq!(monitor_runs.len(), 25, "{name}");
        // Every restart plays the pings again.
        assert!(monitor_runs.iter().all(|pings| *pings), "{name}");
        // No back-off, no pause, at any point.
        assert!(log.pauses.is_empty(), "{name}: {:?}", log.pauses);
        // Each restart costs the warm-up, the alignment and one period: at least 0.6 s.
        for samples in read {
            assert!(*samples >= WARMUP_SAMPLES as u64 + sync + period, "{name}");
        }
        // A budget of 1 s of frames lasts more than 15 s of streams.
        assert!(total > 15 * 48_000, "{name}: {total}");
        // The only thing reported is the output change, once.
        assert_eq!(
            reports.iter().map(|r| r.verdict).collect::<Vec<_>>(),
            vec![ReportVerdict::Unknown(ReportUnknown::OutputChanged)],
            "{name}"
        );
    }
}

/// sonar-X-02 (a). The command line of the unit (`--monitor`, unbounded) with a microphone that
/// is muted when the monitor starts: five ping runs are started, the alignment of each finds
/// digital silence, and the process result is exit code 2, which the unit never restarts
/// (`RestartPreventExitStatus=2 78`).
#[test]
fn audit_sonar_x02_muted_microphone_ends_the_unit_monitor_with_exit_2() {
    let mut store = MemoryStore::calibrated();
    assert!(store.bytes.is_some());
    let mut mock = MockAudio::new(
        vec![Ok(internal_route())],
        vec![vec![(0, muted_microphone())]],
    );
    let log = mock.log.clone();
    let mut out = Vec::new();
    let code = run(Mode::Monitor(None), &mut mock, &mut store, &mut out);
    let text = String::from_utf8(out).unwrap();
    let log = log.lock().unwrap();
    println!(
        "exit code = {code}, runs = {:?}, pauses = {:?}, output = {text:?}",
        log.runs, log.pauses
    );
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(code, 2);
    assert!(text.contains("monitor refused sync microphone-silent"), "{text}");
    // Five runs, each with the pings playing, four pauses of 5 s between them.
    assert_eq!(log.runs, vec![true; 5]);
    assert_eq!(log.pauses.len(), 4);
}

/// sonar-X-02 (b). The microphone is muted in the middle of a healthy run. The run goes on to
/// its end with the pings still playing (every frame is `Unknown(Silent)`); the next five runs
/// cannot be aligned and the monitor returns a `Sync` error, which is classified as a refusal.
#[test]
fn audit_sonar_x02_mute_during_a_run_ends_the_monitor_after_the_run() {
    let (period, sync) = lengths();
    let run_frames = 40_u32;
    let mute_at = WARMUP_SAMPLES as u64 + sync + 12 * period;
    let mut mock = MockAudio::new(
        vec![Ok(internal_route())],
        vec![
            vec![(0, empty())],
            vec![(0, empty())],
            vec![(0, empty()), (mute_at, muted_microphone())],
            vec![(0, muted_microphone())],
        ],
    );
    let log = mock.log.clone();
    let baseline = calibrate(&mut mock, &helper_config(), CalibrationPlan::CALIBRATION).unwrap();
    let mut reports: Vec<SonarReport> = Vec::new();
    let result = monitor(
        &mut mock,
        baseline,
        EstimatorConfig::default(),
        MonitorLimits {
            total_frames: None,
            run_frames,
            route_check_frames: 50,
        },
        &mut |r| reports.push(r),
    );
    let log = log.lock().unwrap();
    let verdicts: Vec<ReportVerdict> = reports.iter().map(|r| r.verdict).collect();
    println!(
        "result = {result:?}, runs = {:?}, samples = {:?}, pauses = {}, verdicts = {verdicts:?}",
        log.runs,
        log.samples_read,
        log.pauses.len()
    );
    let error = result.unwrap_err();
    assert_eq!(error, HelperError::Sync(SyncError::MicrophoneSilent));
    assert!(error.is_refusal(), "a Sync error maps to exit code 2");
    // Calibration (2 runs), the run in which the mute happened, then five runs that fail.
    assert_eq!(log.runs, vec![false, true, true, true, true, true, true, true]);
    // The muted run was not stopped: it read all its frames, pings playing to the end.
    assert!(log.samples_read[2] >= WARMUP_SAMPLES as u64 + sync + u64::from(run_frames) * period);
    assert!(verdicts.contains(&ReportVerdict::Unknown(ReportUnknown::Silent)), "{verdicts:?}");
    assert_eq!(
        verdicts.last(),
        Some(&ReportVerdict::Unknown(ReportUnknown::AudioUnavailable))
    );
}
