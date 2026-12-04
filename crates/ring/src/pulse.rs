//! PulseAudio adapter (`pactl`, `pacat`; spec section 9.3). Unverified against a live server
//! in the development environment (risk R2): the parsers are covered by recorded outputs.

use std::collections::HashSet;

use crate::pipewire::classify;
use crate::restore_file::Backend;
use crate::sink::{
    AudioError, AudioSink, Level, Playback, SinkClass, SinkHandle, SinkId, SinkInfo, SinkSnapshot,
    MAX_CHANNELS, MAX_SINKS,
};
use crate::tone::Tone;
use crate::tools::{Tool, ToolRunner, MAX_ENUM_OUTPUT_BYTES, MAX_TOOL_LINE_BYTES};

/// Largest raw per-channel volume accepted (four times the nominal 65 536).
const MAX_RAW_VOLUME: u32 = 262_144;
/// Nominal raw volume of Pulse (100 %).
const RAW_NOMINAL: u32 = 65_536;

struct Block {
    name: Option<String>,
    bus: Option<String>,
    profile: Option<String>,
}

fn property_value(line: &str, key: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(key)?.trim_start();
    let value = rest.strip_prefix('=')?.trim();
    Some(value.trim_matches('"').to_string())
}

/// `pactl list sinks` text -> classified sinks (at most `MAX_SINKS`, hostile names dropped).
/// A name that appears twice is ambiguous and both entries are dropped.
pub fn parse_list_sinks(bytes: &[u8]) -> Result<Vec<SinkInfo>, AudioError> {
    if bytes.len() > MAX_ENUM_OUTPUT_BYTES {
        return Err(AudioError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| AudioError::BadOutput)?;
    let mut blocks: Vec<Block> = Vec::new();
    for line in text.lines() {
        if line.len() > MAX_TOOL_LINE_BYTES {
            continue;
        }
        if line.starts_with("Sink #") {
            blocks.push(Block {
                name: None,
                bus: None,
                profile: None,
            });
            continue;
        }
        let Some(block) = blocks.last_mut() else {
            continue;
        };
        if let Some(rest) = line.trim().strip_prefix("Name:") {
            block.name.get_or_insert_with(|| rest.trim().to_string());
        } else if let Some(v) = property_value(line, "device.bus") {
            block.bus.get_or_insert(v);
        } else if let Some(v) = property_value(line, "device.profile.name") {
            block.profile.get_or_insert(v);
        }
    }
    let mut named: Vec<(SinkId, SinkClass)> = Vec::new();
    for block in blocks.into_iter().take(MAX_SINKS) {
        let Some(Ok(name)) = block.name.as_deref().map(SinkId::new) else {
            continue;
        };
        let class = classify(block.bus.as_deref(), block.profile.as_deref(), name.as_str());
        named.push((name, class));
    }
    let mut seen = HashSet::new();
    let mut duplicated = HashSet::new();
    for (name, _) in &named {
        if !seen.insert(name.as_str().to_string()) {
            duplicated.insert(name.as_str().to_string());
        }
    }
    Ok(named
        .into_iter()
        .filter(|(name, _)| !duplicated.contains(name.as_str()))
        .map(|(name, class)| SinkInfo {
            id: name.clone(),
            handle: SinkHandle::Pulse { name },
            class,
        })
        .collect())
}

/// `pactl get-sink-volume <sink>` -> raw per-channel values (at most `MAX_CHANNELS`).
pub fn parse_sink_volume(text: &str) -> Result<Level, AudioError> {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("Volume:"))
        .ok_or(AudioError::BadOutput)?;
    if line.len() > MAX_TOOL_LINE_BYTES {
        return Err(AudioError::BadOutput);
    }
    let rest = line
        .trim_start()
        .strip_prefix("Volume:")
        .ok_or(AudioError::BadOutput)?;
    let mut values = Vec::new();
    for channel in rest.split(',') {
        let (_, after) = channel.split_once(':').ok_or(AudioError::BadOutput)?;
        let raw = after
            .split('/')
            .next()
            .ok_or(AudioError::BadOutput)?
            .trim();
        let raw: u32 = raw.parse().map_err(|_| AudioError::BadOutput)?;
        if raw > MAX_RAW_VOLUME {
            return Err(AudioError::BadOutput);
        }
        values.push(raw);
    }
    if values.is_empty() || values.len() > MAX_CHANNELS {
        return Err(AudioError::BadOutput);
    }
    Ok(Level::PerChannel(values))
}

/// `pactl get-sink-mute <sink>` -> `Mute: yes|no`.
pub fn parse_sink_mute(text: &str) -> Result<bool, AudioError> {
    match text.trim().strip_prefix("Mute:").map(str::trim) {
        Some("yes") => Ok(true),
        Some("no") => Ok(false),
        _ => Err(AudioError::BadOutput),
    }
}

/// `pactl get-default-sink` -> one validated line.
pub fn parse_default_sink(text: &str) -> Result<SinkId, AudioError> {
    let mut lines = text.lines();
    let first = lines.next().ok_or(AudioError::BadOutput)?;
    if lines.any(|l| !l.trim().is_empty()) {
        return Err(AudioError::BadOutput);
    }
    SinkId::new(first.trim())
}

