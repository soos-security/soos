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

/// Which family of stream tools a run uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTools {
    /// `pw-cat --playback` and `pw-cat --record`.
    PipeWire,
    /// `pacat --playback` and `pacat --record`.
    Pulse,
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

/// Arguments of a playback (`playback = true`) or capture stream on `target`: raw mono 32-bit
/// float at [`STREAM_RATE_HZ`]. No volume, mute, port or default is ever set; a PipeWire stream
/// is not moved to another device when its target goes away.
#[must_use]
pub fn stream_args(tools: StreamTools, playback: bool, target: &str) -> Vec<String> {
    match tools {
        StreamTools::PipeWire => {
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
                "{ \"node.dont-reconnect\": true }",
                "--target",
            ]);
            args.push(target.to_string());
            args.push("-".to_string());
            args
        }
        StreamTools::Pulse => {
            let mut args = strings(&[
                if playback { "--playback" } else { "--record" },
                "--raw",
                "--format=float32le",
                "--rate=48000",
                "--channels=1",
                "--latency-msec=20",
                "--client-name=soos-sonar-helper",
            ]);
            args.push(format!("--device={target}"));
            args
        }
    }
}

/// The production backend: route through `pactl`, streams through `pw-cat` (or `pacat`).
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
        let (tools, path) = match resolve(Tool::PwCat) {
            Ok(path) => (StreamTools::PipeWire, path),
            Err(_) => (StreamTools::Pulse, resolve(Tool::Pacat)?),
        };
        let capture_args = stream_args(tools, false, route.source().as_str());
        let playback = match emission {
            Emission::Silence => None,
            Emission::Pings(train) => Some((
                path.as_path(),
                stream_args(tools, true, route.sink().as_str()),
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
