//! Intruder alarm fixtures of the remote contract tests (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.6, §1b.7, §1b.11 tests 15 to 30).
//!
//! - [`start_intruder`]: `serve` with the failed-password alerts on a [`ScriptedJournal`],
//!   the ring on an [`AlarmControl`] double (or the REAL `RingSupervisor` over the mock sink,
//!   or no ring at all), optional Web Push, a kill-switch path in the temp dir (absent until
//!   a test creates it), the intruder state file next to the other stores, and an optional
//!   engine probe (the panic seam of test 30). Paused tokio time (timing rule F14).
//! - The intruder configuration is set on the parsed `RemoteConfig` directly
//!   (`config.intruder`), so the parsing contract stays in `intruder_config_tests.rs`.
//! - The state file is written by the test as raw JSON (0600, atomic rename) exactly as
//!   `soos-gui` would, without going through the codec under test.
//!
//! Contract choices where the spec is silent: the state file is checked against
//! `ServerState::file_owner_uid` (the seam of the other stores); the state path is wired with
//! `ServerState::with_intruder_state_path`; the panic seam is
//! `ServerState::with_intruder_engine_probe`, called at the start of every engine tick.
//!
//! Include with `#[path = "common/passkey.rs"] mod passkey;`,
//! `#[path = "common/harness.rs"] mod harness;`, `#[path = "common/push.rs"] mod push;`,
//! `#[path = "common/ring.rs"] mod ring;`, `#[path = "common/journal.rs"] mod journal;`
//! then `#[path = "common/intruder.rs"] mod intruder;`.

#![allow(
    dead_code,
    unused_imports,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::oneshot;
use tokio::task::yield_now;

use soos_intruder::Threshold;
use soos_remote::alerts::AlertSettings;
use soos_remote::config::{parse_config, IntruderConfig, PushPreviews};
use soos_remote::journal::OwnerLogin;
use soos_remote::push::PushSettings;
use soos_remote::ring::RingSettings;
use soos_remote::server::{serve, ServerState};
use soos_remote::{
    CREDENTIALS_FILE_NAME, DEFAULT_POLL_INTERVAL_MS, INTRUDER_PATH, INTRUDER_TICK_MS,
    JOURNAL_IDLE_TICK_MS, PAIR_WINDOW_US, PUSH_STORE_FILE_NAME,
};
use soos_ring::mock::{MockHandle, MockSink};
use soos_ring::{
    EndReason, Level, ManualClock, RestoreFile, RingControl, RingError, RingOutput, RingPhase,
    RingRequest, RingStarted, RingSupervisor,
};

use super::harness::*;
use super::journal::*;
use super::passkey::*;
use super::push::FakeTransport;
use super::ring::{internal, original, Recorder, INTERNAL_NAME};

/// The state file name of the spec (literal on purpose: the invariant keeps it out of
/// `crates/remote/src`, not out of the tests).
pub const STATE_FILE: &str = "remote-intruder-alarm.json";
/// The fixed key set of the status document (spec §1b.7).
pub const STATUS_KEYS: [&str; 9] = [
    "armed",
    "count",
    "enabled",
    "reason",
    "remaining_s",
    "state",
    "state_file",
    "threshold",
    "watching",
];
/// Real-time ceiling of a wait on a blocking ring call.
pub const REAL_WAIT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------------------
// Ring double
// ---------------------------------------------------------------------------------------

/// A `RingControl` double whose phase the test drives; every call is recorded. By default a
/// stop ends the ring at once (`Idle`), like a supervisor that restores quickly.
pub struct AlarmControl {
    pub starts: Mutex<Vec<RingRequest>>,
    pub stops: Mutex<Vec<EndReason>>,
    pub phase: Mutex<RingPhase>,
    pub start_error: Mutex<Option<RingError>>,
    pub idle_on_stop: AtomicBool,
    pub shutdowns: Mutex<Vec<Duration>>,
    /// Part 1c F-2 (opt-in, default `false` so every 1b test is unchanged): a start while the
    /// phase is not `Idle` is refused with `RingError::Busy` (recorded first), like the real
    /// supervisor (`supervisor.rs:969`).
    pub refuse_while_busy: AtomicBool,
}

