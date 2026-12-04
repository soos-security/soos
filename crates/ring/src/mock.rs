//! Scripted in-memory sink (feature `mock-audio`, spec sections 3.4 and 12): records every call
//! with the sink it targeted, simulates level and mute per sink, injects failures, panics and
//! hooks. Test seam only; complete, never enabled in a production build.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    reason = "Test seam: scripted failures panic on purpose and the helper builders expect valid names"
)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::restore_file::Backend;
use crate::sink::{
    AudioError, AudioSink, Level, Playback, SinkClass, SinkHandle, SinkId, SinkInfo, SinkSnapshot,
};
use crate::tone::Tone;

/// One `AudioSink` operation, the key of failures, panics and hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    DefaultSink,
    ListSinks,
    Snapshot,
    ForceLevel,
    ReadLevel,
    Resolve,
    Restore,
    StartPlayback,
}

/// One recorded call; sinks are named by their `SinkId` text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    DefaultSink,
    ListSinks,
    Snapshot(String),
    ForceLevel(String, u8),
    ReadLevel(String),
    Resolve(String),
    Restore {
        sink: String,
        level: Level,
        muted: bool,
    },
    StartPlayback(String),
    PlaybackStopped(String),
}

type Hook = Box<dyn FnMut() + Send>;

struct State {
    default: SinkInfo,
    sinks: Vec<SinkInfo>,
    levels: HashMap<String, (Level, bool)>,
    calls: Vec<Call>,
    fail_always: HashMap<Op, AudioError>,
    fail_next: HashMap<Op, VecDeque<AudioError>>,
    panic_on: HashSet<Op>,
    hooks: HashMap<Op, Hook>,
    playback_starts: u32,
    playback: Option<Arc<AtomicBool>>,
    /// The family named by the last `prefer_backend` call.
    preferred: Option<Backend>,
    /// `resolve` answers `Gone` unless `preferred` equals this family (a two-backend sink).
    resolve_requires: Option<Backend>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A PipeWire-flavoured sink description for tests.
#[must_use]
pub fn pw_sink(node_id: u32, name: &str, class: SinkClass) -> SinkInfo {
    let id = SinkId::new(name).expect("test sink name must be valid");
    SinkInfo {
        id: id.clone(),
        handle: SinkHandle::PipeWire {
            node_id,
            node_name: id,
        },
        class,
    }
}

/// The sink given to the supervisor.
pub struct MockSink {
    state: Arc<Mutex<State>>,
}

/// The test's handle on the same state, usable after the sink moved into the supervisor.
#[derive(Clone)]
pub struct MockHandle {
    state: Arc<Mutex<State>>,
}

impl MockSink {
    /// `initial` is the level and mute every sink starts with.
    #[must_use]
    pub fn new(
        default: SinkInfo,
        all: Vec<SinkInfo>,
        initial: (Level, bool),
    ) -> (Self, MockHandle) {
        let levels = all
            .iter()
            .chain(std::iter::once(&default))
            .map(|s| (s.id.as_str().to_string(), initial.clone()))
            .collect();
        let state = Arc::new(Mutex::new(State {
            default,
            sinks: all,
            levels,
            calls: Vec::new(),
            fail_always: HashMap::new(),
            fail_next: HashMap::new(),
            panic_on: HashSet::new(),
            hooks: HashMap::new(),
            playback_starts: 0,
            playback: None,
            preferred: None,
            resolve_requires: None,
        }));
        (
            Self {
                state: Arc::clone(&state),
            },
            MockHandle { state },
        )
    }

    /// Records the call, runs the hook (lock released), then applies a scripted panic or failure.
    fn enter(&self, op: Op, call: Call) -> Result<(), AudioError> {
        let hook = {
            let mut s = lock(&self.state);
            s.calls.push(call);
            s.hooks.remove(&op)
        };
        if let Some(mut hook) = hook {
            hook();
            lock(&self.state).hooks.entry(op).or_insert(hook);
        }
        let mut s = lock(&self.state);
        if s.panic_on.contains(&op) {
            drop(s);
            panic!("scripted panic in {op:?}");
        }
        if let Some(err) = s.fail_next.get_mut(&op).and_then(VecDeque::pop_front) {
            return Err(err);
        }
        match s.fail_always.get(&op) {
            Some(err) => Err(err.clone()),
            None => Ok(()),
        }
    }
}

impl AudioSink for MockSink {
    fn prefer_backend(&mut self, backend: Backend) {
        lock(&self.state).preferred = Some(backend);
    }

    fn default_sink(&mut self) -> Result<SinkInfo, AudioError> {
        self.enter(Op::DefaultSink, Call::DefaultSink)?;
        Ok(lock(&self.state).default.clone())
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        self.enter(Op::ListSinks, Call::ListSinks)?;
        Ok(lock(&self.state).sinks.clone())
    }

    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError> {
        self.enter(Op::Snapshot, Call::Snapshot(sink.id.as_str().to_string()))?;
        let (level, muted) = lock(&self.state)
            .levels
            .get(sink.id.as_str())
            .cloned()
            .ok_or(AudioError::Gone)?;
        Ok(SinkSnapshot {
            sink: sink.clone(),
            level,
            muted,
        })
    }

    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError> {
        self.enter(
            Op::ForceLevel,
            Call::ForceLevel(sink.id.as_str().to_string(), volume_percent),
        )?;
        let milli = u32::from(volume_percent).saturating_mul(10);
        lock(&self.state).levels.insert(
            sink.id.as_str().to_string(),
            (Level::Uniform { milli }, false),
        );
        Ok(())
    }

    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError> {
        self.enter(Op::ReadLevel, Call::ReadLevel(sink.id.as_str().to_string()))?;
        lock(&self.state)
            .levels
            .get(sink.id.as_str())
            .cloned()
            .ok_or(AudioError::Gone)
    }

