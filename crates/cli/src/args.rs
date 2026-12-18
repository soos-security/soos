//! The command line of `soos-cli`. Only the first argument is read: the rest of a forwarded
//! subcommand belongs to the program it forwards to and is never parsed or re-encoded here.

use std::ffi::OsString;

use crate::forward::Tool;

/// Exit code of a usage error (nothing ran).
pub const EXIT_USAGE: u8 = 2;

/// Help text of `soos-cli`.
pub const USAGE: &str = "Usage: soos-cli
       soos-cli admin [ARGS...]
       soos-cli enroll [ARGS...]
       soos-cli setup [ARGS...]
       soos-cli lights [ARGS...]
       soos-cli lockstatus [ARGS...]
       soos-cli --help | --version

The terminal entry point of soos. Without arguments it opens a small menu (it needs a
terminal). `soos-cli <command> ARGS` runs the program of that command with ARGS, unchanged
(`soos-cli admin ARGS` runs soos-admin ARGS): the same options, output, exit codes and
privileges. The programs are taken from the directory of soos-cli itself, never from PATH.

Commands:
  admin       Diagnostics and administration (soos-admin; see soos-cli admin --help)
  enroll      Face enrolment and templates (soos-enroll, root; see soos-cli enroll --help)
  setup       Setup wizard (soos-setup, your own user, from a source checkout)
  lights      Intruder alarm lights (soos-lights; see soos-cli lights probe list)
  lockstatus  Lock-screen scan state (soos-lockstatus; see soos-cli lockstatus --once)

Options:
  -h, --help       Display this help message and exit
  -V, --version    Display the version and exit
";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// No argument: the interactive menu.
    Menu,
    /// `-h`, `--help` or `help` alone.
    Help,
    /// `-V` or `--version` alone.
    Version,
    /// A tool subcommand (`admin …`, `enroll …`, `setup …`, `lights …`, `lockstatus …`): run
    /// the tool with exactly these arguments.
    Forward {
        /// The program to run.
        tool: Tool,
        /// Every argument after the subcommand, unchanged.
        args: Vec<OsString>,
    },
    /// Anything else (a usage error).
    Unknown,
}

/// Reads the arguments after the program name.
pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Invocation {
    let mut iter = args.into_iter();
    let Some(first) = iter.next() else {
        return Invocation::Menu;
    };
    if let Some(tool) = Tool::from_subcommand(&first) {
        return Invocation::Forward {
            tool,
            args: iter.collect(),
        };
    }
    let alone = iter.next().is_none();
    match first.to_str() {
        Some("-h" | "--help" | "help") if alone => Invocation::Help,
        Some("-V" | "--version") if alone => Invocation::Version,
        _ => Invocation::Unknown,
    }
}
