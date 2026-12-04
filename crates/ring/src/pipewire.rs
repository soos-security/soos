//! PipeWire adapter (`wpctl`, `pw-cat`, `pw-dump`; spec section 9.2).
//!
//! The adapter only reads and writes level and mute of the sink it is given; it never runs a
//! default-sink, port, profile or route command. Every write is preceded by a `wpctl inspect`
//! that re-checks the node name, so an id reused between resolution and write never receives
//! it.

use std::collections::HashSet;

use serde::Deserialize;

use crate::restore_file::Backend;
use crate::sink::{
    AudioError, AudioSink, Level, Playback, SinkClass, SinkHandle, SinkId, SinkInfo, SinkSnapshot,
    MAX_LEVEL_MILLI, MAX_SINKS,
};
use crate::tone::Tone;
use crate::tools::{Tool, ToolRunner, MAX_ENUM_OUTPUT_BYTES, MAX_TOOL_LINE_BYTES};

const DEFAULT_SINK_TARGET: &str = "@DEFAULT_AUDIO_SINK@";
const SINK_CLASS: &str = "Audio/Sink";
const NODE_TYPE: &str = "PipeWire:Interface:Node";

/// Classification of one sink (spec 3.7 rule 3): `device.bus` and `device.profile.name` first,
/// then the node name; never the ports.
#[must_use]
pub fn classify(bus: Option<&str>, profile: Option<&str>, name: &str) -> SinkClass {
    let lower_name = name.to_ascii_lowercase();
    let lower_profile = profile.map(str::to_ascii_lowercase);
    if matches!(bus, Some("bluetooth" | "usb")) {
        return SinkClass::External;
    }
    let digital = |text: &str| {
        ["hdmi", "displayport", "iec958"]
            .iter()
            .any(|word| text.contains(word))
    };
    if digital(&lower_name) || lower_profile.as_deref().is_some_and(digital) {
        return SinkClass::External;
    }
    let analog = match lower_profile.as_deref() {
        Some(p) => p.starts_with("analog-"),
        None => lower_name.contains("analog-"),
    };
    if bus == Some("pci") && analog {
        return SinkClass::InternalAnalog;
    }
    SinkClass::Unknown
}

/// `key = "value"` of one `wpctl inspect` property line (an optional `* ` marker is skipped).
fn property(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let line = line.strip_prefix("* ").unwrap_or(line);
    let (key, value) = line.split_once(" = ")?;
    let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some((key.trim(), value))
}

fn inspect_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(property)
        .find_map(|(k, v)| (k == key).then_some(v))
}

/// `wpctl inspect <id|@DEFAULT_AUDIO_SINK@>` -> node id and `node.name`; refuses anything that
/// is not `media.class = "Audio/Sink"`.
pub fn parse_inspect(text: &str) -> Result<(u32, SinkId), AudioError> {
    if text.lines().any(|l| l.len() > MAX_TOOL_LINE_BYTES) {
        return Err(AudioError::BadOutput);
    }
    let first = text.lines().next().ok_or(AudioError::BadOutput)?;
    let (id_text, rest) = first
        .strip_prefix("id ")
        .and_then(|r| r.split_once(','))
        .ok_or(AudioError::BadOutput)?;
    if rest.trim() != format!("type {NODE_TYPE}") {
        return Err(AudioError::BadOutput);
    }
    let id: u32 = id_text.trim().parse().map_err(|_| AudioError::BadOutput)?;
    if inspect_value(text, "media.class") != Some(SINK_CLASS) {
        return Err(AudioError::BadOutput);
    }
    let name = inspect_value(text, "node.name").ok_or(AudioError::BadOutput)?;
    Ok((id, SinkId::new(name)?))
}

/// `wpctl get-volume <id>` -> level and mute.
pub fn parse_get_volume(text: &str) -> Result<(Level, bool), AudioError> {
    let rest = text
        .trim()
        .strip_prefix("Volume: ")
        .ok_or(AudioError::BadOutput)?;
    let mut words = rest.split_whitespace();
    let number = words.next().ok_or(AudioError::BadOutput)?;
    let muted = match words.next() {
        None => false,
        Some("[MUTED]") => true,
        Some(_) => return Err(AudioError::BadOutput),
    };
    if words.next().is_some() || !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(AudioError::BadOutput);
    }
    let value: f64 = number.parse().map_err(|_| AudioError::BadOutput)?;
    let max = f64::from(MAX_LEVEL_MILLI) / 1000.0;
    if !value.is_finite() || !(0.0..=max).contains(&value) {
        return Err(AudioError::BadOutput);
    }
    Ok((
        Level::Uniform {
            milli: milli_from_unit(value),
        },
        muted,
    ))
}

/// `value` is already range-checked to `0.0..=4.0`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is range-checked to 0.0..=4.0 before the conversion"
)]
fn milli_from_unit(value: f64) -> u32 {
    (value * 1000.0).round() as u32
}

