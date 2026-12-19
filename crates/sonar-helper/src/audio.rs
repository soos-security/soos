//! The audio seam: [`AudioBackend`] reads the route and starts one capture run, optionally with a
//! ping train playing; [`SystemAudio`] does it with the fixed-path tools, the `mock-audio`
//! feature with a simulated room (`AI/MOCK_STRATEGY.md`).
//!
//! A run is bounded twice: by its sample budget (`max_samples`, past which a read fails with
//! [`AudioError::RunExpired`]) and by the read deadline of every chunk. Dropping the capture
//! stops the playback at once: no emission outlives its run.

use std::path::PathBuf;
use std::time::Duration;

use soos_sonar::{EchoAnalyzer, MAX_FRAME_SAMPLES};

use crate::error::AudioError;
use crate::route::{read_route, InternalRoute, Route};
use crate::tools::{resolve, QueryRunner, StreamChildren, Tool};

/// The only sample rate the helper asks for (the tools resample when the device differs).
pub const STREAM_RATE_HZ: u32 = 48_000;
/// Pings per second: one analysed frame per ping.
pub const PINGS_PER_SECOND: u32 = 25;
/// Longest ping period, in samples (the longest analysed frame).
pub const MAX_PERIOD_SAMPLES: usize = MAX_FRAME_SAMPLES;
/// Wait for the first and every later chunk of a capture.
pub const READ_DEADLINE_MS: u64 = 2_000;

/// What plays during a capture run.
#[derive(Clone, PartialEq)]
pub enum Emission {
    /// Nothing: no playback process is started at all (calibration noise floor).
    Silence,
    /// One ping period (the chirp, then zeros) repeated until the run ends.
    Pings(PingTrain),
}

impl std::fmt::Debug for Emission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Silence => f.write_str("Silence"),
            Self::Pings(train) => f
                .debug_struct("Pings")
                .field("period", &train.period_len())
                .finish(),
        }
    }
}

/// One ping period: the chirp of the analyser followed by zeros, at most
/// [`MAX_PERIOD_SAMPLES`] long and never shorter than one analysed frame.
#[derive(Clone, PartialEq)]
pub struct PingTrain {
    period: Vec<f32>,
}

impl PingTrain {
    /// The period for `analyzer`: `max(frame_len, rate / PINGS_PER_SECOND)` samples.
    ///
    /// # Errors
    ///
    /// [`AudioError::BadEmission`] when the frame or the chirp does not fit the bound.
    pub fn new(analyzer: &EchoAnalyzer) -> Result<Self, AudioError> {
        let rate = analyzer.chirp().config().sample_rate().hz();
        let paced =
            usize::try_from(rate / PINGS_PER_SECOND).map_err(|_| AudioError::BadEmission)?;
        let len = analyzer.frame_len().max(paced);
        let chirp = analyzer.chirp().emission();
        if len > MAX_PERIOD_SAMPLES || chirp.is_empty() || chirp.len() > len {
            return Err(AudioError::BadEmission);
        }
        let mut period = Vec::with_capacity(len);
        period.extend_from_slice(chirp);
        period.resize(len, 0.0);
        Ok(Self { period })
    }

    /// Samples of one period.
    #[must_use]
    pub fn period_len(&self) -> usize {
        self.period.len()
    }

    /// The samples of one period.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.period
    }
}

/// A running capture (and its playback, if any). Dropping it stops both.
pub trait Capture {
    /// Fills `out` with the next captured samples.
    ///
    /// # Errors
    ///
    /// [`AudioError::RunExpired`] past the run's sample budget, [`AudioError::Timeout`],
    /// [`AudioError::EndOfStream`].
    fn read(&mut self, out: &mut [f32]) -> Result<(), AudioError>;
}

/// The seam between the helper flows and the audio system.
pub trait AudioBackend {
    /// Reads the default output and input and applies the internal-speaker rule.
    ///
    /// # Errors
    ///
    /// An [`AudioError`] of the queries (treated as no emission).
    fn route(&mut self) -> Result<Route, AudioError>;

