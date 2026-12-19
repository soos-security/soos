//! The internal-speaker rule (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing",
//! item (2)): the helper emits only when the default output is the built-in speaker and the
//! default input the built-in microphone. Headphones, a headset, Bluetooth, USB, HDMI,
//! DisplayPort, S/PDIF, a monitor source or anything the rule cannot read means no emission and
//! the verdict `Unknown`.
//!
//! The route is read with four read-only `pactl` queries (PulseAudio, or PipeWire through
//! `pipewire-pulse`): `get-default-sink`, `get-default-source`, `list sinks`, `list sources`.
//! Nothing here changes a volume, a mute, a port, a profile or a default. The parsers are pure
//! and bounded; the answers are read in the C locale (the environment of every tool is cleared).

use crate::error::AudioError;
use crate::tools::{QueryRunner, Tool, MAX_LIST_OUTPUT_BYTES};

/// Longest accepted endpoint name, in bytes.
pub const MAX_ENDPOINT_NAME_LEN: usize = 128;
/// Most endpoint blocks read from one enumeration.
pub const MAX_ENDPOINTS: usize = 64;
/// Most ports read from one endpoint block.
pub const MAX_PORTS: usize = 32;
/// Longest line considered, in bytes; longer lines are skipped.
pub const MAX_LINE_BYTES: usize = 1_024;

/// Words that mark an output or input that is not the built-in speaker or microphone.
const EXTERNAL_WORDS: [&str; 10] = [
    "hdmi",
    "displayport",
    "iec958",
    "spdif",
    "bluez",
    "bluetooth",
    "usb",
    "headphone",
    "headset",
    "line",
];

/// A validated endpoint name: `[A-Za-z0-9._:-]{1,128}`, never starting with `-`, so it can be
/// passed as one argument of a tool and never reads as an option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointName(String);

impl EndpointName {
    /// Byte-wise validation.
    ///
    /// # Errors
    ///
    /// [`AudioError::BadOutput`] for an empty, too long, option-like or out-of-charset name.
    pub fn new(text: &str) -> Result<Self, AudioError> {
        let bytes = text.as_bytes();
        let charset_ok = bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
        if bytes.is_empty()
            || bytes.len() > MAX_ENDPOINT_NAME_LEN
            || bytes.first() == Some(&b'-')
            || !charset_ok
        {
            return Err(AudioError::BadOutput);
        }
        Ok(Self(text.to_string()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the rule reads of one sink or source block of `pactl list`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointInfo {
    /// `Name:`.
    pub name: String,
    /// `device.bus` property.
    pub bus: Option<String>,
    /// `device.form_factor` property.
    pub form_factor: Option<String>,
    /// `device.profile.name` property.
    pub profile: Option<String>,
    /// `device.class` property (`monitor` for the monitor of a sink).
    pub device_class: Option<String>,
    /// `Active Port:`.
    pub active_port: Option<String>,
    /// `type:` of the active port in the `Ports:` list.
    pub active_port_type: Option<String>,
    /// Description of the active port in the `Ports:` list.
    pub active_port_description: Option<String>,
    /// The active port is listed exactly once in the `Ports:` list.
    pub active_port_listed: bool,
    /// A key the rule reads (`Name:`, `Active Port:`, `device.bus`, `device.form_factor`,
    /// `device.profile.name`, `device.class`) appeared twice in the block, for example through a
    /// newline inside another value: the block is ambiguous and never internal.
    pub duplicated: bool,
}

/// Why the route allows no emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteRefusal {
    /// No default output or input, or its block is missing or ambiguous.
    NoDefault,
    /// The default output is positively external (Bluetooth, USB, HDMI, headphones...).
    SinkExternal,
    /// The default output could not be shown to be the built-in speaker.
    SinkUnknown,
    /// The default input is positively external or a monitor.
    SourceExternal,
    /// The default input could not be shown to be the built-in microphone.
    SourceUnknown,
    /// The route is still internal but names another output or input than the one the run
    /// started with (re-check before the ping run of a calibration).
    Changed,
    /// The route is internal but is not the output and input the stored baseline was
    /// calibrated on (GitHub #819 PR 4): no emission until it comes back or the owner
    /// calibrates again.
    NotCalibrated,
}

impl RouteRefusal {
    /// Stable class name.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::NoDefault => "no-default",
            Self::SinkExternal => "output-external",
            Self::SinkUnknown => "output-not-internal-speaker",
            Self::SourceExternal => "input-external",
            Self::SourceUnknown => "input-not-internal-microphone",
            Self::Changed => "route-changed",
            Self::NotCalibrated => "route-not-calibrated",
        }
    }
}

/// The built-in speaker and microphone the helper may use. Only [`classify_route`] builds one,
/// so a stream can only be started after the rule accepted the route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InternalRoute {
    sink: EndpointName,
    source: EndpointName,
}

