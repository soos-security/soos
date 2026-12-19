//! Test seam behind the `mock-audio` feature (`AI/MOCK_STRATEGY.md`): a scripted `pactl` runner
//! and a simulated room behind [`AudioBackend`]. Nothing here touches a sound device; a
//! production build never enables the feature.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_sonar::EchoAnalyzer;

use crate::audio::{AudioBackend, Capture, Emission};
use crate::baseline::encode_baseline;
use crate::error::{AudioError, BaselineError};
use crate::flow::{calibrate_on_route, helper_config, CalibrationPlan};
use crate::route::{EndpointName, InternalRoute, Route, RouteRefusal};
use crate::store::BaselineStore;
use crate::tools::{QueryRunner, Tool};

/// The recorded calls of a [`ScriptedRunner`].
pub type CallLog = Arc<Mutex<Vec<(Tool, Vec<String>)>>>;

/// A `pactl` runner that answers from a script and records every call.
#[derive(Debug, Default)]
pub struct ScriptedRunner {
    answers: VecDeque<Result<Vec<u8>, AudioError>>,
    /// Every `(tool, args)` the code under test ran.
    pub calls: CallLog,
}

impl ScriptedRunner {
    /// A runner that returns `answers` in order, then [`AudioError::Exit`].
    #[must_use]
    pub fn new(answers: Vec<Result<Vec<u8>, AudioError>>) -> Self {
        Self {
            answers: answers.into(),
            calls: Arc::default(),
        }
    }
}

impl QueryRunner for ScriptedRunner {
    fn query(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((tool, args.to_vec()));
        }
        self.answers.pop_front().unwrap_or(Err(AudioError::Exit))
    }
}

/// One acoustic state of the simulated room. Gains multiply the emitted samples; lags are in
/// samples after the emission (the direct path) or after the direct path (the reflectors).
#[derive(Debug, Clone, PartialEq)]
pub struct MockRoom {
    /// Playback-to-capture delay of the direct path, in samples from the start of the run.
    pub latency: usize,
    /// Direct speaker-to-microphone gain (zero: the output is muted or gone).
    pub direct_gain: f32,
    /// Reflectors as `(lag after the direct path, gain)`.
    pub reflectors: Vec<(usize, f32)>,
    /// Amplitude of the uniform noise.
    pub noise: f32,
}

impl MockRoom {
    /// A still empty room that calibrates with the default configuration.
    #[must_use]
    pub fn empty(guard_lags: usize) -> Self {
        Self {
            latency: 7_013,
            direct_gain: 6.0,
            reflectors: vec![
                (guard_lags.saturating_add(60), 0.6),
                (guard_lags.saturating_add(300), 0.3),
            ],
            noise: 0.004,
        }
    }

    /// The empty room with one more reflector (a person) at `bin` after the guard.
    #[must_use]
    pub fn with_person(guard_lags: usize, bin: usize, gain: f32) -> Self {
        let mut room = Self::empty(guard_lags);
        room.reflectors.push((guard_lags.saturating_add(bin), gain));
        room
    }
}

/// What the mock recorded.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MockLog {
    /// Route checks.
    pub route_checks: u32,
    /// Every started run: `true` when it played pings.
    pub runs: Vec<bool>,
    /// Pauses asked for.
    pub pauses: Vec<Duration>,
    /// Samples read per run.
    pub samples_read: Vec<u64>,
}

/// The scripted backend.
#[derive(Debug)]
pub struct MockAudio {
    routes: VecDeque<Result<Route, AudioError>>,
    last_route: Result<Route, AudioError>,
    /// One scene per run (the last one repeats): `(first sample, room)` changes within the run.
    scenes: VecDeque<Vec<(u64, MockRoom)>>,
    last_scene: Vec<(u64, MockRoom)>,
    start_errors: VecDeque<Option<AudioError>>,
    seed: u64,
    /// The record of what happened.
    pub log: Arc<Mutex<MockLog>>,
}

/// An internal route with fixed names, as the rule would build it.
///
/// # Panics
///
/// Never: the names are valid constants.
#[must_use]
pub fn internal_route() -> Route {
    internal_route_named(
        "alsa_output.pci-0000_00_1f.3.analog-stereo",
        "alsa_input.pci-0000_00_1f.3.analog-stereo",
    )
}

/// An internal route with the given names (another built-in output or input, GitHub #819 PR 4);
/// a refused route when a name is not valid.
#[must_use]
pub fn internal_route_named(sink: &str, source: &str) -> Route {
    match (EndpointName::new(sink), EndpointName::new(source)) {
        (Ok(sink), Ok(source)) => Route::Internal(InternalRoute::new(sink, source)),
        _ => Route::Refused(RouteRefusal::NoDefault),
    }
}

impl MockAudio {
    /// A backend whose route answers are `routes` (the last repeats) and whose runs see
    /// `scenes` (one per run, the last repeats).
    #[must_use]
    pub fn new(routes: Vec<Result<Route, AudioError>>, scenes: Vec<Vec<(u64, MockRoom)>>) -> Self {
        let mut routes: VecDeque<_> = routes.into();
        let last_route = routes
            .back()
            .cloned()
            .unwrap_or(Ok(Route::Refused(RouteRefusal::NoDefault)));
        if routes.len() == 1 {
            routes.clear();
        }
        let mut scenes: VecDeque<_> = scenes.into();
        let last_scene = scenes.back().cloned().unwrap_or_default();
        if scenes.len() == 1 {
            scenes.clear();
        }
        Self {
            routes,
            last_route,
            scenes,
            last_scene,
            start_errors: VecDeque::new(),
            seed: 0x9E37_79B9_7F4A_7C15,
            log: Arc::default(),
        }
    }

