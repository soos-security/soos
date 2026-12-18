//! The forwarding rule (ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`",
//! PR 2 amendment).
//!
//! `soos-cli <subcommand> ARGS` (`admin`, `enroll`, and since PR 3 `setup`, `lights` and
//! `lockstatus`) replaces the `soos-cli` process with the **sibling** program (`soos-admin`,
//! `soos-enroll`, `soos-setup`, `soos-lights`, `soos-lockstatus`): the file of that name in the
//! directory of the running `soos-cli`, read from `/proc/self/exe` (an absolute path the kernel resolved),
//! never a `PATH` lookup. The arguments are passed through unchanged (as `OsString`, never
//! re-encoded) and `argv[0]` is the bare program name, as when it is typed in a shell. Because
//! the process is replaced (`execv`), the exit code, the signals, the terminal, the environment
//! and the privileges are exactly those of the program: `soos-cli` adds no privilege (no setuid,
//! no polkit action), and a user gets from `soos-cli admin` exactly what `soos-admin` gives.

use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The link to the running program's file.
pub const SELF_EXE: &str = "/proc/self/exe";
/// Exit code when the sibling program does not exist (as a shell).
pub const EXIT_NOT_FOUND: u8 = 127;
/// Exit code when the sibling program exists but cannot be run (as a shell).
pub const EXIT_CANNOT_RUN: u8 = 126;

/// A program `soos-cli` forwards to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `soos-admin`, reached as `soos-cli admin`.
    Admin,
    /// `soos-enroll`, reached as `soos-cli enroll`.
    Enroll,
    /// `soos-setup`, the setup wizard, reached as `soos-cli setup` (PR 3). Built by the
    /// workspace but installed by no package: it runs from a source checkout.
    Setup,
    /// `soos-lights`, the intruder alarm lights, reached as `soos-cli lights` (PR 3).
    Lights,
    /// `soos-lockstatus`, the lock-screen scan state, reached as `soos-cli lockstatus` (PR 3).
    Lockstatus,
}

impl Tool {
    /// Every tool, in menu and help order.
    pub const ALL: [Tool; 5] = [
        Tool::Admin,
        Tool::Enroll,
        Tool::Setup,
        Tool::Lights,
        Tool::Lockstatus,
    ];

    /// The `soos-cli` subcommand.
    pub const fn subcommand(self) -> &'static str {
        match self {
            Tool::Admin => "admin",
            Tool::Enroll => "enroll",
            Tool::Setup => "setup",
            Tool::Lights => "lights",
            Tool::Lockstatus => "lockstatus",
        }
    }

    /// The program run.
    pub const fn program(self) -> &'static str {
        match self {
            Tool::Admin => "soos-admin",
            Tool::Enroll => "soos-enroll",
            Tool::Setup => "soos-setup",
            Tool::Lights => "soos-lights",
            Tool::Lockstatus => "soos-lockstatus",
        }
    }

    /// A fixed hint printed after the error when the sibling program does not exist: why it
    /// may be missing. Never a path to try instead: the rule has no fallback.
    pub const fn missing_hint(self) -> Option<&'static str> {
        match self {
            Tool::Admin | Tool::Enroll => None,
            Tool::Setup => Some(
                "soos-setup is not installed by the soos packages: run it from a source \
                 checkout (./target/release/soos-setup), or run scripts/setup.sh",
            ),
            Tool::Lights => Some(
                "soos-lights is an optional program: it is installed only when the build has it",
            ),
            Tool::Lockstatus => Some(
                "soos-lockstatus is an optional program: it is installed only when the build \
                 has it",
            ),
        }
    }

    /// The tool of a subcommand (exact match).
    pub fn from_subcommand(word: &OsStr) -> Option<Tool> {
        Tool::ALL
            .into_iter()
            .find(|t| word == OsStr::new(t.subcommand()))
    }
}

/// The sibling program of `self_exe`: `<directory of self_exe>/<program>`. `None` unless the
/// directory is absolute and not the root (only the directory is used, so the kernel's
/// " (deleted)" suffix of a replaced binary does not matter).
pub fn sibling_path(self_exe: &Path, tool: Tool) -> Option<PathBuf> {
    if !self_exe.is_absolute() {
        return None;
    }
    let dir = self_exe.parent()?;
    // The root directory has no parent: never a sibling there.
    dir.parent()?;
    Some(dir.join(tool.program()))
}

/// The sibling program of the running `soos-cli`, from [`SELF_EXE`].
pub fn resolve_sibling(tool: Tool) -> Option<PathBuf> {
    let exe = fs::read_link(SELF_EXE).ok()?;
    sibling_path(&exe, tool)
}

/// The command that runs `path` as `tool` with `args`: `argv[0]` is the bare program name and
/// the arguments are unchanged. Nothing else (environment, descriptors) is altered.
pub fn command(path: &Path, tool: Tool, args: &[OsString]) -> Command {
    let mut cmd = Command::new(path);
    cmd.arg0(tool.program()).args(args);
    cmd
}

/// The message of a program that could not be started at `path`: the error, then the tool's
/// [`Tool::missing_hint`] when the program does not exist.
pub fn failure_message(tool: Tool, path: &Path, err: &io::Error) -> String {
    let mut message = format!("cannot run {}: {err}", path.display());
    if err.kind() == io::ErrorKind::NotFound {
        if let Some(hint) = tool.missing_hint() {
            message.push_str(" (");
            message.push_str(hint);
            message.push(')');
        }
    }
    message
}

/// The exit code for a program that could not be started.
pub fn exit_code_of_error(err: &io::Error) -> u8 {
    if err.kind() == io::ErrorKind::NotFound {
        EXIT_NOT_FOUND
    } else {
        EXIT_CANNOT_RUN
    }
}

/// The exit code of a finished program as a shell reports it: its code, or 128 plus the
/// signal that ended it; 1 when neither fits a byte.
pub fn exit_code_of_status(code: Option<i32>, signal: Option<i32>) -> u8 {
    match (code, signal) {
        (Some(c), _) => u8::try_from(c).unwrap_or(1),
        (None, Some(sig)) => sig
            .checked_add(128)
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1),
        (None, None) => 1,
    }
}

/// Replaces the process with the sibling `tool`. Returns only on failure: the exit code
/// ([`EXIT_NOT_FOUND`] or [`EXIT_CANNOT_RUN`]) and a message naming the absolute path tried.
pub fn exec(tool: Tool, args: &[OsString]) -> (u8, String) {
    let Some(path) = resolve_sibling(tool) else {
        return (
            EXIT_NOT_FOUND,
            format!(
                "cannot locate the directory of soos-cli ({SELF_EXE}), so {} cannot be found",
                tool.program()
            ),
        );
    };
    let err = command(&path, tool, args).exec();
    (exit_code_of_error(&err), failure_message(tool, &path, &err))
}