impl InternalRoute {
    pub(crate) const fn new(sink: EndpointName, source: EndpointName) -> Self {
        Self { sink, source }
    }

    /// The built-in output.
    #[must_use]
    pub const fn sink(&self) -> &EndpointName {
        &self.sink
    }

    /// The built-in input.
    #[must_use]
    pub const fn source(&self) -> &EndpointName {
        &self.source
    }
}

/// The outcome of the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Emission allowed on this route.
    Internal(InternalRoute),
    /// No emission.
    Refused(RouteRefusal),
}

/// Side of an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// A sink (`Sink #` blocks).
    Output,
    /// A source (`Source #` blocks).
    Input,
}

/// Class of one endpoint under the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointClass {
    /// The built-in speaker (output) or microphone (input).
    Internal,
    /// Positively not built-in.
    External,
    /// Not shown to be built-in.
    Unknown,
}

fn lower(text: Option<&String>) -> String {
    text.map(|t| t.to_ascii_lowercase()).unwrap_or_default()
}

/// Classifies one endpoint (pure). An output is internal only when its card is on the PCI bus
/// or has the `internal` form factor, nothing names an external device, and its active port is
/// a speaker; an input only when the same holds and its active port is the internal (or
/// digital array) microphone. Everything else is external or unknown.
#[must_use]
pub fn classify(info: &EndpointInfo, direction: Direction) -> EndpointClass {
    let name = info.name.to_ascii_lowercase();
    let bus = lower(info.bus.as_ref());
    let form = lower(info.form_factor.as_ref());
    let profile = lower(info.profile.as_ref());
    let class = lower(info.device_class.as_ref());
    let port = lower(info.active_port.as_ref());
    let port_type = lower(info.active_port_type.as_ref());
    let port_description = lower(info.active_port_description.as_ref());
    if info.duplicated {
        return EndpointClass::Unknown;
    }
    if matches!(bus.as_str(), "bluetooth" | "usb")
        || class == "monitor"
        || name.ends_with(".monitor")
        || !matches!(form.as_str(), "" | "internal")
    {
        return EndpointClass::External;
    }
    let external_word = |text: &str| EXTERNAL_WORDS.iter().any(|word| text.contains(word));
    if external_word(&name)
        || external_word(&profile)
        || external_word(&port)
        || external_word(&port_type)
        || external_word(&port_description)
    {
        return EndpointClass::External;
    }
    let built_in_card = bus == "pci" || form == "internal";
    let port_ok = match direction {
        Direction::Output => {
            port_type == "speaker" || (port_type.is_empty() && port.contains("speaker"))
        }
        Direction::Input => {
            let typed_mic = port_type.is_empty() || port_type == "mic";
            typed_mic
                && (port.contains("internal-mic")
                    || port_description.contains("internal microphone")
                    || port_description.contains("digital microphone"))
        }
    };
    if built_in_card && port_ok && info.active_port_listed {
        EndpointClass::Internal
    } else {
        EndpointClass::Unknown
    }
}

/// `key = "value"` of one property line.
fn property_value(line: &str, key: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(key)?.trim_start();
    let value = rest.strip_prefix('=')?.trim();
    Some(value.trim_matches('"').to_string())
}

