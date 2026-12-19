//! The helper flows: self-test, calibration and the monitor loop, over the [`AudioBackend`] seam.
//!
//! Every flow checks the internal-speaker rule first and plays nothing when it refuses. The
//! calibration records the emission-free frames in a run without any playback process, then
//! the ping frames in an aligned ping run, and hands both to `soos_sonar::Calibrator`, whose
//! refusals come back as typed errors. The monitor turns aligned frames into verdicts and stops
//! the emission at once when the output changes or the route stops being internal.

use std::time::Duration;

use soos_sonar::{
    Baseline, Calibrator, EchoAnalyzer, EstimatorConfig, PresenceEstimator, SonarConfig,
    UnknownCause, Verdict, MAX_CALIBRATION_PINGS, MAX_CALIBRATION_SILENCES, MIN_CALIBRATION_PINGS,
    MIN_CALIBRATION_SILENCES,
};

use crate::audio::{AudioBackend, Capture, Emission, PingTrain, PINGS_PER_SECOND, STREAM_RATE_HZ};
use crate::baseline::{route_fingerprint, StoredBaseline};
use crate::buffer::SampleBuf;
use crate::error::{AudioError, HelperError};
use crate::message::{ReportUnknown, ReportVerdict, SonarReport};
use crate::route::{InternalRoute, Route, RouteRefusal};
use crate::sync::{sync_len, FrameCutter};

/// Samples discarded at the start of every run (0.5 s): stream start-up, and time for the
/// playback to begin before the alignment.
pub const WARMUP_SAMPLES: usize = 24_000;
/// Frames of one monitor run (60 s at 25 pings per second); the children are then restarted,
/// the route checked again and the run realigned, so no child lives longer than a run.
pub const MONITOR_RUN_FRAMES: u32 = 1_500;
/// Frames between two route checks inside a monitor run (2 s).
pub const ROUTE_CHECK_FRAMES: u32 = 50;
/// Wait before checking a refused route or a failed run again.
pub const RETRY_PAUSE_MS: u64 = 5_000;
/// Consecutive failed runs after which the monitor gives up (the unit restarts it later).
pub const MAX_CONSECUTIVE_FAILURES: u32 = 5;
/// Longest bounded monitor, in seconds (one day).
pub const MAX_MONITOR_SECONDS: u32 = 86_400;

/// How many frames a calibration records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalibrationPlan {
    pings: u32,
    silences: u32,
}

impl CalibrationPlan {
    /// The self-test: the fewest frames the calibrator accepts.
    pub const SELF_TEST: Self = Self {
        pings: MIN_CALIBRATION_PINGS,
        silences: MIN_CALIBRATION_SILENCES,
    };

    /// The calibration: twice the minimum, within the calibrator's bounds.
    pub const CALIBRATION: Self = Self {
        pings: 2 * MIN_CALIBRATION_PINGS,
        silences: 2 * MIN_CALIBRATION_SILENCES,
    };

    /// A plan within the calibrator's bounds.
    ///
    /// # Errors
    ///
    /// [`HelperError::Calibration`] with `NotEnoughFrames` or `TooManyFrames`.
    pub fn new(pings: u32, silences: u32) -> Result<Self, HelperError> {
        if pings < MIN_CALIBRATION_PINGS || silences < MIN_CALIBRATION_SILENCES {
            return Err(soos_sonar::CalibrationError::NotEnoughFrames.into());
        }
        if pings > MAX_CALIBRATION_PINGS || silences > MAX_CALIBRATION_SILENCES {
            return Err(soos_sonar::CalibrationError::TooManyFrames.into());
        }
        Ok(Self { pings, silences })
    }

    /// Ping frames.
    #[must_use]
    pub const fn pings(&self) -> u32 {
        self.pings
    }

    /// Emission-free frames.
    #[must_use]
    pub const fn silences(&self) -> u32 {
        self.silences
    }
}

/// The configuration the helper plays: the DSP default at [`STREAM_RATE_HZ`].
#[must_use]
pub fn helper_config() -> SonarConfig {
    SonarConfig::default()
}