#[must_use]
pub fn set_sink_mute_args(sink: &SinkId, muted: bool) -> Vec<String> {
    vec![
        "set-sink-mute".to_string(),
        sink.as_str().to_string(),
        if muted { "1" } else { "0" }.to_string(),
    ]
}

/// `pactl set-sink-volume <sink> <percent>%` (force).
#[must_use]
pub fn force_volume_args(sink: &SinkId, percent: u8) -> Vec<String> {
    vec![
        "set-sink-volume".to_string(),
        sink.as_str().to_string(),
        format!("{percent}%"),
    ]
}

/// `pactl set-sink-volume <sink> <v1> <v2> ...` (restore, raw per channel).
#[must_use]
pub fn restore_volume_args(sink: &SinkId, raw: &[u32]) -> Vec<String> {
    let mut args = vec!["set-sink-volume".to_string(), sink.as_str().to_string()];
    args.extend(raw.iter().map(u32::to_string));
    args
}

/// `pacat --playback --raw --rate=48000 ... --device=<sink> ...`.
#[must_use]
pub fn playback_args(sink: &SinkId) -> Vec<String> {
    vec![
        "--playback".to_string(),
        "--raw".to_string(),
        "--rate=48000".to_string(),
        "--channels=1".to_string(),
        "--format=s16le".to_string(),
        format!("--device={}", sink.as_str()),
        "--volume=65536".to_string(),
        "--latency-msec=100".to_string(),
    ]
}

pub struct PulseSink {
    runner: Box<dyn ToolRunner>,
}

impl PulseSink {
    #[must_use]
    pub fn with_runner(runner: Box<dyn ToolRunner>) -> Self {
        Self { runner }
    }

    fn query(&mut self, args: &[String]) -> Result<String, AudioError> {
        let bytes = self.runner.run(Tool::Pactl, args)?;
        String::from_utf8(bytes).map_err(|_| AudioError::BadOutput)
    }

    fn name_of(sink: &SinkInfo) -> Result<&SinkId, AudioError> {
        match &sink.handle {
            SinkHandle::Pulse { name } => Ok(name),
            SinkHandle::PipeWire { .. } => Err(AudioError::Gone),
        }
    }

    fn enumerate(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        let bytes = self
            .runner
            .run(Tool::Pactl, &["list".to_string(), "sinks".to_string()])?;
        parse_list_sinks(&bytes)
    }

    fn read(&mut self, name: &SinkId) -> Result<(Level, bool), AudioError> {
        let volume = self.query(&["get-sink-volume".to_string(), name.as_str().to_string()])?;
        let mute = self.query(&["get-sink-mute".to_string(), name.as_str().to_string()])?;
        Ok((parse_sink_volume(&volume)?, parse_sink_mute(&mute)?))
    }

    fn set(&mut self, args: &[String]) -> Result<(), AudioError> {
        self.runner.run(Tool::Pactl, args).map(|_| ())
    }
}

/// Raw value of `milli` thousandths of nominal.
fn raw_from_milli(milli: u32) -> u32 {
    let scaled = u64::from(milli).saturating_mul(u64::from(RAW_NOMINAL)) / 1000;
    u32::try_from(scaled).unwrap_or(MAX_RAW_VOLUME)
}

impl AudioSink for PulseSink {
    fn backend(&self) -> Backend {
        Backend::Pulse
    }

    fn default_sink(&mut self) -> Result<SinkInfo, AudioError> {
        let text = self.query(&["get-default-sink".to_string()])?;
        let name = parse_default_sink(&text)?;
        let class = self
            .enumerate()
            .ok()
            .and_then(|all| all.into_iter().find(|s| s.id == name))
            .map_or(SinkClass::Unknown, |s| s.class);
        Ok(SinkInfo {
            id: name.clone(),
            handle: SinkHandle::Pulse { name },
            class,
        })
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        self.enumerate()
    }

    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError> {
        let name = Self::name_of(sink)?.clone();
        let (level, muted) = self.read(&name)?;
        Ok(SinkSnapshot {
            sink: sink.clone(),
            level,
            muted,
        })
    }

    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError> {
        let name = Self::name_of(sink)?.clone();
        self.set(&set_sink_mute_args(&name, false))?;
        self.set(&force_volume_args(&name, volume_percent))
    }

    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError> {
        let name = Self::name_of(sink)?.clone();
        self.read(&name)
    }

    fn resolve(&mut self, sink_name: &SinkId) -> Result<SinkInfo, AudioError> {
        self.enumerate()?
            .into_iter()
            .find(|s| s.id == *sink_name)
            .ok_or(AudioError::Gone)
    }

    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError> {
        let name = Self::name_of(&snapshot.sink)?.clone();
        let raw: Vec<u32> = match &snapshot.level {
            Level::PerChannel(values) if !values.is_empty() => values.clone(),
            Level::PerChannel(_) => return Err(AudioError::BadOutput),
            Level::Uniform { milli } => vec![raw_from_milli(*milli)],
        };
        self.set(&restore_volume_args(&name, &raw))?;
        self.set(&set_sink_mute_args(&name, snapshot.muted))
    }

    fn start_playback(
        &mut self,
        sink: &SinkInfo,
        tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        let name = Self::name_of(sink)?.clone();
        if !self.enumerate()?.iter().any(|s| s.id == name) {
            return Err(AudioError::Gone);
        }
        self.runner
            .start_playback(Tool::Pacat, &playback_args(&name), tone)
    }
}
