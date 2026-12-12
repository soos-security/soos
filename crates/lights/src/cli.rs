//! Command line (spec §3.7): `soos-lights [--port N] [--ipv6] [--server-uid U]
//! [--reduce-motion]`, `SOOS_REDUCE_MOTION=1|0` with the precedence of
//! `Docs/LOCKSCREEN_WIDGET.md` §8, and the `probe` subcommand (P1, never run by the unit).
//!
//! Phase 2 (TDD Red) skeleton.

use crate::sdk::owner::DEFAULT_SERVER_UID;
use crate::sdk::transport::DEFAULT_PORT;

/// The arguments of the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunArgs {
    /// `--port`, `1..=65535`, default 6742.
    pub port: u16,
    /// `--ipv6`.
    pub ipv6: bool,
    /// `--server-uid`, default 0.
    pub server_uid: u32,
    /// `--reduce-motion`, else `SOOS_REDUCE_MOTION`, else full motion.
    pub reduce_motion: bool,
}

impl Default for RunArgs {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            ipv6: false,
            server_uid: DEFAULT_SERVER_UID,
            reduce_motion: false,
        }
    }
}

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// The service.
    Run(RunArgs),
    /// `soos-lights probe …` with its remaining arguments.
    Probe(Vec<String>),
}

/// A bad argument (exit 78).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    /// An unknown flag, a missing value, or a value out of range.
    #[error("soos-lights: invalid argument")]
    Invalid,
}

/// Parses the arguments (without the program name) and `SOOS_REDUCE_MOTION`.
///
/// # Errors
/// [`CliError::Invalid`].
pub fn parse_args(
    _args: &[String],
    _reduce_motion_env: Option<&str>,
) -> Result<Invocation, CliError> {
    Ok(Invocation::Probe(Vec::new()))
}

/// The process entry: parse (78), validate `$XDG_RUNTIME_DIR` (78), read `lights.toml`
/// (78), install the signal flags, run; returns the exit code.
#[must_use]
pub fn main_with(_args: Vec<String>) -> i32 {
    0
}
