//! Find-my-PC ring fixtures of the remote contract tests (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` sections 6 to 8).
//!
//! - [`start_ring`]: the `harness.rs` service with the ring wired through
//!   `ServerState::with_ring`, driven by a REAL `RingSupervisor` over the scripted `MockSink`
//!   and a `ManualClock` (cross-clock tests advance tokio time and the manual clock together
//!   through [`RingRig::advance`]).
//! - [`ScriptedControl`]: a `RingControl` double that answers scripted results and records
//!   every call, for the tests that only care about the route layer.
//!
//! The configuration is built through `parse_config` so no struct literal of `RemoteConfig`
//! lives here. Nothing opens an audio server, a socket outside the temp dir or a device.
//!
//! Include with `#[path = "common/passkey.rs"] mod passkey;`,
//! `#[path = "common/harness.rs"] mod harness;`, `#[path = "common/push.rs"] mod push;`
//! then `#[path = "common/ring.rs"] mod ring;`.

#![allow(
    dead_code,
    unused_imports,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::oneshot;

use soos_remote::config::{parse_config, PushPreviews};
use soos_remote::push::PushSettings;
use soos_remote::ring::RingSettings;
use soos_remote::server::{serve, ServerState};
use soos_remote::{CREDENTIALS_FILE_NAME, DEFAULT_POLL_INTERVAL_MS, PUSH_STORE_FILE_NAME};
use soos_ring::mock::{pw_sink, MockHandle, MockSink, Op};
use soos_ring::{
    EndReason, Level, ManualClock, NoopObserver, RestoreFile, RingControl, RingError, RingObserver,
    RingOutput, RingPhase, RingRequest, RingStarted, RingSupervisor, SinkClass, SinkInfo,
};

use super::harness::*;
use super::passkey::*;
use super::push::FakeTransport;

pub const RING_PATH: &str = "/api/ring";
pub const RING_OPTIONS_PATH: &str = "/api/auth/ring/options";
pub const RING_START_PATH: &str = "/api/ring/start";
pub const RING_STOP_PATH: &str = "/api/ring/stop";

pub const INTERNAL_NAME: &str = "alsa_output.pci-0000_80_1f.3.analog-stereo";
pub const BLUETOOTH_NAME: &str = "bluez_output.AA_BB_CC_DD_EE_FF.1";

/// Level and mute every mock sink starts with: the state the ring must give back.
pub fn original() -> (Level, bool) {
    (Level::Uniform { milli: 420 }, true)
}

pub fn internal() -> SinkInfo {
    pw_sink(89, INTERNAL_NAME, SinkClass::InternalAnalog)
}

pub fn bluetooth() -> SinkInfo {
    pw_sink(91, BLUETOOTH_NAME, SinkClass::External)
}

#[derive(Clone, Default)]
pub struct Recorder(pub Arc<Mutex<Vec<RingPhase>>>);

impl RingObserver for Recorder {
    fn phase_changed(&mut self, phase: RingPhase) {
        self.0.lock().unwrap().push(phase);
    }
}

/// A `RingControl` double: scripted answers, recorded calls.
pub struct ScriptedControl {
    pub start_result: Mutex<Result<RingStarted, RingError>>,
    pub starts: Mutex<Vec<RingRequest>>,
    pub stops: Mutex<Vec<EndReason>>,
    pub phase: Mutex<RingPhase>,
    pub since_end: Mutex<Option<Duration>>,
    pub output: Mutex<Result<Option<RingOutput>, RingError>>,
    pub shutdowns: Mutex<Vec<Duration>>,
    /// When set, a start ends at once: the phase stays idle and the end is recorded now.
    pub end_instantly: std::sync::atomic::AtomicBool,
}

