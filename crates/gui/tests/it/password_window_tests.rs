//! The administrator password is asked for in a window, never in a terminal (GitHub #1047, matrix
//! DUI164). A shell script stands in for `pkexec`.

#![allow(
    clippy::unwrap_used,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use soos_gui::feature_control::{program_command, run_asking};
use soos_gui::privileged::{
    import_template_with, pkexec_command, NOT_ALLOWED, NO_PASSWORD_WINDOW, PASSWORD_NOT_GIVEN,
    PKEXEC_PROGRAM,
};

/// What `pkexec` 127 writes when no window can ask.
const NO_AGENT: &str = "Error executing command as another user: No authentication agent found.";
const REFUSED: &str = "Error executing command as another user: Not authorized";

fn stand_in(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script, "pkexec"]);
    command
}

fn says(text: &str, code: i32) -> Command {
    stand_in(&format!("echo '{text}' >&2; exit {code}"))
}

#[test]
fn test_dui164_pkexec_may_never_ask_in_a_terminal() {
    let command = pkexec_command();
    assert_eq!(command.get_program(), PKEXEC_PROGRAM);
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        ["--disable-internal-agent"]
    );
}

/// The switches and Save give `pkexec` as a program name: they get the option too.
#[test]
fn test_dui164_a_program_named_pkexec_gets_the_option() {
    let args = |program| {
        let command = program_command(program);
        assert_eq!(command.get_program(), program);
        command.get_args().count()
    };
    assert_eq!(args(PKEXEC_PROGRAM), 1);
    assert_eq!(args("/bin/sh"), 0);
}

/// Every place that starts `pkexec` goes through `pkexec_command`.
#[test]
fn test_dui164_pkexec_is_started_in_one_place() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    let mut dirs = vec![crates.join("gui/src"), crates.join("gui-onboarding/src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let starts = text.matches("Command::new(PKEXEC_PROGRAM)").count();
                found.extend(std::iter::repeat_n(path, starts));
            }
        }
    }
    assert_eq!(found, [crates.join("gui-onboarding/src/privileged.rs")]);
}

#[test]
fn test_dui164_a_missing_password_window_is_named() {
    let ends = |text, code| {
        let listed = run_asking(says(text, code), &[], Some("x = 1\n"), None, 64);
        let imported = import_template_with(says(text, code), 1000, &[0.5; 512]).unwrap_err();
        (listed.map(|out| out.code), imported)
    };
    let missing = NO_PASSWORD_WINDOW.to_owned();
    assert_eq!(ends(NO_AGENT, 127), (Err(missing.clone()), missing));
    assert_eq!(ends(REFUSED, 127), (Ok(Some(127)), NOT_ALLOWED.to_owned()));
    assert_eq!(
        ends(NO_AGENT, 126),
        (Ok(Some(126)), PASSWORD_NOT_GIVEN.to_owned())
    );
}

/// The program that ran as the administrator may write a lot, or leave a child that keeps the pipe
/// open: neither blocks the app.
#[test]
fn test_dui164_what_the_program_writes_never_blocks() {
    let long = "i=0; while [ $i -lt 3000 ]; do echo 'a line of more than sixty-four characters, \
                many times over, on standard error' >&2; i=$((i+1)); done";
    let out = run_asking(stand_in(long), &[], None, None, 0).unwrap();
    assert!(out.success);

    let start = Instant::now();
    let out = run_asking(stand_in("sleep 5 & exit 0"), &[], None, None, 0).unwrap();
    assert!(out.success);
    assert!(start.elapsed() < Duration::from_secs(4));
}