    fn resolve(&mut self, sink_name: &SinkId) -> Result<SinkInfo, AudioError> {
        self.enter(Op::Resolve, Call::Resolve(sink_name.as_str().to_string()))?;
        let s = lock(&self.state);
        if s.resolve_requires.is_some() && s.preferred != s.resolve_requires {
            return Err(AudioError::Gone);
        }
        s.sinks
            .iter()
            .chain(std::iter::once(&s.default))
            .find(|i| i.id == *sink_name)
            .cloned()
            .ok_or(AudioError::Gone)
    }

    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError> {
        self.enter(
            Op::Restore,
            Call::Restore {
                sink: snapshot.sink.id.as_str().to_string(),
                level: snapshot.level.clone(),
                muted: snapshot.muted,
            },
        )?;
        lock(&self.state).levels.insert(
            snapshot.sink.id.as_str().to_string(),
            (snapshot.level.clone(), snapshot.muted),
        );
        Ok(())
    }

    fn start_playback(
        &mut self,
        sink: &SinkInfo,
        _tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        let name = sink.id.as_str().to_string();
        self.enter(Op::StartPlayback, Call::StartPlayback(name.clone()))?;
        let alive = Arc::new(AtomicBool::new(true));
        let mut s = lock(&self.state);
        s.playback_starts = s.playback_starts.saturating_add(1);
        s.playback = Some(Arc::clone(&alive));
        Ok(Box::new(MockPlayback {
            state: Arc::clone(&self.state),
            name,
            alive,
            stopped: false,
        }))
    }
}

struct MockPlayback {
    state: Arc<Mutex<State>>,
    name: String,
    alive: Arc<AtomicBool>,
    stopped: bool,
}

impl Playback for MockPlayback {
    fn is_alive(&mut self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.alive.store(false, Ordering::SeqCst);
        lock(&self.state)
            .calls
            .push(Call::PlaybackStopped(self.name.clone()));
    }
}

impl MockHandle {
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        lock(&self.state).calls.clone()
    }

    pub fn clear_calls(&self) {
        lock(&self.state).calls.clear();
    }

    /// Simulated level and mute of `name`.
    #[must_use]
    pub fn level_of(&self, name: &str) -> Option<(Level, bool)> {
        lock(&self.state).levels.get(name).cloned()
    }

    /// Somebody (a thief, a volume key) changes the level behind the ring's back.
    pub fn set_level(&self, name: &str, level: Level, muted: bool) {
        lock(&self.state)
            .levels
            .insert(name.to_string(), (level, muted));
    }

    /// Every call of `op` fails with `err` until [`MockHandle::clear_failure`].
    pub fn fail_always(&self, op: Op, err: AudioError) {
        lock(&self.state).fail_always.insert(op, err);
    }

    pub fn clear_failure(&self, op: Op) {
        let mut s = lock(&self.state);
        s.fail_always.remove(&op);
        s.fail_next.remove(&op);
    }

    /// The next call of `op` fails once.
    pub fn fail_next(&self, op: Op, err: AudioError) {
        lock(&self.state)
            .fail_next
            .entry(op)
            .or_default()
            .push_back(err);
    }

    /// Every call of `op` panics inside the sink.
    pub fn panic_on(&self, op: Op) {
        lock(&self.state).panic_on.insert(op);
    }

    pub fn clear_panic(&self, op: Op) {
        lock(&self.state).panic_on.remove(&op);
    }

    /// Runs `hook` on the supervisor thread each time `op` is entered (the lock is released, so
    /// the hook may call `stop`, `shutdown(Duration::ZERO)` or the clock).
    pub fn set_hook(&self, op: Op, hook: impl FnMut() + Send + 'static) {
        lock(&self.state).hooks.insert(op, Box::new(hook));
    }

    pub fn clear_hook(&self, op: Op) {
        lock(&self.state).hooks.remove(&op);
    }

    /// How many playbacks were started.
    #[must_use]
    pub fn playback_starts(&self) -> u32 {
        lock(&self.state).playback_starts
    }

    #[must_use]
    pub fn playback_alive(&self) -> bool {
        lock(&self.state)
            .playback
            .as_ref()
            .is_some_and(|a| a.load(Ordering::SeqCst))
    }

    /// The playback child dies on its own.
    pub fn kill_playback(&self) {
        if let Some(alive) = lock(&self.state).playback.as_ref() {
            alive.store(false, Ordering::SeqCst);
        }
    }

    /// Makes `resolve` answer `Gone` until `prefer_backend(backend)` was called (a two-backend
    /// sink that selects its family lazily).
    pub fn require_backend_for_resolve(&self, backend: Backend) {
        lock(&self.state).resolve_requires = Some(backend);
    }

    /// The family named by the last `prefer_backend` call.
    #[must_use]
    pub fn preferred_backend(&self) -> Option<Backend> {
        lock(&self.state).preferred
    }

    /// Replaces the default sink (hot-plug).
    pub fn set_default(&self, sink: SinkInfo) {
        lock(&self.state).default = sink;
    }
}
