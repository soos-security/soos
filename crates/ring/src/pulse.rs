//! PulseAudio adapter (`pactl`, `pacat`; spec section 9.3). Red stub: parsers refuse input.

use crate::sink::{AudioError, AudioSink, Level, Playback, SinkId, SinkInfo, SinkSnapshot};
use crate::tone::Tone;
use crate::tools::ToolRunner;

/// `pactl list sinks` text -> classified sinks (at most `MAX_SINKS`, hostile names dropped).
pub fn parse_list_sinks(_bytes: &[u8]) -> Result<Vec<SinkInfo>, AudioError> {
    Err(AudioError::BadOutput)
}

/// `pactl get-sink-volume <sink>` -> raw per-channel values (at most `MAX_CHANNELS`).
pub fn parse_sink_volume(_text: &str) -> Result<Level, AudioError> {
    Err(AudioError::BadOutput)
}

/// `pactl get-sink-mute <sink>` -> `Mute: yes|no`.
pub fn parse_sink_mute(_text: &str) -> Result<bool, AudioError> {
    Err(AudioError::BadOutput)
}

/// `pactl get-default-sink` -> one validated line.
pub fn parse_default_sink(_text: &str) -> Result<SinkId, AudioError> {
    Err(AudioError::BadOutput)
}

#[must_use]
pub fn set_sink_mute_args(_sink: &SinkId, _muted: bool) -> Vec<String> {
    Vec::new()
}

/// `pactl set-sink-volume <sink> <percent>%` (force).
#[must_use]
pub fn force_volume_args(_sink: &SinkId, _percent: u8) -> Vec<String> {
    Vec::new()
}

/// `pactl set-sink-volume <sink> <v1> <v2> ...` (restore, raw per channel).
#[must_use]
pub fn restore_volume_args(_sink: &SinkId, _raw: &[u32]) -> Vec<String> {
    Vec::new()
}

/// `pacat --playback --raw --rate=48000 ... --device=<sink> ...`.
#[must_use]
pub fn playback_args(_sink: &SinkId) -> Vec<String> {
    Vec::new()
}

pub struct PulseSink {
    _runner: Box<dyn ToolRunner>,
}

impl PulseSink {
    #[must_use]
    pub fn with_runner(runner: Box<dyn ToolRunner>) -> Self {
        Self { _runner: runner }
    }
}

impl AudioSink for PulseSink {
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
