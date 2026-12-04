//! Tool resolution and bounded spawn (spec section 9.1). Red stub: nothing resolves.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::sink::AudioError;

pub const START_DEADLINE_MS: u64 = 3000;
pub const TOOL_DEADLINE_MS: u64 = 1500;
pub const MAX_TOOL_OUTPUT_BYTES: usize = 16_384;
pub const MAX_ENUM_OUTPUT_BYTES: usize = 1_048_576;
pub const MAX_TOOL_LINE_BYTES: usize = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Wpctl,
    PwCat,
    PwDump,
    Pactl,
    Pacat,
}

/// How a tool's standard streams are wired (spec section 9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolClass {
    /// stdout piped and read up to `max_bytes`.
    Query { max_bytes: usize },
    /// stdin, stdout and stderr all null.
    Setter,
}

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub path: PathBuf,
    pub args: Vec<String>,
    pub runtime_dir: PathBuf,
    pub class: ToolClass,
    pub deadline: Duration,
}

/// The fixed absolute candidate list of `tool`.
#[must_use]
pub fn candidates(_tool: Tool) -> &'static [&'static str] {
    &[]
}

/// Accepts a candidate: absolute, regular file after following symlinks, owned by
/// `required_uid`, no group or other write bit, an execute bit.
#[must_use]
pub fn accept_candidate(_path: &Path, _required_uid: u32) -> bool {
    false
}

/// First accepted candidate of `list`.
#[must_use]
pub fn resolve_from(_list: &[PathBuf], _required_uid: u32) -> Option<PathBuf> {
    None
}

/// Production resolution (`required_uid` 0, the fixed lists).
pub fn resolve(_tool: Tool) -> Result<PathBuf, AudioError> {
    Err(AudioError::Spawn)
}

/// Runs one tool with a cleared environment holding only `XDG_RUNTIME_DIR`, cwd `/`, bounded
/// by `deadline` (killed and reaped past it) and, for a query, by `max_bytes`.
pub fn run_tool(_spec: &ToolSpec) -> Result<Vec<u8>, AudioError> {
    Err(AudioError::Spawn)
}

/// Seam between an adapter and the process spawner: tests script the answers of the tools,
/// production runs [`run_tool`] on the resolved absolute path.
pub trait ToolRunner: Send {
    /// Runs `tool` with `args` and returns its bounded stdout (empty for a setter).
    fn run(&mut self, tool: Tool, args: &[String]) -> Result<Vec<u8>, AudioError>;
}
