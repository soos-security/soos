//! `soos-setup`: the setup wizard of soos (GitHub #707). Without `--answers` it is the
//! interactive full-screen wizard (`terminal.rs`); with `--answers` it is the non-interactive
//! mode: it reads an answers file, prints the step list and the exact `scripts/setup.sh`
//! command, and runs that script. Either way it runs no shell and never runs as root. See
//! `Docs/SETUP_TUI_CRATE.md`.

#![forbid(unsafe_code)]

mod terminal;

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use soos_setup_tui::answers::load_answers;
use soos_setup_tui::command::{setup_args, SetupOutcome};
use soos_setup_tui::platform::{
    double_blink_configured, effective_uid_from_status, platform_from_os_release, Platform,
    NIXOS_HINT,
};
use soos_setup_tui::steps::Step;

/// Exit code of a usage or preflight error (nothing changed), as `setup.sh`.
const EXIT_USAGE: u8 = 2;
/// Bound of every host file read (os-release, `/proc/self/status`).
const MAX_HOST_FILE_BYTES: u64 = 64 * 1024;
/// The soos-daemon configuration read for the double blink (GitHub #881): only read, never
/// echoed; unreadable means "not configured".
const DAEMON_TOML: &str = "/etc/soos/daemon.toml";
/// Script run when `--setup-script` is absent (relative to the checkout).
const DEFAULT_SETUP_SCRIPT: &str = "scripts/setup.sh";

const USAGE: &str = "Usage: soos-setup [--setup-script <PATH>]
       soos-setup --answers <FILE> [--print-command] [--setup-script <PATH>]

Runs the soos setup (scripts/setup.sh). Without --answers it is an interactive
full-screen wizard (it needs a terminal); with --answers it runs non-interactively.

Options:
  --answers <FILE>        Answers file (TOML; see Docs/SETUP_TUI_CRATE.md). A key
                          that is absent keeps the current state.
  --print-command         Print the step list and the exact command; run nothing
  --setup-script <PATH>   Setup script to run (default: scripts/setup.sh)
  -h, --help              Display this help message and exit
";

#[derive(Debug, Default)]
struct Cli {
    answers: Option<PathBuf>,
    setup_script: Option<PathBuf>,
    print_command: bool,
    help: bool,
}

/// A script value without a `/` names the file in the current directory: it becomes
/// `./<value>`, so the file checked as a regular file is the file run, never a `PATH` lookup.
fn script_path(value: &str) -> PathBuf {
    if value.contains('/') {
        PathBuf::from(value)
    } else {
        PathBuf::from(format!("./{value}"))
    }
}

fn parse_cli(args: &[String]) -> Result<Cli, &'static str> {
    let mut cli = Cli::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => cli.help = true,
            "--print-command" => cli.print_command = true,
            "--answers" => {
                let value = iter.next().ok_or("--answers needs a file")?;
                if cli.answers.replace(PathBuf::from(value)).is_some() {
                    return Err("--answers is given twice");
                }
            }
            "--setup-script" => {
                let value = iter.next().ok_or("--setup-script needs a path")?;
                if cli.setup_script.replace(script_path(value)).is_some() {
                    return Err("--setup-script is given twice");
                }
            }
            _ => return Err("unknown option (see --help)"),
        }
    }
    Ok(cli)
}

fn read_bounded(path: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_HOST_FILE_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

fn say(text: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{text}");
}

fn fail(text: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr().lock(), "soos-setup: {text}");
    ExitCode::from(EXIT_USAGE)
}

/// The interactive wizard: refused without a terminal on stdin and stdout, and with
/// `--print-command` (which needs an answers file).
fn interactive(print_command: bool, setup_script: Option<PathBuf>) -> ExitCode {
    if print_command {
        return fail("--print-command needs --answers <FILE> (see --help)");
    }
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return fail(
            "the interactive wizard needs a terminal: run it in a terminal, or pass --answers <FILE> (see --help)",
        );
    }
    let script = setup_script.unwrap_or_else(|| PathBuf::from(DEFAULT_SETUP_SCRIPT));
    if !fs::metadata(&script).is_ok_and(|m| m.is_file()) {
        return fail("the setup script is not a regular file");
    }
    let signals = match terminal::Signals::register() {
        Ok(s) => s,
        Err(_) => return fail("the signal handlers cannot be installed"),
    };
    let double_blink =
        read_bounded(Path::new(DAEMON_TOML)).is_some_and(|text| double_blink_configured(&text));
    ExitCode::from(terminal::run_wizard(&script, &signals, double_blink))
}

fn main() -> ExitCode {
    // The UI never runs as root: setup.sh asks for elevation for its system phase only.
    let status = read_bounded(Path::new("/proc/self/status")).unwrap_or_default();
    match effective_uid_from_status(&status) {
        Some(0) => {
            return fail(
                "must not run as root: run it as your normal user; it asks for sudo itself",
            )
        }
        None => return fail("must not run as root: the effective user cannot be read"),
        Some(_) => {}
    }
    let os_release = read_bounded(Path::new("/etc/os-release"))
        .or_else(|| read_bounded(Path::new("/usr/lib/os-release")))
        .unwrap_or_default();
    if platform_from_os_release(&os_release) == Platform::NixOs {
        return fail(NIXOS_HINT);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_cli(&args) {
        Ok(cli) => cli,
        Err(text) => return fail(text),
    };
    if cli.help {
        say(USAGE);
        return ExitCode::SUCCESS;
    }
    let Some(answers_path) = cli.answers else {
        return interactive(cli.print_command, cli.setup_script);
    };
    let answers = match load_answers(&answers_path) {
        Ok(a) => a,
        Err(e) => return fail(&e.to_string()),
    };
    let setup_args = match setup_args(&answers) {
        Ok(a) => a,
        Err(e) => return fail(&e.to_string()),
    };
    let script = cli
        .setup_script
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SETUP_SCRIPT));
    if !fs::metadata(&script).is_ok_and(|m| m.is_file()) {
        return fail("the setup script is not a regular file");
    }

    say("soos setup steps:");
    for (n, step) in Step::ALL.iter().enumerate() {
        say(&format!(
            "  {:>2}. {}: {}",
            n.saturating_add(1),
            step.title(),
            step.explanation()
        ));
    }
    say(&format!(
        "Command: {} {}",
        script.display(),
        setup_args.join(" ")
    ));
    if cli.print_command {
        return ExitCode::SUCCESS;
    }

    let status = match Command::new(&script).args(&setup_args).status() {
        Ok(s) => s,
        Err(_) => return fail("the setup script cannot be started"),
    };
    let outcome = SetupOutcome::from_exit(status.code());
    say(outcome.summary());
    let code = match (status.code(), status.signal()) {
        (Some(c), _) => c,
        (None, Some(sig)) => sig.saturating_add(128),
        (None, None) => 1,
    };
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