/// Checks the route; a refusal plays nothing.
///
/// # Errors
///
/// [`HelperError::Route`] or the query's [`AudioError`].
pub fn internal_route(backend: &mut dyn AudioBackend) -> Result<InternalRoute, HelperError> {
    match backend.route()? {
        Route::Internal(route) => Ok(route),
        Route::Refused(refusal) => Err(HelperError::Route(refusal)),
    }
}

fn to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn discard(capture: &mut dyn Capture, samples: usize) -> Result<(), HelperError> {
    let mut scratch = SampleBuf::new(soos_sonar::MAX_FRAME_SAMPLES)?;
    let mut left = samples;
    while left > 0 {
        let take = left.min(scratch.len());
        let slice = scratch
            .as_mut_slice()
            .get_mut(..take)
            .ok_or(AudioError::BadEmission)?;
        capture.read(slice)?;
        left = left.saturating_sub(take);
    }
    scratch.wipe();
    Ok(())
}

/// Runs a calibration of `plan` on the built-in route and returns the empty-room baseline.
/// Nothing is played when the route is refused; the silences are recorded with no playback
/// process at all.
///
/// # Errors
///
/// A [`HelperError`]: a route refusal, an audio failure, an alignment failure, or the
/// calibrator's refusal.
pub fn calibrate(
    backend: &mut dyn AudioBackend,
    config: &SonarConfig,
    plan: CalibrationPlan,
) -> Result<Baseline, HelperError> {
    calibrate_on_route(backend, config, plan).map(|(_, baseline)| baseline)
}

/// [`calibrate`], also returning the built-in route the baseline was recorded on (the route a
/// stored baseline is bound to, GitHub #819 PR 4).
///
/// # Errors
///
/// As [`calibrate`].
pub fn calibrate_on_route(
    backend: &mut dyn AudioBackend,
    config: &SonarConfig,
    plan: CalibrationPlan,
) -> Result<(InternalRoute, Baseline), HelperError> {
    let route = internal_route(backend)?;
    let analyzer = EchoAnalyzer::new(config);
    let frame_len = analyzer.frame_len();
    let mut calibrator = Calibrator::new(analyzer.clone());

    let silence_budget = to_u64(WARMUP_SAMPLES)
        .saturating_add(u64::from(plan.silences).saturating_mul(to_u64(frame_len)));
    {
        let mut capture = backend.start(&route, &Emission::Silence, silence_budget)?;
        discard(capture.as_mut(), WARMUP_SAMPLES)?;
        let mut frame = SampleBuf::new(frame_len)?;
        for _ in 0..plan.silences {
            capture.read(frame.as_mut_slice())?;
            let pushed = calibrator.push_silence(frame.as_slice());
            frame.wipe();
            pushed?;
        }
    }

    // Re-check right before anything is played: the default output or input may have changed
    // (headphones plugged in) while the silent run was recorded.
    if internal_route(backend)? != route {
        return Err(HelperError::Route(RouteRefusal::Changed));
    }
    let train = PingTrain::new(&analyzer)?;
    let period = train.period_len();
    let ping_budget = to_u64(WARMUP_SAMPLES)
        .saturating_add(to_u64(sync_len(period, frame_len)))
        .saturating_add(
            u64::from(plan.pings)
                .saturating_add(1)
                .saturating_mul(to_u64(period)),
        );
    let mut capture = backend.start(&route, &Emission::Pings(train), ping_budget)?;
    discard(capture.as_mut(), WARMUP_SAMPLES)?;
    let mut cutter = FrameCutter::align(capture.as_mut(), &analyzer, period)?;
    for index in 1..=plan.pings {
        let frame = cutter.next_frame(capture.as_mut())?;
        let pushed = calibrator.push_ping(frame);
        cutter.wipe();
        pushed?;
        // The same in-run check as the monitor: stop emitting when the route stops being
        // internal (the ping run is shorter than one check interval with the default plans).
        if index.checked_rem(ROUTE_CHECK_FRAMES) == Some(0)
            && !matches!(backend.route(), Ok(Route::Internal(ref now)) if *now == route)
        {
            return Err(HelperError::Route(RouteRefusal::Changed));
        }
    }
    drop(capture);
    Ok((route, calibrator.finish()?))
}