    /// Starts one capture run on `route` with `emission`, reading at most `max_samples`.
    ///
    /// # Errors
    ///
    /// An [`AudioError`] of the tools.
    fn start(
        &mut self,
        route: &InternalRoute,
        emission: &Emission,
        max_samples: u64,
    ) -> Result<Box<dyn Capture>, AudioError>;

    /// Waits before a retry (no-op in the mock).
    fn pause(&mut self, duration: Duration);
}

/// The PipeWire node properties of every stream: never moved to another device when the target
/// goes away (`node.dont-reconnect`), and never linked to the default device when the target is
/// missing at link time (`node.dont-fallback`). The stream fails instead, and so does the run.
pub const STREAM_PROPERTIES: &str =
    "{ \"node.dont-reconnect\": true, \"node.dont-fallback\": true }";

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

/// `pw-cat` arguments of a playback (`playback = true`) or capture stream on `target`: raw mono
/// 32-bit float at [`STREAM_RATE_HZ`], pinned to `target` by [`STREAM_PROPERTIES`]. No volume,
/// mute, port or default is ever set. There is no `pacat` path: `pacat` cannot forbid the
/// server's fallback to the default device, so without `pw-cat` nothing is played.
#[must_use]
pub fn stream_args(playback: bool, target: &str) -> Vec<String> {
    let mut args = strings(&[
        if playback { "--playback" } else { "--record" },
        "--raw",
        "--rate",
        "48000",
        "--channels",
        "1",
        "--format",
        "f32",
        "--latency",
        "20ms",
        "--properties",
        STREAM_PROPERTIES,
        "--target",
    ]);
    args.push(target.to_string());
    args.push("-".to_string());
    args
}

/// The production backend: route through `pactl`, streams through `pw-cat` only.
pub struct SystemAudio<R: QueryRunner> {
    runner: R,
    runtime_dir: PathBuf,
}

impl<R: QueryRunner> SystemAudio<R> {
    /// A backend whose children see only `XDG_RUNTIME_DIR=runtime_dir`.
    pub const fn new(runner: R, runtime_dir: PathBuf) -> Self {
        Self {
            runner,
            runtime_dir,
        }
    }
}

struct SystemCapture {
    children: StreamChildren,
    remaining: u64,
}

impl Capture for SystemCapture {
    fn read(&mut self, out: &mut [f32]) -> Result<(), AudioError> {
        let wanted = u64::try_from(out.len()).unwrap_or(u64::MAX);
        if wanted > self.remaining {
            return Err(AudioError::RunExpired);
        }
        self.remaining = self.remaining.saturating_sub(wanted);
        self.children.read_samples(out)
    }
}

impl<R: QueryRunner> AudioBackend for SystemAudio<R> {
    fn route(&mut self) -> Result<Route, AudioError> {
        read_route(&mut self.runner)
    }

    fn start(
        &mut self,
        route: &InternalRoute,
        emission: &Emission,
        max_samples: u64,
    ) -> Result<Box<dyn Capture>, AudioError> {
        // No `pw-cat`: no stream at all (a PulseAudio-only system plays nothing).
        let path = resolve(Tool::PwCat)?;
        let capture_args = stream_args(false, route.source().as_str());
        let playback = match emission {
            Emission::Silence => None,
            Emission::Pings(train) => Some((
                path.as_path(),
                stream_args(true, route.sink().as_str()),
                train.samples().to_vec(),
            )),
        };
        let playback_ref = playback
            .as_ref()
            .map(|(p, args, period)| (*p, args.as_slice(), period.clone()));
        let children = StreamChildren::spawn(
            (&path, &capture_args),
            playback_ref,
            &self.runtime_dir,
            Duration::from_millis(READ_DEADLINE_MS),
        )?;
        Ok(Box::new(SystemCapture {
            children,
            remaining: max_samples,
        }))
    }

    fn pause(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