impl AlarmControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            starts: Mutex::new(Vec::new()),
            stops: Mutex::new(Vec::new()),
            phase: Mutex::new(RingPhase::Idle),
            start_error: Mutex::new(None),
            idle_on_stop: AtomicBool::new(true),
            shutdowns: Mutex::new(Vec::new()),
            refuse_while_busy: AtomicBool::new(false),
        })
    }

    pub fn start_count(&self) -> usize {
        self.starts.lock().unwrap().len()
    }

    pub fn starts(&self) -> Vec<RingRequest> {
        self.starts.lock().unwrap().clone()
    }

    pub fn stops(&self) -> Vec<EndReason> {
        self.stops.lock().unwrap().clone()
    }

    pub fn set_phase(&self, phase: RingPhase) {
        *self.phase.lock().unwrap() = phase;
    }
}

impl RingControl for AlarmControl {
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError> {
        self.starts.lock().unwrap().push(request);
        if let Some(error) = self.start_error.lock().unwrap().clone() {
            return Err(error);
        }
        if self.refuse_while_busy.load(Ordering::SeqCst)
            && *self.phase.lock().unwrap() != RingPhase::Idle
        {
            return Err(RingError::Busy);
        }
        let duration = request.duration();
        *self.phase.lock().unwrap() = RingPhase::Ringing {
            remaining: duration,
        };
        Ok(RingStarted {
            output: RingOutput::DefaultOutput,
            volume_percent: request.volume_percent(),
            duration,
        })
    }

    fn stop(&self, reason: EndReason) {
        self.stops.lock().unwrap().push(reason);
        if self.idle_on_stop.load(Ordering::SeqCst) {
            *self.phase.lock().unwrap() = RingPhase::Idle;
        }
    }

    fn phase(&self) -> RingPhase {
        *self.phase.lock().unwrap()
    }

    fn since_last_end(&self) -> Option<Duration> {
        None
    }

    fn current_output(&self) -> Result<Option<RingOutput>, RingError> {
        Ok(Some(RingOutput::DefaultOutput))
    }

    fn shutdown(&self, deadline: Duration) -> bool {
        self.shutdowns.lock().unwrap().push(deadline);
        *self.phase.lock().unwrap() = RingPhase::Idle;
        true
    }
}

// ---------------------------------------------------------------------------------------
// Engine probe (panic seam)
// ---------------------------------------------------------------------------------------

/// Counts engine ticks and panics while `panics_left > 0`.
#[derive(Default)]
pub struct EngineProbe {
    pub calls: AtomicU32,
    pub panics_left: AtomicU32,
    pub panics: AtomicU32,
    /// Part 2, test 8(h') (opt-in, default `0` so every earlier test is unchanged): the next
    /// call sleeps this long in REAL time through `tokio::task::block_in_place` (a
    /// multi-thread runtime only), holding the engine inside its tick.
    pub sleep_next_ms: AtomicU64,
    /// Calls that slept.
    pub sleeps: AtomicU32,
    /// A sleep is in progress.
    pub sleeping: AtomicBool,
}

impl EngineProbe {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn hook(self: &Arc<Self>) -> Arc<dyn Fn() + Send + Sync> {
        let probe = Arc::clone(self);
        Arc::new(move || {
            probe.calls.fetch_add(1, Ordering::SeqCst);
            let sleep_ms = probe.sleep_next_ms.swap(0, Ordering::SeqCst);
            if sleep_ms > 0 {
                probe.sleeps.fetch_add(1, Ordering::SeqCst);
                probe.sleeping.store(true, Ordering::SeqCst);
                tokio::task::block_in_place(|| {
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                });
                probe.sleeping.store(false, Ordering::SeqCst);
            }
            let left = probe.panics_left.load(Ordering::SeqCst);
            if left > 0 {
                probe.panics_left.store(left - 1, Ordering::SeqCst);
                probe.panics.fetch_add(1, Ordering::SeqCst);
                panic!("injected intruder engine panic");
            }
        })
    }

    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn panics(&self) -> u32 {
        self.panics.load(Ordering::SeqCst)
    }

    pub fn arm_panics(&self, n: u32) {
        self.panics_left.store(n, Ordering::SeqCst);
    }

    /// The next call sleeps `ms` in real time (multi-thread runtime only).
    pub fn arm_sleep(&self, ms: u64) {
        self.sleep_next_ms.store(ms, Ordering::SeqCst);
    }

    pub fn sleeps(&self) -> u32 {
        self.sleeps.load(Ordering::SeqCst)
    }

