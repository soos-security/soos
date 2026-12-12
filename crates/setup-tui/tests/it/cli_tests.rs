//! STW11, STW17: the `soos-setup` binary (non-interactive mode, and the refusals of the
//! interactive mode without a terminal). The driven script is always a stub
//! written by the test: no real setup.sh, no sudo, no systemctl.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use soos_setup_tui::platform::{effective_uid_from_status, platform_from_os_release, Platform};

const BIN: &str = env!("CARGO_BIN_EXE_soos-setup");

/// The refusal the host itself triggers before any argument is used (root, unknown uid or
/// NixOS), so the contract holds on every runner.
fn host_refusal() -> Option<&'static str> {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    match effective_uid_from_status(&status) {
        Some(0) | None => return Some("must not run as root"),
        Some(_) => {}
    }
    let os = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    if platform_from_os_release(&os) == Platform::NixOs {
        return Some("nix/module.nix");
    }
    None
}

fn run(args: &[&str], env: &[(&str, &Path)]) -> Output {
    let mut cmd = Command::new(BIN);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A stub setup script that records its arguments in `$STW_OUT` and exits with `code`.
fn stub(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("setup-stub.sh");
    fs::write(
        &path,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$STW_OUT\"\n{body}\n"),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

fn answers(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("answers.toml");
    fs::write(&path, body).unwrap();
    path
}

/// STW11: the host refusals win over every argument and change nothing.
#[test]
fn test_stw11_host_refusal_or_usage() {
    let out = run(&[], &[]);
    assert_eq!(out.status.code(), Some(2));
    match host_refusal() {
        Some(needle) => assert!(text(&out).contains(needle), "{}", text(&out)),
        None => assert!(
            text(&out).contains("interactive wizard needs a terminal"),
            "{}",
            text(&out)
        ),
    }
    let out = run(&["--bogus"], &[]);
    assert_eq!(out.status.code(), Some(2));
    if host_refusal().is_none() {
        assert!(text(&out).contains("unknown option"), "{}", text(&out));
        assert!(!text(&out).contains("--bogus"), "options are not echoed");
    }
    let out = run(&["--help"], &[]);
    if host_refusal().is_none() {
        assert_eq!(out.status.code(), Some(0));
        assert!(text(&out).contains("--answers"));
    }
}

/// STW11: `--print-command` prints the step list and the exact command and runs nothing.
#[test]
fn test_stw11_print_command_runs_nothing() {
    if host_refusal().is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("args.txt");
    let script = stub(dir.path(), "exit 0");
    let a = answers(dir.path(), "ring = false\nfunnel = true\n");
    let out = run(
        &[
            "--answers",
            a.to_str().unwrap(),
            "--setup-script",
            script.to_str().unwrap(),
            "--print-command",
        ],
        &[("STW_OUT", &out_file)],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let shown = text(&out);
    assert!(
        shown.contains(&format!(
            "{} --yes --funnel on --ring off",
            script.display()
        )),
        "{shown}"
    );
    assert!(shown.contains("Face enrollment"), "{shown}");
    assert!(!out_file.exists(), "the script never ran");
}

/// STW11: the script is run with the mapped options; its exit code and summary are passed on.
#[test]
fn test_stw11_runs_the_script_and_passes_its_exit_code() {
    if host_refusal().is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("args.txt");
    let a = answers(dir.path(), "user = \"alice\"\nenroll = false\n");
    for (body, code, needle) in [
        ("exit 0", 0, "Setup finished"),
        ("exit 3", 3, "enrollment failed"),
        ("kill -TERM $$", 143, "interrupted"),
    ] {
        let script = stub(dir.path(), body);
        let _ = fs::remove_file(&out_file);
        let out = run(
            &[
                "--answers",
                a.to_str().unwrap(),
                "--setup-script",
                script.to_str().unwrap(),
            ],
            &[("STW_OUT", &out_file)],
        );
        assert_eq!(out.status.code(), Some(code), "{}", text(&out));
        assert!(text(&out).contains(needle), "{}", text(&out));
        assert_eq!(
            fs::read_to_string(&out_file).unwrap(),
            "--yes\n--user\nalice\n--no-enroll\n"
        );
    }
}

/// STW11: a bad answers file, a missing value or a script that is not a regular file stops
/// before anything runs.
#[test]
fn test_stw11_errors_run_nothing() {
    if host_refusal().is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("args.txt");
    let script = stub(dir.path(), "exit 0");
    let s = script.to_str().unwrap();
    let bad = answers(dir.path(), "push = true\npassword_alerts = false\n");
    let b = bad.to_str().unwrap();
    for args in [
        vec!["--answers", b, "--setup-script", s],
        vec!["--answers"],
        vec!["--answers", s, "--answers", s],
        vec!["--setup-script", s],
    ] {
        let out = run(&args, &[("STW_OUT", &out_file)]);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
        assert!(!out_file.exists(), "{args:?}: the script never ran");
    }
    let good = answers(dir.path(), "");
    let out = run(
        &[
            "--answers",
            good.to_str().unwrap(),
            "--setup-script",
            dir.path().to_str().unwrap(),
        ],
        &[("STW_OUT", &out_file)],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("not a regular file"), "{}", text(&out));
    assert!(!out_file.exists());
}

/// STW17: without `--answers` the wizard is interactive: it needs a terminal on stdin and
/// stdout (the test runs it with neither) and refuses `--print-command`; nothing is run.
#[test]
fn test_stw17_interactive_mode_needs_a_terminal() {
    if host_refusal().is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("args.txt");
    let script = stub(dir.path(), "exit 0");
    let script_arg = script.to_str().unwrap();
    let out = run(&["--setup-script", script_arg], &[("STW_OUT", &out_file)]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains("interactive wizard needs a terminal"),
        "{}",
        text(&out)
    );
    assert!(!text(&out).contains("not available yet"));
    let out = run(
        &["--print-command", "--setup-script", script_arg],
        &[("STW_OUT", &out_file)],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains("--print-command needs --answers"),
        "{}",
        text(&out)
    );
    assert!(!out_file.exists(), "the script never ran");
    let out = run(&["--help"], &[]);
    assert!(text(&out).contains("interactive"), "{}", text(&out));
    assert!(!text(&out).contains("not available yet"));
}

/// STW11 (review M3): a `--setup-script` value without a `/` is the file in the current
/// directory, the one that was checked, never a command looked up in `PATH`.
#[test]
fn test_stw11_bare_script_name_runs_the_checked_file() {
    if host_refusal().is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("args.txt");
    let a = answers(dir.path(), "enroll = false\n");
    stub(dir.path(), "exit 5");
    let out = Command::new(BIN)
        .current_dir(dir.path())
        .env("STW_OUT", &out_file)
        .env("PATH", "/nonexistent")
        .args([
            "--answers",
            a.to_str().unwrap(),
            "--setup-script",
            "setup-stub.sh",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{}", text(&out));
    assert!(
        text(&out).contains("./setup-stub.sh --yes"),
        "{}",
        text(&out)
    );
    assert_eq!(
        fs::read_to_string(&out_file).unwrap(),
        "--yes\n--no-enroll\n"
    );
}
