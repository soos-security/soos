//! Command line of `soos-sonar-helper`. Every printed line is a result class with bounded
//! numbers (frame counts, the sample rate): never a sample, level, SNR, spectrum or device name
//! (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", item (5)).

use std::io::Write;

use soos_sonar::EstimatorConfig;

use crate::audio::AudioBackend;
use crate::baseline::{decode_baseline, encode_baseline, StoredBaseline};
use crate::error::{BaselineError, HelperError};
use crate::flow::{
    calibrate, calibrate_on_route, helper_config, internal_route, monitor_stored, stream_rate_hz,
    CalibrationPlan, MonitorLimits, MAX_MONITOR_SECONDS,
};
use crate::route::Route;
use crate::store::BaselineStore;

/// Success.
pub const EXIT_OK: u8 = 0;
/// A transient audio failure (worth a retry).
pub const EXIT_FAILED: u8 = 1;
/// A refusal: the route is not the built-in speaker and microphone, the run could not be
/// aligned, or the calibration refused. Not retried by the unit.
pub const EXIT_REFUSED: u8 = 2;
/// A bad argument or an unusable environment (`EX_CONFIG`, like the other soos user helpers).
pub const EXIT_USAGE: u8 = 78;

/// The usage text.
pub const USAGE: &str =
    "usage: soos-sonar-helper --check-route | --self-test | --calibrate | --monitor [--seconds N]
Experimental ultrasonic sonar helper of soos (GitHub #819). Plays a near-ultrasonic chirp
(18.75-20.75 kHz) only on the built-in speaker; some young people and most pets hear it.
  --check-route  read the default output and input; plays nothing
  --self-test    check that the speaker and microphone pass the band (about 2 s of pings)
  --calibrate    calibrate the empty room and keep the baseline (echo magnitudes, never
                 audio) in ~/.local/state/soos/sonar-baseline; leave the desk first
  --monitor      load the baseline, then print a verdict line on every change (--seconds
                 bounds it); without a usable baseline it plays nothing and exits";

/// What the command line asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Print the usage.
    Help,
    /// Print the version.
    Version,
    /// Route rule only, no emission.
    CheckRoute,
    /// Minimal calibration, result class only.
    SelfTest,
    /// Full calibration, result class only.
    Calibrate,
    /// Calibration, then verdicts; `None` runs until stopped.
    Monitor(Option<u32>),
}

/// Parses the arguments (without the program name).
///
/// # Errors
///
/// A fixed message for a missing, unknown, repeated or out-of-range argument.
pub fn parse_args(args: &[String]) -> Result<Mode, &'static str> {
    let mut mode: Option<Mode> = None;
    let mut seconds: Option<u32> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let next = match arg.as_str() {
            "--help" | "-h" => Mode::Help,
            "--version" => Mode::Version,
            "--check-route" => Mode::CheckRoute,
            "--self-test" => Mode::SelfTest,
            "--calibrate" => Mode::Calibrate,
            "--monitor" => Mode::Monitor(None),
            "--seconds" => {
                let value = iter.next().ok_or("--seconds needs a value")?;
                if seconds.is_some() {
                    return Err("--seconds given twice");
                }
                let parsed = value
                    .parse::<u32>()
                    .ok()
                    .filter(|s| (1..=MAX_MONITOR_SECONDS).contains(s))
                    .ok_or("--seconds must be 1 to 86400")?;
                seconds = Some(parsed);
                continue;
            }
            _ => return Err("unknown argument"),
        };
        if mode.is_some() {
            return Err("give exactly one mode");
        }
        mode = Some(next);
    }
    match (mode, seconds) {
        (None, _) => Err("give exactly one mode"),
        (Some(Mode::Monitor(_)), Some(s)) => Ok(Mode::Monitor(Some(s))),
        (Some(_), Some(_)) => Err("--seconds only applies to --monitor"),
        (Some(m), None) => Ok(m),
    }
}

fn exit_for(error: HelperError) -> u8 {
    if error.is_refusal() {
        EXIT_REFUSED
    } else {
        EXIT_FAILED
    }
}

fn verb(error: HelperError) -> &'static str {
    if error.is_refusal() {
        "refused"
    } else {
        "failed"
    }
}

/// The absolute path of a file store (`baseline path <path>`), so the owner sees where
/// `--calibrate` saved and where `--monitor` looked: a shell with another `XDG_STATE_HOME` than
/// the systemd user manager uses another file (GitHub #819 PR 4 review). Nothing for a store
/// without a path. The path is the owner's own state directory, never a secret.
fn write_location(out: &mut dyn Write, store: &dyn BaselineStore) -> std::io::Result<()> {
    match store.location() {
        Some(path) => writeln!(out, "baseline path {}", path.display()),
        None => Ok(()),
    }
}

