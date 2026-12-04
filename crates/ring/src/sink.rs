//! Sink abstraction and value types (spec section 3.4).

use crate::restore_file::Backend;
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
    /// Byte-wise validation: 1 to 128 bytes of `[A-Za-z0-9._:-]`, no leading `-`.
    pub fn new(text: &str) -> Result<Self, AudioError> {
        let bytes = text.as_bytes();
        let charset_ok = bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
        if bytes.is_empty()
            || bytes.len() > MAX_SINK_ID_LEN
            || bytes.first() == Some(&b'-')
            || !charset_ok
        {
            return Err(AudioError::BadOutput);
        }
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
    /// The audio family this sink drives; recorded in the restore file.
    fn backend(&self) -> Backend {
        Backend::PipeWire
    }

    /// Hint from a persisted record about which family to use for `resolve` (a sink that
    /// selects its family lazily honours it; the others ignore it).
    fn prefer_backend(&mut self, _backend: Backend) {}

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