    pub fn is_sleeping(&self) -> bool {
        self.sleeping.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------------------
// Part 2: the alarm light double (spec §2.3, §2.6 tests 6 to 12)
// ---------------------------------------------------------------------------------------

/// One call of the light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightCall {
    /// `show(started_unix_ms)`.
    Show(u64),
    /// `clear()`.
    Clear,
}

/// One recorded call: the call, the server clock (ms) at that moment, and the engine probe's
/// call count then (`0` without a probe).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightRecord {
    pub call: LightCall,
    pub clock_ms: u64,
    pub ticks: u32,
}

/// A recording light, wired through `ServerState::with_intruder_light_hook`.
#[derive(Default)]
pub struct LightRecorder {
    pub records: Mutex<Vec<LightRecord>>,
    pub probe: Mutex<Option<Arc<EngineProbe>>>,
    /// Part 2b (Revision 8): every heartbeat `(since_unix_ms, now_unix_ms)`, kept apart from
    /// `records`, so `calls()`, `shows()` and `clears()` never see a refresh.
    pub refreshes: Mutex<Vec<(u64, u64)>>,
}

impl LightRecorder {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Records the probe's call count with every call (test 6: "before the first tick").
    pub fn watch_probe(&self, probe: &Arc<EngineProbe>) {
        *self.probe.lock().unwrap() = Some(Arc::clone(probe));
    }

    /// The hook: `Some(started)` is a `show`, `None` a `clear`.
    pub fn hook(self: &Arc<Self>, clock: Arc<TestClock>) -> Arc<dyn Fn(Option<u64>) + Send + Sync> {
        let recorder = Arc::clone(self);
        Arc::new(move |call: Option<u64>| {
            let ticks = recorder
                .probe
                .lock()
                .unwrap()
                .as_ref()
                .map_or(0, |p| p.calls());
            let call = match call {
                Some(started) => LightCall::Show(started),
                None => LightCall::Clear,
            };
            recorder.records.lock().unwrap().push(LightRecord {
                call,
                clock_ms: clock.now_ms(),
                ticks,
            });
        })
    }

    /// The heartbeat hook (`ServerState::with_intruder_light_refresh_hook`).
    pub fn refresh_hook(self: &Arc<Self>) -> Arc<dyn Fn(u64, u64) + Send + Sync> {
        let recorder = Arc::clone(self);
        Arc::new(move |since: u64, now_ms: u64| {
            recorder.refreshes.lock().unwrap().push((since, now_ms));
        })
    }

    /// The recorded heartbeats `(since_unix_ms, now_unix_ms)`, in order.
    pub fn refreshes(&self) -> Vec<(u64, u64)> {
        self.refreshes.lock().unwrap().clone()
    }

    pub fn records(&self) -> Vec<LightRecord> {
        self.records.lock().unwrap().clone()
    }

    pub fn calls(&self) -> Vec<LightCall> {
        self.records().into_iter().map(|r| r.call).collect()
    }

    pub fn shows(&self) -> usize {
        self.calls()
            .into_iter()
            .filter(|c| matches!(c, LightCall::Show(_)))
            .count()
    }

    pub fn clears(&self) -> usize {
        self.calls()
            .into_iter()
            .filter(|c| *c == LightCall::Clear)
            .count()
    }

    /// The calls after the first `show` (empty without one).
    pub fn after_first_show(&self) -> Vec<LightCall> {
        let calls = self.calls();
        match calls.iter().position(|c| matches!(c, LightCall::Show(_))) {
            Some(i) => calls[i + 1..].to_vec(),
            None => Vec::new(),
        }
    }
}