    /// Makes the next runs fail to start with these errors (`None`: start normally).
    #[must_use]
    pub fn with_start_errors(mut self, errors: Vec<Option<AudioError>>) -> Self {
        self.start_errors = errors.into();
        self
    }
}

impl AudioBackend for MockAudio {
    fn route(&mut self) -> Result<Route, AudioError> {
        if let Ok(mut log) = self.log.lock() {
            log.route_checks = log.route_checks.saturating_add(1);
        }
        self.routes
            .pop_front()
            .unwrap_or_else(|| self.last_route.clone())
    }

    fn start(
        &mut self,
        _route: &InternalRoute,
        emission: &Emission,
        max_samples: u64,
    ) -> Result<Box<dyn Capture>, AudioError> {
        if let Some(Some(error)) = self.start_errors.pop_front() {
            return Err(error);
        }
        let scene = self
            .scenes
            .pop_front()
            .unwrap_or_else(|| self.last_scene.clone());
        let period = match emission {
            Emission::Silence => None,
            Emission::Pings(train) => Some(train.samples().to_vec()),
        };
        let index = if let Ok(mut log) = self.log.lock() {
            log.runs.push(period.is_some());
            log.samples_read.push(0);
            log.runs.len().saturating_sub(1)
        } else {
            0
        };
        self.seed = self
            .seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        Ok(Box::new(MockCapture {
            period,
            scene,
            position: 0,
            remaining: max_samples,
            rng: self.seed | 1,
            log: Arc::clone(&self.log),
            index,
        }))
    }

    fn pause(&mut self, duration: Duration) {
        if let Ok(mut log) = self.log.lock() {
            log.pauses.push(duration);
        }
    }
}

struct MockCapture {
    period: Option<Vec<f32>>,
    scene: Vec<(u64, MockRoom)>,
    position: u64,
    remaining: u64,
    rng: u64,
    log: Arc<Mutex<MockLog>>,
    index: usize,
}

impl MockCapture {
    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let v = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D);
        #[allow(
            clippy::cast_precision_loss,
            reason = "a 24-bit integer converts exactly to f32"
        )]
        let unit = (v >> 40) as f32 / 16_777_216.0;
        2.0 * unit - 1.0
    }

    fn sample(&mut self) -> f32 {
        let noise = self.noise();
        let Some(room) = room_at(&self.scene, self.position) else {
            return 0.0;
        };
        let mut value = room.noise * noise;
        if let Some(period) = self.period.as_deref() {
            value += room.direct_gain * tap(period, self.position, room.latency);
            for (lag, gain) in &room.reflectors {
                value += gain * tap(period, self.position, room.latency.saturating_add(*lag));
            }
        }
        value
    }
}

/// The room in force at `position`.
fn room_at(scene: &[(u64, MockRoom)], position: u64) -> Option<&MockRoom> {
    scene
        .iter()
        .rfind(|(from, _)| *from <= position)
        .map(|(_, room)| room)
}

/// The periodic emission heard `lag` samples late at `position` (zero before it starts).
fn tap(period: &[f32], position: u64, lag: usize) -> f32 {
    let len = u64::try_from(period.len()).unwrap_or(u64::MAX).max(1);
    let lag = u64::try_from(lag).unwrap_or(u64::MAX);
    position
        .checked_sub(lag)
        .and_then(|since| since.checked_rem(len))
        .and_then(|at| usize::try_from(at).ok())
        .and_then(|at| period.get(at).copied())
        .unwrap_or(0.0)
}

impl Capture for MockCapture {
    fn read(&mut self, out: &mut [f32]) -> Result<(), AudioError> {
        let wanted = u64::try_from(out.len()).unwrap_or(u64::MAX);
        if wanted > self.remaining {
            return Err(AudioError::RunExpired);
        }
        self.remaining = self.remaining.saturating_sub(wanted);
        for slot in out.iter_mut() {
            *slot = self.sample();
            self.position = self.position.saturating_add(1);
        }
        if let Ok(mut log) = self.log.lock() {
            if let Some(read) = log.samples_read.get_mut(self.index) {
                *read = read.saturating_add(wanted);
            }
        }
        Ok(())
    }
}

/// An in-memory [`BaselineStore`] (GitHub #819 PR 4): what `--calibrate` saved, what `--monitor`
/// loads, and how many saves happened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryStore {
    /// The stored record, `None` before any save.
    pub bytes: Option<Vec<u8>>,
    /// Number of successful saves.
    pub saves: u32,
    /// When set, every save fails with this error.
    pub save_error: Option<BaselineError>,
}

impl BaselineStore for MemoryStore {
    fn load(&mut self) -> Result<Vec<u8>, BaselineError> {
        self.bytes.clone().ok_or(BaselineError::Missing)
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), BaselineError> {
        if let Some(error) = self.save_error {
            return Err(error);
        }
        self.bytes = Some(bytes.to_vec());
        self.saves = self.saves.saturating_add(1);
        Ok(())
    }
}

impl MemoryStore {
    /// A store holding a baseline calibrated on [`internal_route`] in an empty simulated room,
    /// as `--calibrate` would save it; empty if that calibration failed (never with the mock).
    #[must_use]
    pub fn calibrated() -> Self {
        let config = helper_config();
        let guard = EchoAnalyzer::new(&config).guard_lags();
        let mut mock = MockAudio::new(
            vec![Ok(internal_route())],
            vec![vec![(0, MockRoom::empty(guard))]],
        );
        let bytes = calibrate_on_route(&mut mock, &config, CalibrationPlan::CALIBRATION)
            .ok()
            .and_then(|(route, baseline)| encode_baseline(&baseline, &config, &route).ok());
        Self {
            bytes,
            ..Self::default()
        }
    }
}