impl ScriptedControl {
    pub fn ok() -> Arc<Self> {
        Arc::new(Self {
            start_result: Mutex::new(Ok(RingStarted {
                output: RingOutput::DefaultOutput,
                volume_percent: 100,
                duration: Duration::from_secs(30),
            })),
            starts: Mutex::new(Vec::new()),
            stops: Mutex::new(Vec::new()),
            phase: Mutex::new(RingPhase::Idle),
            since_end: Mutex::new(None),
            output: Mutex::new(Ok(Some(RingOutput::DefaultOutput))),
            shutdowns: Mutex::new(Vec::new()),
            end_instantly: std::sync::atomic::AtomicBool::new(false),
        })
    }

    pub fn failing(error: RingError) -> Arc<Self> {
        let c = Self::ok();
        *c.start_result.lock().unwrap() = Err(error);
        c
    }

    pub fn start_count(&self) -> usize {
        self.starts.lock().unwrap().len()
    }
}

impl RingControl for ScriptedControl {
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError> {
        self.starts.lock().unwrap().push(request);
        let result = self.start_result.lock().unwrap().clone();
        if let Ok(started) = &result {
            if self.end_instantly.load(std::sync::atomic::Ordering::SeqCst) {
                *self.since_end.lock().unwrap() = Some(Duration::ZERO);
            } else {
                *self.phase.lock().unwrap() = RingPhase::Ringing {
                    remaining: started.duration,
                };
            }
        }
        result
    }

    fn stop(&self, reason: EndReason) {
        self.stops.lock().unwrap().push(reason);
    }

    fn phase(&self) -> RingPhase {
        *self.phase.lock().unwrap()
    }

    fn since_last_end(&self) -> Option<Duration> {
        *self.since_end.lock().unwrap()
    }

    fn current_output(&self) -> Result<Option<RingOutput>, RingError> {
        self.output.lock().unwrap().clone()
    }

    fn shutdown(&self, deadline: Duration) -> bool {
        self.shutdowns.lock().unwrap().push(deadline);
        true
    }
}

/// What a test wants from the ring rig.
pub struct RingSpec<'a> {
    /// `ring = true` in the configuration and the ring wired (`false`: the ring is off).
    pub ring: bool,
    /// Replaces the real supervisor with a scripted control.
    pub control: Option<Arc<dyn RingControl>>,
    /// Web Push wired to this transport (`push_notifications = true`).
    pub push: Option<&'a FakeTransport>,
    /// The default sink and every sink of the mock.
    pub default: SinkInfo,
    pub sinks: Vec<SinkInfo>,
    pub watch_interval: Option<Duration>,
}

impl Default for RingSpec<'_> {
    fn default() -> Self {
        Self {
            ring: true,
            control: None,
            push: None,
            default: internal(),
            sinks: vec![internal()],
            watch_interval: None,
        }
    }
}

pub struct RingRig {
    pub h: Harness,
    pub clock: Arc<ManualClock>,
    pub mock: MockHandle,
    pub sup: Option<Arc<RingSupervisor>>,
    pub control: Arc<dyn RingControl>,
    pub restore: RestoreFile,
    pub restore_dir: TempDir,
    pub phases: Recorder,
}

impl RingRig {
    /// Moves tokio virtual time and the supervisor's manual clock by `n` ms together.
    pub async fn advance(&self, n: u64) {
        self.clock.advance(Duration::from_millis(n));
        self.h.advance_ms(n).await;
    }

    /// `advance` in `step` ms steps (periodic timers fire at every step).
    pub async fn step(&self, step: u64, total: u64) {
        let mut done = 0;
        while done < total {
            let n = step.min(total - done);
            self.advance(n).await;
            done += n;
        }
    }

    /// Real-time poll (the supervisor is a thread) until `cond`; 10 s ceiling.
    pub async fn wait_for(&self, what: &str, mut cond: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !cond() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out waiting for: {what}"
            );
            std::thread::sleep(Duration::from_millis(2));
            settle().await;
        }
    }

    pub async fn wait_idle(&self) {
        self.wait_for("ring idle", || self.control.phase() == RingPhase::Idle)
            .await;
    }

    pub fn level(&self) -> (Level, bool) {
        self.mock.level_of(INTERNAL_NAME).unwrap()
    }

    pub fn restored(&self) -> bool {
        self.level() == original()
    }

    pub fn ending(&self, reason: EndReason) -> bool {
        self.phases
            .0
            .lock()
            .unwrap()
            .contains(&RingPhase::Stopping(reason))
    }
}