/// How the alarm light is wired.
pub enum LightMode {
    /// No light (every 1b/1c test).
    Off,
    /// The recording double.
    Recorder(Arc<LightRecorder>),
    /// The production `FileLight` in this subdirectory of the temp dir (created 0700).
    Dir(&'static str),
}

// ---------------------------------------------------------------------------------------
// Rig
// ---------------------------------------------------------------------------------------

pub enum RingMode {
    /// The [`AlarmControl`] double.
    Double,
    /// The real `RingSupervisor` over the mock sink and a manual clock (test 27 only).
    Real,
    /// `ring = true` but no `RingRuntime` wired (F-g, F9).
    Absent,
}

pub struct IntruderSpec<'a> {
    /// `config.intruder.enabled`.
    pub enabled: bool,
    pub threshold: u64,
    pub ring: RingMode,
    pub push: Option<&'a FakeTransport>,
    /// `None`: one existing locker file in the temp dir.
    pub programs: Option<Vec<String>>,
    /// The state file before the start (`None`: absent).
    pub armed: Option<bool>,
    pub probe: Option<Arc<EngineProbe>>,
    pub journal: ScriptedJournal,
    /// Part 1c: `allow_funnel = true` (Funnel sessions; default off).
    pub allow_funnel: bool,
    /// Part 1c: `allow_unlock = true` (unlock challenges and the shared lockout; default off).
    pub allow_unlock: bool,
    /// Part 1c: the failed-password alerts wired (default on). Off, the server has no intruder
    /// runtime although `config.intruder.enabled` (the `503 unavailable` path).
    pub password_alerts: bool,
    /// Part 1c: the state file lives in this subdirectory of the temp dir (created 0700), so a
    /// test can make that directory unsafe or read-only (`None`: the temp dir itself).
    pub state_dir: Option<&'static str>,
    /// Part 2: the alarm light (default off).
    pub light: LightMode,
    /// GitHub #839: the raw content of the threshold file written (mode 0600) next to the
    /// state file before the start (`None`: absent).
    pub threshold_file: Option<String>,
    /// GitHub #839: no `rp_id` in the configuration (the `passkeys_not_configured` gate); the
    /// tailnet caller then has no web session (default off).
    pub no_rp_id: bool,
    /// GitHub #908: the lost-mode sink applied with `ServerState::with_lost_mode` (`None`: not
    /// wired).
    pub lost_mode: Option<Arc<dyn soos_remote::lost_mode::LostModeSink>>,
    /// GitHub #908: the remote unlock permit source applied with
    /// `ServerState::with_unlock_permit` (`None`: not wired).
    pub unlock_permit: Option<Arc<dyn soos_remote::unlock_permit::UnlockPermitSource>>,
}

impl Default for IntruderSpec<'_> {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 3,
            ring: RingMode::Double,
            push: None,
            programs: None,
            armed: Some(true),
            probe: None,
            journal: ScriptedJournal::new(),
            allow_funnel: false,
            allow_unlock: false,
            password_alerts: true,
            state_dir: None,
            light: LightMode::Off,
            threshold_file: None,
            no_rp_id: false,
            lost_mode: None,
            unlock_permit: None,
        }
    }
}

pub struct RealRing {
    pub clock: Arc<ManualClock>,
    pub mock: MockHandle,
    pub sup: Arc<RingSupervisor>,
    pub restore_dir: TempDir,
    pub phases: Recorder,
}

pub struct IntruderRig {
    pub h: Harness,
    pub journal: ScriptedJournal,
    pub double: Option<Arc<AlarmControl>>,
    pub control: Option<Arc<dyn RingControl>>,
    pub real: Option<RealRing>,
    pub state_path: PathBuf,
    pub kill_switch: PathBuf,
    /// Canonical path of the trusted locker.
    pub locker: String,
    pub probe: Option<Arc<EngineProbe>>,
    /// Part 2: the runtime directory of `LightMode::Dir`.
    pub light_dir: Option<PathBuf>,
}