/// Bounds of a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorLimits {
    /// Total frames (a refused route or a failed run counts its pause as frames); `None` runs
    /// until the process is stopped.
    pub total_frames: Option<u64>,
    /// Frames of one run before the children are restarted.
    pub run_frames: u32,
    /// Frames between two route checks.
    pub route_check_frames: u32,
}

impl MonitorLimits {
    /// The service: unbounded total, the default run and check lengths.
    pub const SERVICE: Self = Self {
        total_frames: None,
        run_frames: MONITOR_RUN_FRAMES,
        route_check_frames: ROUTE_CHECK_FRAMES,
    };

    /// A monitor of `seconds` (at most [`MAX_MONITOR_SECONDS`]).
    #[must_use]
    pub fn seconds(seconds: u32) -> Self {
        Self {
            total_frames: Some(
                u64::from(seconds.min(MAX_MONITOR_SECONDS))
                    .saturating_mul(u64::from(PINGS_PER_SECOND)),
            ),
            ..Self::SERVICE
        }
    }
}

/// Emits a report when the verdict changes.
struct Reporter<'a> {
    seq: u32,
    last: Option<ReportVerdict>,
    sink: &'a mut dyn FnMut(SonarReport),
}

impl Reporter<'_> {
    fn report(&mut self, verdict: ReportVerdict) {
        if self.last == Some(verdict) {
            return;
        }
        self.last = Some(verdict);
        (self.sink)(SonarReport {
            seq: self.seq,
            verdict,
        });
        self.seq = self.seq.wrapping_add(1);
    }
}

/// Why a monitor run ended.
enum RunEnd {
    /// The run used its frames: restart.
    Expired,
    /// The output changed or the route is no longer internal: stop emitting, check again.
    RouteChanged,
    /// The total budget is spent.
    Budget,
}

/// Turns frames into verdict reports until the budget is spent. `report` is called on every
/// change of verdict. Every run is checked against the route rule before it starts and every
/// [`MonitorLimits::route_check_frames`] while it runs; an output change ends the run at once.
///
/// # Errors
///
/// The last [`HelperError`] after [`MAX_CONSECUTIVE_FAILURES`] failed runs in a row.
pub fn monitor(
    backend: &mut dyn AudioBackend,
    baseline: Baseline,
    estimator: EstimatorConfig,
    limits: MonitorLimits,
    report: &mut dyn FnMut(SonarReport),
) -> Result<(), HelperError> {
    monitor_guarded(backend, baseline, None, estimator, limits, report)
}

/// [`monitor`] with a stored baseline (GitHub #819 PR 4): every run also requires the route the
/// baseline was calibrated on; another built-in output or input is refused like an external
/// one ([`RouteRefusal::NotCalibrated`], `Unknown`, nothing played, checked again after the
/// pause).
///
/// # Errors
///
/// As [`monitor`].
pub fn monitor_stored(
    backend: &mut dyn AudioBackend,
    stored: StoredBaseline,
    estimator: EstimatorConfig,
    limits: MonitorLimits,
    report: &mut dyn FnMut(SonarReport),
) -> Result<(), HelperError> {
    let fingerprint = stored.fingerprint();
    monitor_guarded(
        backend,
        stored.into_baseline(),
        Some(fingerprint),
        estimator,
        limits,
        report,
    )
}

/// The built-in route, refused when it is not the calibrated one.
fn guarded_route(
    backend: &mut dyn AudioBackend,
    guard: Option<u64>,
) -> Result<InternalRoute, HelperError> {
    let route = internal_route(backend)?;
    match guard {
        Some(fingerprint) if route_fingerprint(&route) != fingerprint => {
            Err(HelperError::Route(RouteRefusal::NotCalibrated))
        }
        _ => Ok(route),
    }
}