/// Runs `mode` on `backend` with the baseline `store`, writing result lines to `out`. Returns
/// the exit code.
pub fn run(
    mode: Mode,
    backend: &mut dyn AudioBackend,
    store: &mut dyn BaselineStore,
    out: &mut dyn Write,
) -> u8 {
    run_forwarding(mode, backend, store, out, &mut |_| {})
}

/// The stored baseline, decoded for the helper's configuration.
fn load_baseline(store: &mut dyn BaselineStore) -> Result<StoredBaseline, BaselineError> {
    let bytes = store.load()?;
    decode_baseline(&bytes, &helper_config())
}

/// [`run`], also handing every `--monitor` report to `forward` (the daemon link of GitHub #819
/// PR 3) after printing it. The other modes never call `forward`. `--calibrate` saves the
/// baseline in `store` (GitHub #819 PR 4); `--monitor` loads it and never calibrates.
pub fn run_forwarding(
    mode: Mode,
    backend: &mut dyn AudioBackend,
    store: &mut dyn BaselineStore,
    out: &mut dyn Write,
    forward: &mut dyn FnMut(crate::message::SonarReport),
) -> u8 {
    let config = helper_config();
    let result = match mode {
        Mode::Help => writeln!(out, "{USAGE}").map(|()| EXIT_OK),
        Mode::Version => {
            writeln!(out, "soos-sonar-helper {}", env!("CARGO_PKG_VERSION")).map(|()| EXIT_OK)
        }
        Mode::CheckRoute => match internal_route(backend) {
            Ok(_) => writeln!(out, "route internal").map(|()| EXIT_OK),
            Err(error) => writeln!(out, "route {} {}", verb(error), error.describe())
                .map(|()| exit_for(error)),
        },
        Mode::SelfTest => {
            let plan = CalibrationPlan::SELF_TEST;
            match calibrate(backend, &config, plan) {
                Ok(_) => writeln!(
                    out,
                    "self-test ok pings {} silences {} rate {}",
                    plan.pings(),
                    plan.silences(),
                    stream_rate_hz()
                )
                .map(|()| EXIT_OK),
                Err(error) => writeln!(out, "self-test {} {}", verb(error), error.describe())
                    .map(|()| exit_for(error)),
            }
        }
        Mode::Calibrate => {
            let plan = CalibrationPlan::CALIBRATION;
            let saved = calibrate_on_route(backend, &config, plan).and_then(|(route, baseline)| {
                let bytes = encode_baseline(&baseline, &config, &route)?;
                store.save(&bytes)?;
                Ok(())
            });
            match saved {
                Ok(()) => writeln!(
                    out,
                    "calibration ok pings {} silences {} rate {} saved",
                    plan.pings(),
                    plan.silences(),
                    stream_rate_hz()
                )
                .and_then(|()| write_location(out, store))
                .map(|()| EXIT_OK),
                Err(error) => writeln!(out, "calibration {} {}", verb(error), error.describe())
                    .map(|()| exit_for(error)),
            }
        }
        Mode::Monitor(seconds) => match load_baseline(store) {
            Err(error) => {
                let missing = error == BaselineError::Missing;
                let error = HelperError::Baseline(error);
                writeln!(out, "monitor {} {}", verb(error), error.describe())
                    .and_then(|()| {
                        if missing {
                            write_location(out, store)
                        } else {
                            Ok(())
                        }
                    })
                    .map(|()| exit_for(error))
            }
            // A different built-in output or input at start: the baseline is not for it.
            Ok(stored) if matches!(backend.route(), Ok(Route::Internal(ref now)) if !stored.matches(now)) =>
            {
                let error = HelperError::Baseline(BaselineError::RouteChanged);
                writeln!(out, "monitor {} {}", verb(error), error.describe())
                    .map(|()| exit_for(error))
            }
            Ok(stored) => {
                let _ = writeln!(out, "baseline loaded rate {}", stream_rate_hz());
                let limits = seconds.map_or(MonitorLimits::SERVICE, MonitorLimits::seconds);
                let mut print = |report: crate::message::SonarReport| {
                    let _ = writeln!(out, "{}", report.line());
                    forward(report);
                };
                let outcome = monitor_stored(
                    backend,
                    stored,
                    EstimatorConfig::default(),
                    limits,
                    &mut print,
                );
                match outcome {
                    Ok(()) => writeln!(out, "monitor done").map(|()| EXIT_OK),
                    Err(error) => writeln!(out, "monitor {} {}", verb(error), error.describe())
                        .map(|()| exit_for(error)),
                }
            }
        },
    };
    result.unwrap_or(EXIT_FAILED)
}