/// Writes the state file as `soos-gui` does: JSON, mode 0600, through a rename.
pub fn write_state_file(path: &std::path::Path, armed: bool, by: &str) {
    let tmp = path.with_extension("tmp-test");
    std::fs::write(
        &tmp,
        format!(r#"{{"v":1,"armed":{armed},"changed_unix_ms":1700000000000,"by":"{by}"}}"#),
    )
    .unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

pub async fn start_intruder(spec: IntruderSpec<'_>) -> IntruderRig {
    let frozen = FrozenClock::hold();
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("remote.sock");
    let store_path = dir.path().join(CREDENTIALS_FILE_NAME);
    let owner = Authenticator::owner();
    write_store(&store_path, &[StoredPasskey::of(&owner)]);
    let locker_path = dir.path().join("quickshell-wrapped");
    std::fs::write(&locker_path, b"#!/bin/false\n").unwrap();
    let locker = std::fs::canonicalize(&locker_path)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let state_path = match spec.state_dir {
        Some(name) => {
            let sub = dir.path().join(name);
            std::fs::create_dir(&sub).unwrap();
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o700)).unwrap();
            sub.join(STATE_FILE)
        }
        None => dir.path().join(STATE_FILE),
    };
    if let Some(armed) = spec.armed {
        write_state_file(&state_path, armed, "pc");
    }
    if let Some(content) = &spec.threshold_file {
        write_raw_threshold_file(&state_path.parent().unwrap().join(THRESHOLD_FILE), content);
    }
    let kill_switch = dir.path().join("disabled");

    let mut text = format!("allowed_logins = [\"{LOGIN}\"]\nrp_id = \"{HOST}\"\n");
    if spec.password_alerts {
        text.push_str("password_alerts = true\n");
    }
    text.push_str("ring = true\n");
    if spec.allow_funnel {
        text.push_str("allow_funnel = true\n");
    }
    if spec.allow_unlock {
        text.push_str("allow_unlock = true\n");
    }
    if spec.push.is_some() {
        text.push_str("push_notifications = true\npush_previews = \"detailed\"\n");
    }
    let mut config = parse_config(&text, Some(dir.path())).expect("intruder harness config");
    config.socket_path = path.clone();
    config.poll_interval_ms = DEFAULT_POLL_INTERVAL_MS;
    config.auth.credentials_path = Some(store_path.clone());
    if spec.no_rp_id {
        // `ring = true` needs `rp_id` at parse time (RingRequiresRpId), so the rig parses the
        // usual text and then clears the passkey relying party: the server runs with no
        // `rp_id` configured.
        config.auth.rp_id = None;
    }
    config.intruder = IntruderConfig {
        enabled: spec.enabled,
        threshold: Threshold::new(spec.threshold).unwrap_or_default(),
    };

    let programs = spec
        .programs
        .clone()
        .unwrap_or_else(|| vec![locker.clone()]);
    let settings = AlertSettings {
        owner_login: Some(OwnerLogin::parse(OWNER).unwrap()),
        lock_screen_programs: programs,
        ack_path: None,
    };

    let source = MockSource::unlocked();
    let clock = TestClock::new();
    let clock_fn = Arc::clone(&clock);
    let mut state = ServerState::new(config, UID, source.clone())
        .with_unix_clock(Arc::new(move || clock_fn.now_ms()))
        .with_credentials_path(store_path.clone())
        .with_file_owner_uid(own_uid())
        .with_kill_switch_path(kill_switch.clone());
    if spec.password_alerts {
        state = state.with_password_alerts(settings, Arc::new(spec.journal.clone()));
    }
    state = state.with_intruder_state_path(state_path.clone());
    if let Some(sink) = spec.lost_mode.clone() {
        state = state.with_lost_mode(sink);
    }
    if let Some(permit) = spec.unlock_permit.clone() {
        state = state.with_unlock_permit(permit);
    }
    if let Some(probe) = &spec.probe {
        state = state.with_intruder_engine_probe(probe.hook());
    }
    let light_dir = match &spec.light {
        LightMode::Off => None,
        LightMode::Recorder(recorder) => {
            state = state
                .with_intruder_light_hook(recorder.hook(Arc::clone(&clock)))
                .with_intruder_light_refresh_hook(recorder.refresh_hook());
            None
        }
        LightMode::Dir(name) => {
            let sub = dir.path().join(name);
            std::fs::create_dir(&sub).unwrap();
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o700)).unwrap();
            state = state.with_intruder_light_dir(sub.clone());
            Some(sub)
        }
    };
    if let Some(transport) = spec.push {
        transport.bind_store(&dir.path().join(PUSH_STORE_FILE_NAME));
        state = state.with_push(
            PushSettings {
                store_path: dir.path().join(PUSH_STORE_FILE_NAME),
                subject: ORIGIN.to_string(),
                previews: PushPreviews::Detailed,
                rp_id: HOST.to_string(),
            },
            transport.transport(),
        );
    }
    let (double, control, real) = match spec.ring {
        RingMode::Double => {
            let double = AlarmControl::new();
            let control: Arc<dyn RingControl> = double.clone();
            (Some(double), Some(control), None)
        }
        RingMode::Real => {
            let (sink, mock) = MockSink::new(internal(), vec![internal()], original());
            let restore_dir = tempfile::tempdir().unwrap();
            std::fs::set_permissions(restore_dir.path(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
            let restore = RestoreFile::in_dir(restore_dir.path().to_path_buf(), own_uid());
            let manual = ManualClock::new();
            let phases = Recorder::default();
            let sup = Arc::new(RingSupervisor::spawn_with_clock(
                sink,
                Box::new(phases.clone()),
                restore,
                manual.clone(),
            ));
            let control: Arc<dyn RingControl> = sup.clone();
            (
                None,
                Some(control),
                Some(RealRing {
                    clock: manual,
                    mock,
                    sup,
                    restore_dir,
                    phases,
                }),
            )
        }
        RingMode::Absent => (None, None, None),
    };
    if let Some(control) = &control {
        state = state.with_ring(RingSettings::default(), Arc::clone(control));
    }

    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::new(state), async move {
        let _ = rx.await;
    }));
    settle().await;
    let h = Harness {
        dir: dir.path().to_path_buf(),
        _dir: dir,
        path,
        store_path,
        owner,
        source,
        clock,
        shutdown: Some(tx),
        server: Some(server),
        _frozen: frozen,
        secrets: Mutex::new(Vec::new()),
        tailnet_cookie: Mutex::new(None),
    };
    // Setup (GitHub #751): with `rp_id` configured the state-changing tailnet routes need a
    // web session, so the tailnet caller of this suite signs in once, as the web app does.
    if spec.no_rp_id {
        assert!(!h.try_sign_in_tailnet().await, "no session without rp_id");
    } else {
        h.sign_in_tailnet().await;
    }
    IntruderRig {
        h,
        journal: spec.journal,
        double,
        control,
        real,
        state_path,
        kill_switch,
        locker,
        probe: spec.probe,
        light_dir,
    }
}

