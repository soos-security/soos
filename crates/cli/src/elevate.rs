//! The root entries of the menu run through `sudo` (owner decision of 2026-12-28, ADR "The `soos-cli`
//! Menu Wears the Style of `./setup.sh` and Asks for the Password Itself"). `sudo` is taken from
//! two fixed places, never from `PATH`, and reads the password on the terminal itself: soos never
//! sees it. Commands only; `terminal.rs` runs them.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where `sudo` is: the wrappers of NixOS, then every other distribution.
pub const SUDO_PATHS: [&str; 2] = ["/run/wrappers/bin/sudo", "/usr/bin/sudo"];

/// `sudo` on this PC, if it is there.
pub fn find_sudo() -> Option<PathBuf> {
    find_sudo_in(&SUDO_PATHS)
}

/// The first of `paths` that is a file.
pub fn find_sudo_in<P: AsRef<Path>>(paths: &[P]) -> Option<PathBuf> {
    paths
        .iter()
        .map(AsRef::as_ref)
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}

fn sudo_with(sudo: &Path, options: &[&str]) -> Command {
    let mut command = Command::new(sudo);
    command.args(options);
    command
}

/// Ends well when `sudo` needs no password now.
pub fn ticket(sudo: &Path) -> Command {
    sudo_with(sudo, &["-n", "-v"])
}

/// Asks for the password on the terminal, with `prompt`.
pub fn ask(sudo: &Path, prompt: &str) -> Command {
    let mut command = sudo_with(sudo, &["-v", "-p", prompt]);
    command.env("LC_ALL", "C");
    command
}

/// Tells which `sudo` it is.
pub fn version(sudo: &Path) -> Command {
    sudo_with(sudo, &["--version"])
}

/// Runs `program` with `args` as root, without a question.
pub fn run(sudo: &Path, program: &Path, args: &[String]) -> Command {
    let mut command = sudo_with(sudo, &["-n", "--"]);
    command.arg(program).args(args);
    command
}

/// Drops the ticket.
pub fn forget(sudo: &Path) -> Command {
    sudo_with(sudo, &["-k"])
}
