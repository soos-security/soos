//! Sink abstraction and value types (spec section 3.4). Red stub for the validated id.

use crate::tone::Tone;

pub const MAX_SINKS: usize = 32;
pub const MAX_CHANNELS: usize = 32;
pub const MAX_LEVEL_MILLI: u32 = 4000;
pub const MAX_SINK_ID_LEN: usize = 128;

/// What the phone is told (two values, no device name).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RingOutput {
    InternalSpeaker,
    DefaultOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
    #[error("tool not found")]
    NotFound,
    #[error("spawn failed")]
    Spawn,
    #[error("tool timed out")]
    Timeout,
    #[error("tool exited with {0}")]
    Exit(i32),
    #[error("unparsable tool output")]
    BadOutput,
    #[error("tool output too large")]
    TooLarge,
    #[error("sink gone")]
    Gone,
}

/// A validated sink name: `[A-Za-z0-9._:-]{1,128}`, never starting with `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SinkId(String);

impl SinkId {
    /// Red stub: accepts everything.
    pub fn new(text: &str) -> Result<Self, AudioError> {
        Ok(Self(text.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinkHandle {
    PipeWire { node_id: u32, node_name: SinkId },
    Pulse { name: SinkId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkClass {
    InternalAnalog,
    External,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkInfo {
    pub id: SinkId,
    pub handle: SinkHandle,
    pub class: SinkClass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Level {
    /// `milli`: 1000 = 100 % of nominal.
    Uniform { milli: u32 },
    /// Raw per-channel values (Pulse), at most [`MAX_CHANNELS`].
    PerChannel(Vec<u32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkSnapshot {
    pub sink: SinkInfo,
    pub level: Level,
    pub muted: bool,
}

pub trait AudioSink: Send + 'static {
    fn default_sink(&mut self) -> Result<SinkInfo, AudioError>;
    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError>;
    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError>;
    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError>;
    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError>;
    fn resolve(&mut self, sink_name: &SinkId) -> Result<SinkInfo, AudioError>;
    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError>;
    fn start_playback(
        &mut self,
        sink: &SinkInfo,
        tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError>;
}

pub trait Playback: Send {
    fn is_alive(&mut self) -> bool;
    fn stop(&mut self);
}