/// Many scheduler rounds without moving the clock.
pub async fn pump() {
    for _ in 0..POLL_ROUNDS {
        yield_now().await;
    }
}

impl IntruderRig {
    pub fn now_us(&self) -> u64 {
        self.h.clock.now_ms() * 1000
    }

    pub fn double(&self) -> &Arc<AlarmControl> {
        self.double.as_ref().expect("ring double")
    }

    /// Moves virtual time by `n` ms in 250 ms steps (the manual ring clock too).
    pub async fn advance(&self, n: u64) {
        let mut done = 0;
        while done < n {
            let step = 250.min(n - done);
            if let Some(real) = &self.real {
                real.clock.advance(Duration::from_millis(step));
            }
            self.h.advance_ms(step).await;
            pump().await;
            done += step;
        }
    }

    /// `n` engine ticks.
    pub async fn ticks(&self, n: u64) {
        self.advance(n * INTRUDER_TICK_MS).await;
    }

    /// Waits until the journal follower runs, then past the first idle tick (alerts
    /// `active`), and lets the engine read the state file.
    pub async fn ready(&self) {
        let mut waited = 0;
        while !self.journal.has_follower() {
            assert!(waited < 10_000, "the journal follower never started");
            self.advance(50).await;
            waited += 50;
        }
        self.advance(JOURNAL_IDLE_TICK_MS + 2 * INTRUDER_TICK_MS)
            .await;
    }

    /// [`IntruderRig::ready`], then the session is locked and the engine ticks once.
    pub async fn ready_locked(&self) {
        self.ready().await;
        self.h.source.set_locked();
        self.ticks(1).await;
    }

    /// Pushes the three journal lines of one wrong password on the owner's lock screen
    /// (spec fact F-c), stamped now.
    pub fn push_typo(&self) {
        let t = self.now_us();
        self.journal.push(&pam_unix_line(
            "hyprlock",
            OWNER_UID,
            Some(&self.locker),
            OWNER,
            t,
        ));
        self.journal
            .push(&chkpwd_line(0, OWNER, t + 300).without("_COMM"));
        self.journal.push(&chkpwd_line(OWNER_UID, OWNER, t + 600));
    }

    /// Lets the correlator emit every pending attempt (past the pairing window and an idle
    /// tick) and the engine consume it.
    pub async fn flush_attempts(&self) {
        self.advance(PAIR_WINDOW_US / 1000 + JOURNAL_IDLE_TICK_MS + 500)
            .await;
    }

    /// `n` lock-screen typos one second apart, then [`IntruderRig::flush_attempts`].
    pub async fn typos(&self, n: usize) {
        for i in 0..n {
            if i > 0 {
                self.advance(1_000).await;
            }
            self.push_typo();
            pump().await;
        }
        self.flush_attempts().await;
    }

