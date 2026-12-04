//! PipeWire adapter (`wpctl`, `pw-cat`, `pw-dump`; spec section 9.2). Red stub: every parser
//! refuses its input and the sink reports an unavailable server.

use crate::sink::Playback;
use crate::sink::{AudioError, AudioSink, Level, SinkClass, SinkId, SinkInfo, SinkSnapshot};
use crate::tone::Tone;
use crate::tools::ToolRunner;

/// Classification of one sink (spec 3.7 rule 3): `device.bus` and `device.profile.name` first,
/// then the node name; never the ports.
#[must_use]
pub fn classify(_bus: Option<&str>, _profile: Option<&str>, _name: &str) -> SinkClass {
    SinkClass::Unknown
}

/// `wpctl inspect <id|@DEFAULT_AUDIO_SINK@>` -> node id and `node.name`; refuses anything that
/// is not `media.class = "Audio/Sink"`.
pub fn parse_inspect(_text: &str) -> Result<(u32, SinkId), AudioError> {
    Err(AudioError::BadOutput)
}

/// `wpctl get-volume <id>` -> level and mute.
pub fn parse_get_volume(_text: &str) -> Result<(Level, bool), AudioError> {
    Err(AudioError::BadOutput)
}

/// `pw-dump` JSON -> classified `Audio/Sink` nodes (at most `MAX_SINKS`), hostile names dropped.
pub fn parse_pw_dump(_bytes: &[u8]) -> Result<Vec<SinkInfo>, AudioError> {
    Err(AudioError::BadOutput)
}

#[must_use]
pub fn inspect_args(_target: &str) -> Vec<String> {
    Vec::new()
}

#[must_use]
pub fn get_volume_args(_node_id: u32) -> Vec<String> {
    Vec::new()
}

#[must_use]
pub fn set_mute_args(_node_id: u32, _muted: bool) -> Vec<String> {
    Vec::new()
}

/// `wpctl set-volume <id> <milli/1000 as %.2f>`.
#[must_use]
pub fn set_volume_args(_node_id: u32, _milli: u32) -> Vec<String> {
    Vec::new()
}

/// `pw-cat --playback --raw ... --target <node.name> -`.
#[must_use]
pub fn playback_args(_target: &SinkId) -> Vec<String> {
    Vec::new()
}

pub struct PipewireSink {
    _runner: Box<dyn ToolRunner>,
}

impl PipewireSink {
    #[must_use]
    pub fn with_runner(runner: Box<dyn ToolRunner>) -> Self {
        Self { _runner: runner }
    }
}

impl AudioSink for PipewireSink {
    fn default_sink(&mut self) -> Result<SinkInfo, AudioError> {
        Err(AudioError::NotFound)
    }
    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        Err(AudioError::NotFound)
    }
    fn snapshot(&mut self, _sink: &SinkInfo) -> Result<SinkSnapshot, AudioError> {
        Err(AudioError::NotFound)
    }
    fn force_level(&mut self, _sink: &SinkInfo, _volume_percent: u8) -> Result<(), AudioError> {
        Err(AudioError::NotFound)
    }
    fn read_level(&mut self, _sink: &SinkInfo) -> Result<(Level, bool), AudioError> {
        Err(AudioError::NotFound)
    }
    fn resolve(&mut self, _sink_name: &SinkId) -> Result<SinkInfo, AudioError> {
        Err(AudioError::NotFound)
    }
    fn restore(&mut self, _snapshot: &SinkSnapshot) -> Result<(), AudioError> {
        Err(AudioError::NotFound)
    }
    fn start_playback(
        &mut self,
        _sink: &SinkInfo,
        _tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        Err(AudioError::NotFound)
    }
}