/// Stores the first value of a key and flags any repetition.
fn set_once(slot: &mut Option<String>, value: String, duplicated: &mut bool) {
    if slot.is_some() {
        *duplicated = true;
    } else {
        *slot = Some(value);
    }
}

/// One port of a `Ports:` list: name, description, type.
type Port = (String, String, Option<String>);

/// One `<name>: <description> (type: <Type>, ...)` line of a `Ports:` list.
fn port_line(line: &str) -> Option<Port> {
    let (name, rest) = line.trim().split_once(": ")?;
    if name.is_empty() || (name.contains(' ') && !name.starts_with('[')) {
        return None;
    }
    let (description, details) = match rest.split_once(" (") {
        Some((description, details)) => (description, Some(details)),
        None => (rest, None),
    };
    let port_type = details
        .and_then(|d| d.split_once("type: "))
        .and_then(|(_, after)| after.split([',', ')']).next())
        .map(|t| t.trim().to_string());
    Some((name.to_string(), description.trim().to_string(), port_type))
}

/// Parses `pactl list sinks` or `pactl list sources` and returns the block named `wanted`.
/// A name that appears twice is ambiguous: `None`.
///
/// # Errors
///
/// [`AudioError::TooLarge`] over the bound, [`AudioError::BadOutput`] for non-UTF-8 text.
pub fn find_endpoint(
    bytes: &[u8],
    direction: Direction,
    wanted: &EndpointName,
) -> Result<Option<EndpointInfo>, AudioError> {
    if bytes.len() > MAX_LIST_OUTPUT_BYTES {
        return Err(AudioError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| AudioError::BadOutput)?;
    let header = match direction {
        Direction::Output => "Sink #",
        Direction::Input => "Source #",
    };
    let mut blocks: Vec<EndpointInfo> = Vec::new();
    let mut ports: Vec<Port> = Vec::new();
    let mut in_ports = false;
    let mut finished: Vec<(EndpointInfo, Vec<Port>)> = Vec::new();
    for line in text.lines() {
        if line.len() > MAX_LINE_BYTES {
            continue;
        }
        if line.starts_with(header) {
            if let Some(block) = blocks.pop() {
                finished.push((block, std::mem::take(&mut ports)));
            }
            if finished.len() >= MAX_ENDPOINTS {
                break;
            }
            blocks.push(EndpointInfo::default());
            in_ports = false;
            continue;
        }
        let Some(block) = blocks.last_mut() else {
            continue;
        };
        let trimmed = line.trim();
        let depth = line.len().saturating_sub(line.trim_start().len());
        if depth <= 1 {
            in_ports = trimmed == "Ports:";
        }
        if in_ports && depth >= 2 {
            if ports.len() < MAX_PORTS {
                if let Some(port) = port_line(line) {
                    ports.push(port);
                }
            }
            continue;
        }
        let mut duplicated = block.duplicated;
        if let Some(rest) = trimmed.strip_prefix("Name:") {
            if block.name.is_empty() {
                block.name = rest.trim().to_string();
            } else {
                duplicated = true;
            }
        } else if let Some(rest) = trimmed.strip_prefix("Active Port:") {
            set_once(
                &mut block.active_port,
                rest.trim().to_string(),
                &mut duplicated,
            );
        } else if let Some(v) = property_value(line, "device.bus") {
            set_once(&mut block.bus, v, &mut duplicated);
        } else if let Some(v) = property_value(line, "device.form_factor") {
            set_once(&mut block.form_factor, v, &mut duplicated);
        } else if let Some(v) = property_value(line, "device.profile.name") {
            set_once(&mut block.profile, v, &mut duplicated);
        } else if let Some(v) = property_value(line, "device.class") {
            set_once(&mut block.device_class, v, &mut duplicated);
        }
        block.duplicated = duplicated;
    }
    if let Some(block) = blocks.pop() {
        if finished.len() < MAX_ENDPOINTS {
            finished.push((block, ports));
        }
    }
    let mut matching = finished
        .into_iter()
        .filter(|(block, _)| block.name == wanted.as_str());
    let (Some((mut block, block_ports)), None) = (matching.next(), matching.next()) else {
        return Ok(None);
    };
    if let Some(active) = block.active_port.clone() {
        let mut listed = block_ports
            .into_iter()
            .filter(|(name, _, _)| *name == active);
        match (listed.next(), listed.next()) {
            (Some((_, description, port_type)), None) => {
                block.active_port_description = Some(description);
                block.active_port_type = port_type;
                block.active_port_listed = true;
            }
            (Some(_), Some(_)) => block.duplicated = true,
            _ => {}
        }
    }
    Ok(Some(block))
}

/// `pactl get-default-sink` or `get-default-source`: exactly one validated name.
///
/// # Errors
///
/// [`AudioError::BadOutput`] for anything else.
pub fn parse_default_name(bytes: &[u8]) -> Result<EndpointName, AudioError> {
    let text = std::str::from_utf8(bytes).map_err(|_| AudioError::BadOutput)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next().ok_or(AudioError::BadOutput)?;
    if lines.next().is_some() {
        return Err(AudioError::BadOutput);
    }
    EndpointName::new(first.trim())
}

/// Applies the rule to the default output and input (pure).
#[must_use]
pub fn classify_route(
    sink: Option<(EndpointName, EndpointInfo)>,
    source: Option<(EndpointName, EndpointInfo)>,
) -> Route {
    let (Some((sink_name, sink_info)), Some((source_name, source_info))) = (sink, source) else {
        return Route::Refused(RouteRefusal::NoDefault);
    };
    match classify(&sink_info, Direction::Output) {
        EndpointClass::Internal => {}
        EndpointClass::External => return Route::Refused(RouteRefusal::SinkExternal),
        EndpointClass::Unknown => return Route::Refused(RouteRefusal::SinkUnknown),
    }
    match classify(&source_info, Direction::Input) {
        EndpointClass::Internal => {}
        EndpointClass::External => return Route::Refused(RouteRefusal::SourceExternal),
        EndpointClass::Unknown => return Route::Refused(RouteRefusal::SourceUnknown),
    }
    Route::Internal(InternalRoute::new(sink_name, source_name))
}

/// The four read-only queries of the rule, in order. Nothing else is ever run through `pactl`.
#[must_use]
pub fn route_queries() -> [Vec<String>; 4] {
    let args = |words: &[&str]| words.iter().map(|w| (*w).to_string()).collect::<Vec<_>>();
    [
        args(&["get-default-sink"]),
        args(&["get-default-source"]),
        args(&["list", "sinks"]),
        args(&["list", "sources"]),
    ]
}

/// Reads the default output and input through `runner` and applies the rule.
///
/// # Errors
///
/// An [`AudioError`] when a query fails (no `pactl`, no server): the caller treats it as no
/// emission.
pub fn read_route(runner: &mut dyn QueryRunner) -> Result<Route, AudioError> {
    let [default_sink, default_source, list_sinks, list_sources] = route_queries();
    let sink_name = match parse_default_name(&runner.query(Tool::Pactl, &default_sink)?) {
        Ok(name) => name,
        Err(_) => return Ok(Route::Refused(RouteRefusal::NoDefault)),
    };
    let source_name = match parse_default_name(&runner.query(Tool::Pactl, &default_source)?) {
        Ok(name) => name,
        Err(_) => return Ok(Route::Refused(RouteRefusal::NoDefault)),
    };
    let sinks = runner.query(Tool::Pactl, &list_sinks)?;
    let sink = find_endpoint(&sinks, Direction::Output, &sink_name)?;
    let sources = runner.query(Tool::Pactl, &list_sources)?;
    let source = find_endpoint(&sources, Direction::Input, &source_name)?;
    Ok(classify_route(
        sink.map(|info| (sink_name, info)),
        source.map(|info| (source_name, info)),
    ))
}