    /// Real-time wait (the ring start runs on a blocking thread) until `cond`; `false` after
    /// [`REAL_WAIT`].
    pub async fn wait_real(&self, mut cond: impl FnMut() -> bool) -> bool {
        let start = std::time::Instant::now();
        loop {
            if cond() {
                return true;
            }
            if start.elapsed() >= REAL_WAIT {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
            pump().await;
        }
    }

    /// Waits until the double recorded `n` starts.
    pub async fn wait_starts(&self, n: usize) -> bool {
        let double = Arc::clone(self.double());
        self.wait_real(move || double.start_count() >= n).await
    }

    /// Gives blocking work a short real-time chance to happen (for "nothing happens" checks).
    pub async fn quiet(&self) {
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(2));
            pump().await;
        }
    }

    pub fn set_armed_file(&self, armed: bool) {
        write_state_file(&self.state_path, armed, "pc");
    }

    pub fn engage_kill_switch(&self) {
        std::fs::write(&self.kill_switch, b"").unwrap();
    }

    pub fn release_kill_switch(&self) {
        let _ = std::fs::remove_file(&self.kill_switch);
    }

    /// `GET /api/intruder-alarm` (200, JSON, the fixed key set).
    pub async fn status(&self) -> Value {
        let r = self.h.get_via(&Via::Tailnet, INTRUDER_PATH).await;
        assert_eq!(r.status, 200, "GET {INTRUDER_PATH}: {}", r.result_or_body());
        r.assert_mandatory_headers();
        r.assert_json_body();
        let v = r.json();
        let mut keys: Vec<String> = v.as_object().expect("object").keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, STATUS_KEYS, "status key set: {v}");
        v
    }

    /// Whether `serve` is still running.
    pub fn serving(&self) -> bool {
        self.h.server.as_ref().is_some_and(|s| !s.is_finished())
    }
}

// ---------------------------------------------------------------------------------------
// Part 1c: the phone routes (spec §1c.4). Literal paths and actions on purpose: the route
// table test asserts the production constants against the same literals.
// ---------------------------------------------------------------------------------------

/// `POST /api/intruder-alarm/arm` (no passkey).
pub const ARM_PATH: &str = "/api/intruder-alarm/arm";
/// `POST /api/auth/intruder-alarm/disarm/options`.
pub const DISARM_OPTIONS_PATH: &str = "/api/auth/intruder-alarm/disarm/options";
/// `POST /api/intruder-alarm/disarm` (body: `{"assertion": …}`).
pub const DISARM_PATH: &str = "/api/intruder-alarm/disarm";
pub const ARM_ACTION: &str = "intruder-arm";
pub const DISARM_OPTIONS_ACTION: &str = "intruder-disarm-options";
pub const DISARM_ACTION: &str = "intruder-disarm";

/// The strict disarm body around an assertion body (`Harness::valid_assertion`).
pub fn disarm_body(assertion: &str) -> String {
    let assertion: Value = serde_json::from_str(assertion).unwrap();
    serde_json::json!({ "assertion": assertion }).to_string()
}

impl IntruderRig {
    /// The arm route with its action header and no Origin (Origin is optional).
    pub async fn arm(&self, via: &Via) -> HttpResponse {
        self.h
            .send(
                via,
                "POST",
                ARM_PATH,
                &[("X-Soos-Action", ARM_ACTION)],
                None,
            )
            .await
    }

    /// The disarm options ceremony (action header and the app origin).
    pub async fn disarm_options(&self, via: &Via) -> HttpResponse {
        self.h
            .ceremony(via, DISARM_OPTIONS_PATH, DISARM_OPTIONS_ACTION, None)
            .await
    }

    /// The disarm route with its action header, the app origin and `body`.
    pub async fn disarm(&self, via: &Via, body: Option<&str>) -> HttpResponse {
        self.h.ceremony(via, DISARM_PATH, DISARM_ACTION, body).await
    }

    /// Disarm options, then a valid UV assertion of the owner wrapped in the disarm body
    /// (nothing is sent to the disarm route).
    pub async fn disarm_body_now(&self, via: &Via) -> String {
        let options = self.disarm_options(via).await;
        let challenge = self.h.challenge_of(&options);
        disarm_body(&self.h.valid_assertion(&self.h.owner.clone(), &challenge))
    }

    /// Disarm options, a valid owner assertion, the disarm route.
    pub async fn disarm_now(&self, via: &Via) -> HttpResponse {
        let options = self.disarm_options(via).await;
        if options.status != 200 {
            return options;
        }
        let challenge = self.h.challenge_of(&options);
        let body = disarm_body(&self.h.valid_assertion(&self.h.owner.clone(), &challenge));
        self.disarm(via, Some(&body)).await
    }

    /// A disarm whose declared body is never sent (with `extra` headers): the answer must come
    /// before any body byte.
    pub async fn held_disarm(&self, via: &Via, extra: &[(&str, &str)]) -> HttpResponse {
        let mut held = self
            .h
            .hold(via, "POST", DISARM_PATH, extra, Some(300))
            .await;
        held.response_now()
            .await
            .expect("answered without reading the body")
    }