fn monitor_guarded(
    backend: &mut dyn AudioBackend,
    baseline: Baseline,
    guard: Option<u64>,
    estimator: EstimatorConfig,
    limits: MonitorLimits,
    report: &mut dyn FnMut(SonarReport),
) -> Result<(), HelperError> {
    let analyzer = baseline.analyzer().clone();
    let train = PingTrain::new(&analyzer)?;
    let mut estimator = PresenceEstimator::new(baseline, estimator);
    let mut reporter = Reporter {
        seq: 0,
        last: None,
        sink: report,
    };
    let mut left = limits.total_frames;
    let mut failures = 0_u32;
    let pause_frames = RETRY_PAUSE_MS
        .saturating_mul(u64::from(PINGS_PER_SECOND))
        .div_ceil(1_000);
    let spend = |left: &mut Option<u64>, frames: u64| -> bool {
        match left {
            Some(n) => {
                *n = n.saturating_sub(frames);
                *n == 0
            }
            None => false,
        }
    };
    loop {
        if left == Some(0) {
            return Ok(());
        }
        let outcome = guarded_route(backend, guard).and_then(|route| {
            run_once(
                backend,
                &route,
                &analyzer,
                &train,
                &mut estimator,
                limits,
                &mut left,
                &mut reporter,
            )
        });
        match outcome {
            Ok(RunEnd::Budget) => return Ok(()),
            Ok(RunEnd::Expired) => failures = 0,
            Ok(RunEnd::RouteChanged) => {
                failures = 0;
                reporter.report(ReportVerdict::Unknown(ReportUnknown::OutputChanged));
            }
            Err(HelperError::Route(_)) => {
                failures = 0;
                reporter.report(ReportVerdict::Unknown(ReportUnknown::RouteNotInternal));
                if spend(&mut left, pause_frames) {
                    return Ok(());
                }
                backend.pause(Duration::from_millis(RETRY_PAUSE_MS));
            }
            Err(error) => {
                reporter.report(ReportVerdict::Unknown(ReportUnknown::AudioUnavailable));
                failures = failures.saturating_add(1);
                if failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err(error);
                }
                if spend(&mut left, pause_frames) {
                    return Ok(());
                }
                backend.pause(Duration::from_millis(RETRY_PAUSE_MS));
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one run needs the route, the analyser, the train, the estimator, the limits, the budget and the reporter"
)]
fn run_once(
    backend: &mut dyn AudioBackend,
    route: &InternalRoute,
    analyzer: &EchoAnalyzer,
    train: &PingTrain,
    estimator: &mut PresenceEstimator,
    limits: MonitorLimits,
    left: &mut Option<u64>,
    reporter: &mut Reporter<'_>,
) -> Result<RunEnd, HelperError> {
    let period = train.period_len();
    let frame_len = analyzer.frame_len();
    let run_frames = limits.run_frames.max(1);
    let budget = to_u64(WARMUP_SAMPLES)
        .saturating_add(to_u64(sync_len(period, frame_len)))
        .saturating_add(
            u64::from(run_frames)
                .saturating_add(1)
                .saturating_mul(to_u64(period)),
        );
    let mut capture = backend.start(route, &Emission::Pings(train.clone()), budget)?;
    discard(capture.as_mut(), WARMUP_SAMPLES)?;
    let mut cutter = FrameCutter::align(capture.as_mut(), analyzer, period)?;
    let check_every = limits.route_check_frames.max(1);
    for index in 1..=run_frames {
        if *left == Some(0) {
            return Ok(RunEnd::Budget);
        }
        let frame = cutter.next_frame(capture.as_mut())?;
        let verdict = estimator.observe(frame);
        cutter.wipe();
        if let Some(n) = left.as_mut() {
            *n = n.saturating_sub(1);
        }
        if verdict == Verdict::Unknown(UnknownCause::OutputChanged) {
            // Stop emitting before anything else: headphones may have been plugged in.
            drop(capture);
            return Ok(RunEnd::RouteChanged);
        }
        reporter.report(verdict.into());
        if index.checked_rem(check_every) == Some(0)
            && !matches!(backend.route(), Ok(Route::Internal(ref now)) if now == route)
        {
            drop(capture);
            return Ok(RunEnd::RouteChanged);
        }
    }
    Ok(RunEnd::Expired)
}

/// Frames per second of the monitor (one per ping).
#[must_use]
pub const fn frames_per_second() -> u32 {
    PINGS_PER_SECOND
}

/// Sample rate of the streams.
#[must_use]
pub const fn stream_rate_hz() -> u32 {
    STREAM_RATE_HZ
}