/// Starts `serve` like `Harness::start_with(options)` plus the ring.
pub async fn start_ring(options: Options) -> RingRig {
    start_ring_with(options, RingSpec::default()).await
}

pub async fn start_ring_with(options: Options, spec: RingSpec<'_>) -> RingRig {
    let frozen = FrozenClock::hold();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote.sock");
    let store_path = dir.path().join(CREDENTIALS_FILE_NAME);
    let owner = Authenticator::owner();
    match &options.store {
        StoreSetup::Absent => {}
        StoreSetup::Owner => write_store(&store_path, &[StoredPasskey::of(&owner)]),
        StoreSetup::Passkeys(passkeys) => write_store(&store_path, passkeys),
    }
    let mut text = format!("allowed_logins = [\"{LOGIN}\"]\n");
    if options.allow_unlock {
        text.push_str("allow_unlock = true\n");
    }
    if let Some(rp) = &options.rp_id {
        text.push_str(&format!("rp_id = \"{rp}\"\n"));
    }
    if options.allow_funnel {
        text.push_str("allow_funnel = true\n");
    }
    if !options.allowed_hosts.is_empty() {
        let hosts: Vec<String> = options
            .allowed_hosts
            .iter()
            .map(|h| format!("\"{h}\""))
            .collect();
        text.push_str(&format!("allowed_hosts = [{}]\n", hosts.join(", ")));
    }
    if spec.push.is_some() {
        text.push_str(
            "password_alerts = true\npush_notifications = true\npush_previews = \"detailed\"\n",
        );
    }
    if spec.ring {
        text.push_str("ring = true\n");
    }
    let mut config = parse_config(&text, Some(dir.path())).expect("ring harness configuration");
    config.socket_path = path.clone();
    config.poll_interval_ms = options.poll_interval_ms.unwrap_or(DEFAULT_POLL_INTERVAL_MS);
    config.auth.credentials_path = Some(store_path.clone());

    let source = MockSource::unlocked();
    let clock = TestClock::new();
    let clock_fn = Arc::clone(&clock);

    let (sink, mock) = MockSink::new(spec.default.clone(), spec.sinks.clone(), original());
    // 0700 whatever the umask, like a real `$XDG_RUNTIME_DIR`.
    let restore_dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(
        restore_dir.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    let uid = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(restore_dir.path()).unwrap());
    let restore = RestoreFile::in_dir(restore_dir.path().to_path_buf(), uid);
    let manual = ManualClock::new();
    let phases = Recorder::default();
    let (sup, control): (Option<Arc<RingSupervisor>>, Arc<dyn RingControl>) = match spec.control {
        Some(control) => (None, control),
        None => {
            let sup = Arc::new(RingSupervisor::spawn_with_clock(
                sink,
                Box::new(phases.clone()),
                restore.clone(),
                manual.clone(),
            ));
            let control: Arc<dyn RingControl> = sup.clone();
            (Some(sup), control)
        }
    };

    let mut state = ServerState::new(config, UID, source.clone())
        .with_unix_clock(Arc::new(move || clock_fn.now_ms()))
        .with_credentials_path(store_path.clone())
        .with_file_owner_uid(own_uid());
    if let Some(random) = options.random.clone() {
        state = state.with_random(random);
    }
    if let Some(seq) = options.seq_start {
        state = state.with_seq_start(seq);
    }
    if let Some(gates) = options.gates {
        state = state.with_gates(gates);
    }
    if let Some(flag) = options.kill_switch.clone() {
        state = state.with_kill_switch_path(flag);
    }
    // GitHub #908: the lost-mode sink and the unlock permit of the options, when given.
    if let Some(sink) = options.lost_mode.clone() {
        state = state.with_lost_mode(sink);
    }
    if let Some(permit) = options.unlock_permit.clone() {
        state = state.with_unlock_permit(permit);
    }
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
    let mut settings = RingSettings::default();
    if let Some(interval) = spec.watch_interval {
        settings.watch_interval = interval;
    }
    state = state.with_ring(settings, Arc::clone(&control));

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
    h.sign_in_tailnet().await;
    RingRig {
        h,
        clock: manual,
        mock,
        sup,
        control,
        restore,
        restore_dir,
        phases,
    }
}