    /// The directory of the state file.
    pub fn state_dir(&self) -> PathBuf {
        self.state_path.parent().unwrap().to_path_buf()
    }

    /// Sets the mode of the state file's directory.
    pub fn chmod_state_dir(&self, mode: u32) {
        std::fs::set_permissions(self.state_dir(), std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

// ---------------------------------------------------------------------------------------
// GitHub #839: the phone-set threshold (architect spec
// `AI/architect_spec_intruder_threshold_phone.md` §4). Literal paths, actions and file name on
// purpose: the route table test asserts the production constants against the same literals.
// ---------------------------------------------------------------------------------------

/// The threshold file name of the spec.
pub const THRESHOLD_FILE: &str = "remote-intruder-threshold.json";
/// `POST /api/auth/intruder-alarm/threshold/options`.
pub const THRESHOLD_OPTIONS_PATH: &str = "/api/auth/intruder-alarm/threshold/options";
/// `POST /api/intruder-alarm/threshold` (body: `{"threshold": N, "assertion": …}`).
pub const THRESHOLD_PATH: &str = "/api/intruder-alarm/threshold";
pub const THRESHOLD_OPTIONS_ACTION: &str = "intruder-threshold-options";
pub const THRESHOLD_ACTION: &str = "intruder-threshold";

/// Writes `content` at `path` with mode 0600 through a rename (as a hand edit would).
pub fn write_raw_threshold_file(path: &std::path::Path, content: &str) {
    let tmp = path.with_extension("tmp-test");
    std::fs::write(&tmp, content).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

/// A valid threshold document of `threshold` written by the phone.
pub fn threshold_document(threshold: u64) -> String {
    format!(r#"{{"v":1,"threshold":{threshold},"changed_unix_ms":1765700000000,"by":"phone"}}"#)
}

/// The strict threshold body: `{"threshold": threshold, "assertion": <assertion body>}`.
pub fn threshold_body(threshold: Value, assertion: &str) -> String {
    let assertion: Value = serde_json::from_str(assertion).unwrap();
    serde_json::json!({ "threshold": threshold, "assertion": assertion }).to_string()
}

impl IntruderRig {
    /// The threshold file next to the state file.
    pub fn threshold_path(&self) -> PathBuf {
        self.state_dir().join(THRESHOLD_FILE)
    }

    /// Writes a valid threshold file of `threshold` (0600, rename).
    pub fn write_threshold_file(&self, threshold: u64) {
        write_raw_threshold_file(&self.threshold_path(), &threshold_document(threshold));
    }

    /// The threshold options ceremony (action header and the app origin).
    pub async fn threshold_options(&self, via: &Via) -> HttpResponse {
        self.h
            .ceremony(via, THRESHOLD_OPTIONS_PATH, THRESHOLD_OPTIONS_ACTION, None)
            .await
    }

    /// The threshold route with its action header, the app origin and `body`.
    pub async fn post_threshold(&self, via: &Via, body: Option<&str>) -> HttpResponse {
        self.h
            .ceremony(via, THRESHOLD_PATH, THRESHOLD_ACTION, body)
            .await
    }

    /// Threshold options, then a valid UV assertion of the owner (nothing is sent to the
    /// threshold route).
    pub async fn threshold_assertion(&self, via: &Via) -> String {
        let options = self.threshold_options(via).await;
        let challenge = self.h.challenge_of(&options);
        self.h.valid_assertion(&self.h.owner.clone(), &challenge)
    }

    /// Threshold options, a valid owner assertion, the threshold route with `threshold`.
    pub async fn set_threshold_now(&self, via: &Via, threshold: u64) -> HttpResponse {
        let options = self.threshold_options(via).await;
        if options.status != 200 {
            return options;
        }
        let challenge = self.h.challenge_of(&options);
        let assertion = self.h.valid_assertion(&self.h.owner.clone(), &challenge);
        let body = threshold_body(Value::from(threshold), &assertion);
        self.post_threshold(via, Some(&body)).await
    }

    /// A threshold request whose declared body is never sent (with `extra` headers): the
    /// answer must come before any body byte.
    pub async fn held_threshold(&self, via: &Via, extra: &[(&str, &str)]) -> HttpResponse {
        let mut held = self
            .h
            .hold(via, "POST", THRESHOLD_PATH, extra, Some(300))
            .await;
        held.response_now()
            .await
            .expect("answered without reading the body")
    }
}
