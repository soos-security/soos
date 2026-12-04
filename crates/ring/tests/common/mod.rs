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
    pw_sink(92, "alsa_output.usb-Dock-00.analog-stereo", SinkClass::External)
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
