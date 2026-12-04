#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use soos_ring::mock::pw_sink;
use soos_ring::tools::{Tool, ToolRunner};
use soos_ring::{AudioError, SinkClass, SinkInfo};

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixture_path(name)).unwrap()
}

pub fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture_path(name)).unwrap()
}

/// The sinks of the owner's host (spec section 2 item 9), PipeWire flavoured.
pub fn internal() -> SinkInfo {
    pw_sink(
        89,
        "alsa_output.pci-0000_80_1f.3.analog-stereo",
        SinkClass::InternalAnalog,
    )
}

pub fn hdmi() -> SinkInfo {
    pw_sink(
        90,
        "alsa_output.pci-0000_02_00.1.hdmi-stereo",
        SinkClass::External,
    )
}

pub fn bluetooth() -> SinkInfo {
    pw_sink(91, "bluez_output.AA_BB_CC_DD_EE_FF.1", SinkClass::External)
}

pub fn usb() -> SinkInfo {
    pw_sink(
        92,
        "alsa_output.usb-Dock-00.analog-stereo",
        SinkClass::External,
    )
}

pub fn virtual_sink() -> SinkInfo {
    pw_sink(93, "easyeffects_sink", SinkClass::Unknown)
}

pub type CallLog = Arc<Mutex<Vec<(Tool, Vec<String>)>>>;

type Responder = Box<dyn FnMut(Tool, &[String]) -> Result<Vec<u8>, AudioError> + Send>;

/// A `ToolRunner` that answers from a closure and records every invocation.
pub struct ScriptedRunner {
    pub calls: CallLog,
    responder: Responder,
}

impl ScriptedRunner {
    pub fn new(
        responder: impl FnMut(Tool, &[String]) -> Result<Vec<u8>, AudioError> + Send + 'static,
    ) -> (Self, CallLog) {
        let calls: CallLog = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                calls: Arc::clone(&calls),
                responder: Box::new(responder),
            },
            calls,
        )
    }
}

impl ToolRunner for ScriptedRunner {
    fn run(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError> {
        self.calls.lock().unwrap().push((tool, args.to_vec()));
        (self.responder)(tool, args)
    }
}

// ---------------------------------------------------------------------------------------------
// Supervisor rig: ManualClock + MockSink + a restore file in a private temp directory.
// ---------------------------------------------------------------------------------------------

use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};

use soos_ring::mock::{Call, MockHandle, MockSink};
use soos_ring::{
    Level, ManualClock, RestoreFile, RingControl, RingObserver, RingPhase, RingRequest,
    RingSupervisor,
};
use tempfile::TempDir;

pub const INTERNAL_NAME: &str = "alsa_output.pci-0000_80_1f.3.analog-stereo";
pub const BLUETOOTH_NAME: &str = "bluez_output.AA_BB_CC_DD_EE_FF.1";
/// Level and mute every mock sink starts with: the state the ring must give back.
pub fn original() -> (Level, bool) {
    (Level::Uniform { milli: 420 }, true)
}

pub fn req(volume: u64, duration_s: u64) -> RingRequest {
    RingRequest::new(volume, duration_s).unwrap()
}

#[derive(Clone, Default)]
pub struct Recorder(pub Arc<Mutex<Vec<RingPhase>>>);

impl RingObserver for Recorder {
    fn phase_changed(&mut self, phase: RingPhase) {
        self.0.lock().unwrap().push(phase);
    }
}

pub struct Rig {
    pub clock: Arc<ManualClock>,
    pub handle: MockHandle,
    pub sup: Arc<RingSupervisor>,
    pub dir: TempDir,
    pub restore: RestoreFile,
    pub phases: Recorder,
}

pub fn dir_uid(dir: &std::path::Path) -> u32 {
    std::fs::metadata(dir).unwrap().uid()
}

pub fn build(default: SinkInfo, all: Vec<SinkInfo>) -> Rig {
    let (sink, handle) = MockSink::new(default, all, original());
    let dir = private_tempdir();
    let restore = RestoreFile::in_dir(dir.path().to_path_buf(), dir_uid(dir.path()));
    let clock = ManualClock::new();
    let phases = Recorder::default();
    let sup = Arc::new(RingSupervisor::spawn_with_clock(
        sink,
        Box::new(phases.clone()),
        restore.clone(),
        clock.clone(),
    ));
    Rig {
        clock,
        handle,
        sup,
        dir,
        restore,
        phases,
    }
}

/// The owner's host: the internal card is the default.
pub fn rig() -> Rig {
    build(internal(), vec![internal()])
}

/// A Bluetooth default plus the internal card and the HDMI function.
pub fn rig_bluetooth() -> Rig {
    build(bluetooth(), vec![bluetooth(), internal(), hdmi()])
}

/// Polls `cond` in real time (2 ms steps, 10 s ceiling); the ceiling only turns a hang into a
/// failure, it is never the thing under test.
pub fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out waiting for: {what}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

impl Rig {
    pub fn wait_idle(&self) {
        wait_until("phase Idle", || self.sup.phase() == RingPhase::Idle);
    }

    /// Like `wait_idle`, advancing the virtual clock in retry-sized steps (a restore retry may
    /// wait on the clock).
    pub fn settle(&self) {
        let start = Instant::now();
        while self.sup.phase() != RingPhase::Idle {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "never settled to Idle"
            );
            self.clock.advance(Duration::from_millis(250));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn level(&self, name: &str) -> (Level, bool) {
        self.handle.level_of(name).unwrap()
    }

    pub fn calls(&self) -> Vec<Call> {
        self.handle.calls()
    }

    pub fn start_ok(&self, volume: u64, duration_s: u64) {
        let started = self.sup.start(req(volume, duration_s));
        assert!(started.is_ok(), "start must succeed, got {started:?}");
    }

    pub fn weak(&self) -> std::sync::Weak<RingSupervisor> {
        Arc::downgrade(&self.sup)
    }
}

/// A temp directory with mode 0700 whatever the umask, like a real `$XDG_RUNTIME_DIR`: the
/// restore file refuses a directory with group or other bits.
pub fn private_tempdir() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(
        dir.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    dir
}