#[derive(Deserialize)]
struct DumpEntry {
    id: Option<u32>,
    #[serde(rename = "type")]
    kind: Option<String>,
    info: Option<DumpInfo>,
}

/// Non-node objects may carry any shape under `info`; only a well-formed one is read.
#[derive(Deserialize)]
#[serde(untagged)]
enum DumpInfo {
    Info { props: Option<DumpProps> },
    Other(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct DumpProps {
    #[serde(rename = "media.class")]
    media_class: Option<String>,
    #[serde(rename = "node.name")]
    node_name: Option<String>,
    #[serde(rename = "device.bus")]
    bus: Option<String>,
    #[serde(rename = "device.profile.name")]
    profile: Option<String>,
}

/// `pw-dump` JSON -> classified `Audio/Sink` nodes (at most `MAX_SINKS`), hostile names dropped.
/// A name or id that appears twice is ambiguous and both entries are dropped.
pub fn parse_pw_dump(bytes: &[u8]) -> Result<Vec<SinkInfo>, AudioError> {
    if bytes.len() > MAX_ENUM_OUTPUT_BYTES {
        return Err(AudioError::TooLarge);
    }
    let entries: Vec<DumpEntry> =
        serde_json::from_slice(bytes).map_err(|_| AudioError::BadOutput)?;
    let mut found: Vec<(u32, SinkId, SinkClass)> = Vec::new();
    for entry in entries {
        let (Some(id), Some(kind), Some(DumpInfo::Info { props: Some(props) })) =
            (entry.id, entry.kind, entry.info)
        else {
            continue;
        };
        if !kind.ends_with("Interface:Node") || props.media_class.as_deref() != Some(SINK_CLASS) {
            continue;
        }
        let Some(Ok(name)) = props.node_name.as_deref().map(SinkId::new) else {
            continue;
        };
        let class = classify(
            props.bus.as_deref(),
            props.profile.as_deref(),
            name.as_str(),
        );
        found.push((id, name, class));
    }
    let mut seen_names = HashSet::new();
    let mut dup_names = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut dup_ids = HashSet::new();
    for (id, name, _) in &found {
        if !seen_names.insert(name.as_str().to_string()) {
            dup_names.insert(name.as_str().to_string());
        }
        if !seen_ids.insert(*id) {
            dup_ids.insert(*id);
        }
    }
    Ok(found
        .into_iter()
        .filter(|(id, name, _)| !dup_names.contains(name.as_str()) && !dup_ids.contains(id))
        .take(MAX_SINKS)
        .map(|(id, name, class)| SinkInfo {
            id: name.clone(),
            handle: SinkHandle::PipeWire {
                node_id: id,
                node_name: name,
            },
            class,
        })
        .collect())
}

#[must_use]
pub fn inspect_args(target: &str) -> Vec<String> {
    vec!["inspect".to_string(), target.to_string()]
}

#[must_use]
pub fn get_volume_args(node_id: u32) -> Vec<String> {
    vec!["get-volume".to_string(), node_id.to_string()]
}

#[must_use]
pub fn set_mute_args(node_id: u32, muted: bool) -> Vec<String> {
    vec![
        "set-mute".to_string(),
        node_id.to_string(),
        if muted { "1" } else { "0" }.to_string(),
    ]
}

/// `wpctl set-volume <id> <milli/1000 as %.2f>`.
#[must_use]
pub fn set_volume_args(node_id: u32, milli: u32) -> Vec<String> {
    let centi = milli.saturating_add(5) / 10;
    vec![
        "set-volume".to_string(),
        node_id.to_string(),
        format!("{}.{:02}", centi / 100, centi % 100),
    ]
}

/// `pw-cat --playback --raw ... --target <node.name> -`.
#[must_use]
pub fn playback_args(target: &SinkId) -> Vec<String> {
    [
        "--playback",
        "--raw",
        "--rate",
        "48000",
        "--channels",
        "1",
        "--format",
        "s16",
        "--media-role",
        "Alarm",
        "--latency",
        "100ms",
        "--volume",
        "1.0",
        "--target",
        target.as_str(),
        "-",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

pub struct PipewireSink {
    runner: Box<dyn ToolRunner>,
}

impl PipewireSink {
    #[must_use]
    pub fn with_runner(runner: Box<dyn ToolRunner>) -> Self {
        Self { runner }
    }

    fn query(&mut self, tool: Tool, args: &[String]) -> Result<String, AudioError> {
        let bytes = self.runner.run(tool, args)?;
        String::from_utf8(bytes).map_err(|_| AudioError::BadOutput)
    }

    fn node_of(sink: &SinkInfo) -> Result<(u32, &SinkId), AudioError> {
        match &sink.handle {
            SinkHandle::PipeWire { node_id, node_name } => Ok((*node_id, node_name)),
            SinkHandle::Pulse { .. } => Err(AudioError::Gone),
        }
    }

    /// Re-runs `wpctl inspect <id>` and refuses unless the node still is the expected sink.
    fn verify(&mut self, sink: &SinkInfo) -> Result<u32, AudioError> {
        let (node_id, node_name) = Self::node_of(sink)?;
        let text = self.query(Tool::Wpctl, &inspect_args(&node_id.to_string()))?;
        let (seen_id, seen_name) = parse_inspect(&text)?;
        if seen_id != node_id || seen_name != *node_name {
            return Err(AudioError::Gone);
        }
        Ok(node_id)
    }

    fn enumerate(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        let bytes = self.runner.run(Tool::PwDump, &[])?;
        parse_pw_dump(&bytes)
    }

    fn set(&mut self, args: &[String]) -> Result<(), AudioError> {
        self.runner.run(Tool::Wpctl, args).map(|_| ())
    }
}

/// One uniform value for a restore: a per-channel level is flattened to its quietest channel.
fn flatten(level: &Level) -> Result<u32, AudioError> {
    match level {
        Level::Uniform { milli } => Ok(*milli),
        Level::PerChannel(values) => values.iter().copied().min().ok_or(AudioError::BadOutput),
    }
}

impl AudioSink for PipewireSink {
    fn backend(&self) -> Backend {
        Backend::PipeWire
    }

    fn default_sink(&mut self) -> Result<SinkInfo, AudioError> {
        let text = self.query(Tool::Wpctl, &inspect_args(DEFAULT_SINK_TARGET))?;
        let (node_id, name) = parse_inspect(&text)?;
        // The enumeration knows the bus and the profile; the inspect text is the fallback.
        let from_dump = self
            .enumerate()
            .ok()
            .and_then(|all| all.into_iter().find(|s| s.id == name))
            .map(|s| s.class);
        let class = from_dump.unwrap_or_else(|| {
            classify(
                inspect_value(&text, "device.bus"),
                inspect_value(&text, "device.profile.name"),
                name.as_str(),
            )
        });
        Ok(SinkInfo {
            id: name.clone(),
            handle: SinkHandle::PipeWire {
                node_id,
                node_name: name,
            },
            class,
        })
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError> {
        self.enumerate()
    }

    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError> {
        let (node_id, _) = Self::node_of(sink)?;
        let text = self.query(Tool::Wpctl, &get_volume_args(node_id))?;
        let (level, muted) = parse_get_volume(&text)?;
        Ok(SinkSnapshot {
            sink: sink.clone(),
            level,
            muted,
        })
    }

    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError> {
        let node_id = self.verify(sink)?;
        self.set(&set_mute_args(node_id, false))?;
        let milli = u32::from(volume_percent).saturating_mul(10);
        self.set(&set_volume_args(node_id, milli))
    }

    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError> {
        let (node_id, _) = Self::node_of(sink)?;
        let text = self.query(Tool::Wpctl, &get_volume_args(node_id))?;
        parse_get_volume(&text)
    }

    fn resolve(&mut self, sink_name: &SinkId) -> Result<SinkInfo, AudioError> {
        match self.enumerate() {
            Ok(all) => all
                .into_iter()
                .find(|s| s.id == *sink_name)
                .ok_or(AudioError::Gone),
            Err(_) => {
                // No enumerator: only the default sink, and only when its name matches.
                let text = self.query(Tool::Wpctl, &inspect_args(DEFAULT_SINK_TARGET))?;
                let (node_id, name) = parse_inspect(&text).map_err(|_| AudioError::Gone)?;
                if name != *sink_name {
                    return Err(AudioError::Gone);
                }
                Ok(SinkInfo {
                    id: name.clone(),
                    handle: SinkHandle::PipeWire {
                        node_id,
                        node_name: name.clone(),
                    },
                    class: classify(
                        inspect_value(&text, "device.bus"),
                        inspect_value(&text, "device.profile.name"),
                        name.as_str(),
                    ),
                })
            }
        }
    }

    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError> {
        let milli = flatten(&snapshot.level)?;
        let node_id = self.verify(&snapshot.sink)?;
        self.set(&set_volume_args(node_id, milli))?;
        self.set(&set_mute_args(node_id, snapshot.muted))
    }

    fn start_playback(
        &mut self,
        sink: &SinkInfo,
        tone: Tone,
    ) -> Result<Box<dyn Playback>, AudioError> {
        let (_, node_name) = Self::node_of(sink)?;
        // The player is routed by name and exits 0 for an unknown target: the chosen sink must
        // still be present immediately before it starts.
        match self.enumerate() {
            Ok(all) if all.iter().any(|s| s.id == *node_name) => {}
            Ok(_) => return Err(AudioError::Gone),
            Err(_) => {
                self.verify(sink)?;
            }
        }
        self.runner
            .start_playback(Tool::PwCat, &playback_args(node_name), tone)
    }
}
