//! `soos-cli`: the terminal entry point of soos (GitHub #832 PR 2 and PR 3). `soos-cli admin
//! ARGS` becomes `soos-admin ARGS`, and likewise `enroll`, `setup`, `lights` and `lockstatus`
//! (the sibling programs, by `execv`; see `forward`). Without arguments, on a terminal, it is a small full-screen menu
//! (`terminal.rs`); without a terminal it prints the usage and exits 2. See
//! `Docs/SOOS_CLI_CRATE.md`.

#![forbid(unsafe_code)]

mod terminal;

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use soos_cli::args::{parse, Invocation, EXIT_USAGE, USAGE};
use soos_cli::forward::exec;
use soos_cli::privilege::effective_uid_from_status;

/// Bound of the `/proc/self/status` read.
const MAX_STATUS_BYTES: u64 = 64 * 1024;

fn say(text: &str) {
    let _ = write!(std::io::stdout().lock(), "{text}");
}

fn fail(text: &str, code: u8) -> ExitCode {
    let _ = writeln!(std::io::stderr().lock(), "soos-cli: {text}");
    ExitCode::from(code)
}

fn usage_error(text: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr().lock(), "soos-cli: {text}\n\n{USAGE}");
    ExitCode::from(EXIT_USAGE)
}

/// True only when the effective uid reads as 0.
fn running_as_root() -> bool {
    let mut text = String::new();
    let read = fs::File::open(Path::new("/proc/self/status"))
        .and_then(|f| f.take(MAX_STATUS_BYTES).read_to_string(&mut text));
    read.is_ok() && effective_uid_from_status(&text) == Some(0)
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1)) {
        Invocation::Forward { tool, args } => {
            // Returns only when the program could not be started.
            let (code, message) = exec(tool, &args);
            fail(&message, code)
        }
        Invocation::Help => {
            say(USAGE);
            ExitCode::SUCCESS
        }
        Invocation::Version => {
            say(&format!("soos-cli {}\n", env!("CARGO_PKG_VERSION")));
            ExitCode::SUCCESS
        }
        Invocation::Unknown => usage_error("unknown command"),
        Invocation::Menu => {
            if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
                return usage_error(
                    "the menu needs a terminal: run it in a terminal, or give a command",
                );
            }
            let signals = match terminal::Signals::register() {
                Ok(s) => s,
                Err(_) => return fail("the signal handlers cannot be installed", 1),
            };
            ExitCode::from(terminal::run_menu(running_as_root(), &signals))
        }
    }
}
