//! The production sink: the PipeWire family when `wpctl` and `pw-cat` resolve, else the
//! PulseAudio family when `pactl` and `pacat` resolve, else `NotFound` (spec section 9.1). The
//! family is chosen again at every start (the tools are resolved fresh, never cached across a
//! failed start) and is never mixed within one ring.

use std::path::PathBuf;

use crate::pipewire::PipewireSink;
use crate::pulse::PulseSink;
use crate::restore_file::Backend;
use crate::sink::{AudioError, AudioSink, Level, Playback, SinkId, SinkInfo, SinkSnapshot};
use crate::tone::Tone;
use crate::tools::{resolve, SystemRunner, Tool};

pub struct SystemSink {
    pipewire: PipewireSink,
    pulse: PulseSink,
    active: Option<Backend>,
    preferred: Option<Backend>,
}

impl SystemSink {
    /// `runtime_dir` is the validated absolute `$XDG_RUNTIME_DIR` handed to every tool.
    #[must_use]
    pub fn new(runtime_dir: PathBuf) -> Self {
        Self {
            pipewire: PipewireSink::with_runner(Box::new(SystemRunner::new(runtime_dir.clone()))),
            pulse: PulseSink::with_runner(Box::new(SystemRunner::new(runtime_dir))),
            active: None,
            preferred: None,
        }
    }

    fn available(backend: Backend) -> bool {
        match backend {
            Backend::PipeWire => resolve(Tool::Wpctl).is_ok() && resolve(Tool::PwCat).is_ok(),
            Backend::Pulse => resolve(Tool::Pactl).is_ok() && resolve(Tool::Pacat).is_ok(),
        }
    }

    /// Picks the family: the preferred one when it is usable, else PipeWire, else Pulse.
    fn select(&mut self) -> Result<Backend, AudioError> {
        let order = match self.preferred {
            Some(Backend::Pulse) => [Backend::Pulse, Backend::PipeWire],
            _ => [Backend::PipeWire, Backend::Pulse],
        };
        let chosen = order
            .into_iter()
            .find(|b| Self::available(*b))
            .ok_or(AudioError::NotFound)?;
        self.active = Some(chosen);
        Ok(chosen)
    }

    fn current(&mut self) -> Result<Backend, AudioError> {
        match self.active {
            Some(backend) => Ok(backend),
            None => self.select(),
        }
    }
}

impl AudioSink for SystemSink {
    fn backend(&self) -> Backend {
        self.active.unwrap_or(Backend::PipeWire)
    }

    fn prefer_backend(&mut self, backend: Backend) {
        self.preferred = Some(backend);
        self.active = None;
    }

    fn default_sink(&mut self) -> Result<SinkInfo, AudioError> {
        self.active = None;
        match self.select()? {
            Backend::PipeWire => self.pipewire.default_sink(),
            Backend::Pulse => self.pulse.default_sink(),
        }
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.list_sinks(),
            Backend::Pulse => self.pulse.list_sinks(),
        }
    }

    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.snapshot(sink),
            Backend::Pulse => self.pulse.snapshot(sink),
        }
    }

    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.force_level(sink, volume_percent),
            Backend::Pulse => self.pulse.force_level(sink, volume_percent),
        }
    }

    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.read_level(sink),
            Backend::Pulse => self.pulse.read_level(sink),
        }
    }

    fn resolve(&mut self, sink_name: &SinkId) -> Result<SinkInfo, AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.resolve(sink_name),
            Backend::Pulse => self.pulse.resolve(sink_name),
        }
    }

    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.restore(snapshot),
            Backend::Pulse => self.pulse.restore(snapshot),
        }
    }

    fn start_playback(
        &mut self,
        sink: &SinkInfo,
        tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        match self.current()? {
            Backend::PipeWire => self.pipewire.start_playback(sink, tone),
            Backend::Pulse => self.pulse.start_playback(sink, tone),
        }
    }
}