// ---------------------------------------------------------------------------------------
// Ring routes
// ---------------------------------------------------------------------------------------

/// `GET /api/ring` through `via` (JSON).
pub async fn ring_state(h: &Harness, via: &Via) -> Value {
    let r = h.get_via(via, RING_PATH).await;
    assert_eq!(r.status, 200, "GET /api/ring: {}", r.result_or_body());
    r.assert_mandatory_headers();
    r.assert_json_body();
    r.json()
}

/// `POST /api/auth/ring/options` with `X-Soos-Action: ring-options` and the app origin.
pub async fn ring_options(h: &Harness, via: &Via) -> HttpResponse {
    h.ceremony(via, RING_OPTIONS_PATH, "ring-options", None)
        .await
}

/// `POST /api/ring/start` with `X-Soos-Action: ring-start` and the app origin.
pub async fn ring_start(h: &Harness, via: &Via, body: Option<&str>) -> HttpResponse {
    h.ceremony(via, RING_START_PATH, "ring-start", body).await
}

/// `POST /api/ring/stop` with `X-Soos-Action: ring-stop` (no Origin, no body).
pub async fn ring_stop(h: &Harness, via: &Via) -> HttpResponse {
    h.send(
        via,
        "POST",
        RING_STOP_PATH,
        &[("X-Soos-Action", "ring-stop")],
        None,
    )
    .await
}

/// The JSON body of a start: `volume_percent` and `duration_s` when given, and `assertion`
/// (the object of an assertion body such as `Harness::valid_assertion` returns).
pub fn ring_body(assertion: &str, volume: Option<Value>, duration: Option<Value>) -> String {
    let mut obj = serde_json::Map::new();
    if let Some(v) = volume {
        obj.insert("volume_percent".into(), v);
    }
    if let Some(d) = duration {
        obj.insert("duration_s".into(), d);
    }
    obj.insert("assertion".into(), serde_json::from_str(assertion).unwrap());
    Value::Object(obj).to_string()
}

/// Ring options, a valid UV assertion of `auth`, start with `volume` and `duration`.
pub async fn ring_start_with(
    h: &Harness,
    via: &Via,
    auth: &Authenticator,
    volume: Option<u64>,
    duration: Option<u64>,
) -> HttpResponse {
    let options = ring_options(h, via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let assertion = h.valid_assertion(auth, &challenge);
    let body = ring_body(
        &assertion,
        volume.map(Value::from),
        duration.map(Value::from),
    );
    ring_start(h, via, Some(&body)).await
}

/// The owner's start through the tailnet with the default request.
pub async fn ring_default(h: &Harness) -> HttpResponse {
    let owner = h.owner.clone();
    ring_start_with(h, &Via::Tailnet, &owner, None, None).await
}

/// A start whose declared body is never sent: the answer must come before any body byte.
pub async fn held_ring_start(h: &Harness, via: &Via, declared: usize) -> HttpResponse {
    let mut held = h
        .hold(
            via,
            "POST",
            RING_START_PATH,
            &[("X-Soos-Action", "ring-start"), ("Origin", ORIGIN)],
            Some(declared),
        )
        .await;
    held.response_now()
        .await
        .expect("answered without reading the body")
}

pub fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

pub fn json_keys(v: &Value) -> Vec<String> {
    let mut keys: Vec<String> = v.as_object().expect("object").keys().cloned().collect();
    keys.sort();
    keys
}

pub fn capture_logs() -> (LogCapture, tracing::subscriber::DefaultGuard) {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .with_writer(capture.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (capture, guard)
}

pub fn count_lines(text: &str, needle: &str) -> usize {
    text.lines().filter(|l| l.contains(needle)).count()
}
