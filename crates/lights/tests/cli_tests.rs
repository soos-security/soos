//! Contract of the command line and exit codes of `soos-lights` (GitHub #743 part 3,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3.7 and §3.4 "Exit 78"; test
//! contract §3.11 test 8; matrix ITA39, ITA42): `--port 1..=65535`, `--ipv6`,
//! `--server-uid`, `--reduce-motion` with `SOOS_REDUCE_MOTION` (precedence of
//! `Docs/LOCKSCREEN_WIDGET.md` §8), the `probe` subcommand, exit 78 on a bad argument, an
//! unusable runtime directory or a refused `lights.toml`, and exit 0 on SIGTERM.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use soos_lights::cli::{parse_args, CliError, Invocation, RunArgs};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn run_args(list: &[&str], env: Option<&str>) -> RunArgs {
    match parse_args(&args(list), env).unwrap() {
        Invocation::Run(a) => a,
        other => panic!("{other:?}"),
    }
}

/// ITA42 (§3.7): the defaults.
#[test]
fn test_ita42_cli_defaults() {
    assert_eq!(
        run_args(&[], None),
        RunArgs {
            port: 6742,
            ipv6: false,
            server_uid: 0,
            reduce_motion: false,
            // Part 5 §5.3: no `--keyboard-backlight` flag (the default is resolved later).
            keyboard_backlight: None,
        }
    );
    assert_eq!(RunArgs::default(), run_args(&[], None));
}

/// ITA42 (§3.7): `--port` accepts `1..=65535` only.
#[test]
fn test_ita42_cli_port_range() {
    assert_eq!(run_args(&["--port", "1"], None).port, 1);
    assert_eq!(run_args(&["--port", "65535"], None).port, 65_535);
    for bad in [
        &["--port", "0"][..],
        &["--port", "65536"],
        &["--port", "-1"],
        &["--port", "abc"],
        &["--port"],
    ] {
        assert_eq!(
            parse_args(&args(bad), None),
            Err(CliError::Invalid),
            "{bad:?}"
        );
    }
}

/// ITA42 (§3.7): `--ipv6` and `--server-uid`.
#[test]
fn test_ita42_cli_ipv6_and_server_uid() {
    let a = run_args(&["--ipv6", "--server-uid", "1000"], None);
    assert!(a.ipv6);
    assert_eq!(a.server_uid, 1000);
    for bad in [
        &["--server-uid", "-1"][..],
        &["--server-uid", "x"],
        &["--server-uid"],
    ] {
        assert_eq!(
            parse_args(&args(bad), None),
            Err(CliError::Invalid),
            "{bad:?}"
        );
    }
}

/// ITA38 (§3.7, `Docs/LOCKSCREEN_WIDGET.md` §8): `--reduce-motion`, else
/// `SOOS_REDUCE_MOTION=1` (reduced) or `0` (full motion), else full motion.
#[test]
fn test_ita38_cli_reduce_motion_precedence() {
    assert!(run_args(&["--reduce-motion"], None).reduce_motion);
    assert!(run_args(&["--reduce-motion"], Some("0")).reduce_motion);
    assert!(run_args(&[], Some("1")).reduce_motion);
    assert!(!run_args(&[], Some("0")).reduce_motion);
    assert!(!run_args(&[], None).reduce_motion);
}

/// ITA42 (§3.7): an unknown argument is refused; `probe` is a subcommand.
#[test]
fn test_ita42_cli_unknown_argument_and_probe() {
    for bad in [&["--host", "10.0.0.1"][..], &["--verbose"], &["run"]] {
        assert_eq!(
            parse_args(&args(bad), None),
            Err(CliError::Invalid),
            "{bad:?}"
        );
    }
    assert_eq!(
        parse_args(&args(&["probe", "list"]), None),
        Ok(Invocation::Probe(args(&["list"])))
    );
}

// ---------------------------------------------------------------------------------------
// The binary: exit codes
// ---------------------------------------------------------------------------------------

/// A private runtime directory and a config home; the binary gets only these variables.
struct Env {
    runtime: tempfile::TempDir,
    config: tempfile::TempDir,
    /// Part 3b test 10: a temporary `XDG_STATE_HOME` (the base copy never reaches the real
    /// home).
    state: tempfile::TempDir,
}

fn env() -> Env {
    let runtime = common::runtime_dir();
    let config = common::runtime_dir();
    let state = common::runtime_dir();
    fs::create_dir(config.path().join("soos")).unwrap();
    Env {
        runtime,
        config,
        state,
    }
}

fn command(e: &Env, extra: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_soos-lights"));
    c.env_clear()
        .env("XDG_RUNTIME_DIR", e.runtime.path())
        .env("XDG_CONFIG_HOME", e.config.path())
        .env("XDG_STATE_HOME", e.state.path())
        .env("HOME", e.config.path())
        .args(extra)
        // Part 5 §5.10 (L10): never reach the real system bus (no `lights-kbd.json` in the
        // temporary state directory, so `off` opens no connection).
        .args(["--keyboard-backlight", "off"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    c
}

fn write_toml(e: &Env, content: &str, mode: u32) {
    let path = e.config.path().join("soos").join("lights.toml");
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Waits (bounded) for the exit code.
fn wait_code(mut child: Child, within: Duration) -> Option<i32> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        if started.elapsed() > within {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn exit_code(e: &Env, extra: &[&str]) -> Option<i32> {
    wait_code(command(e, extra).spawn().unwrap(), Duration::from_secs(5))
}

/// ITA42 (§3.7): a bad argument exits 78.
#[test]
fn test_ita42_binary_bad_argument_exits_78() {
    let e = env();
    assert_eq!(exit_code(&e, &["--port", "0"]), Some(78));
    assert_eq!(exit_code(&e, &["--nope"]), Some(78));
}

/// ITA42 (§3.7): an unusable runtime directory (unset, group-accessible, missing) exits 78.
#[test]
fn test_ita42_binary_unusable_runtime_dir_exits_78() {
    let e = env();
    let mut c = command(&e, &[]);
    c.env_remove("XDG_RUNTIME_DIR");
    assert_eq!(
        wait_code(c.spawn().unwrap(), Duration::from_secs(5)),
        Some(78)
    );

    fs::set_permissions(e.runtime.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(exit_code(&e, &[]), Some(78));

    let mut c = command(&e, &[]);
    c.env(
        "XDG_RUNTIME_DIR",
        Path::new("/nonexistent/soos-lights-test"),
    );
    assert_eq!(
        wait_code(c.spawn().unwrap(), Duration::from_secs(5)),
        Some(78)
    );
}

/// ITA39 (test 8): a refused `lights.toml` exits 78: malformed TOML, a bad key, a bad value,
/// an unknown top-level key, more than 32 entries, a group-writable file, 16 KiB + 1, a
/// symlink.
#[test]
fn test_ita39_binary_refused_lights_toml_exits_78() {
    let key = "ab".repeat(32);
    let mut many = "[devices]\n".to_owned();
    for i in 0..33u8 {
        many.push_str(&format!(
            "\"{}\" = \"pulse\"\n",
            format!("{i:02x}").repeat(32)
        ));
    }
    let cases: Vec<(String, u32)> = vec![
        ("[devices\n".to_owned(), 0o600),
        (
            format!("[devices]\n\"{}\" = \"pulse\"\n", &key[..63]),
            0o600,
        ),
        (
            format!("[devices]\n\"{}\" = \"pulse\"\n", key.to_uppercase()),
            0o600,
        ),
        (format!("[devices]\n\"{key}\" = \"blink\"\n"), 0o600),
        ("[other]\nx = 1\n".to_owned(), 0o600),
        (many, 0o600),
        (format!("[devices]\n\"{key}\" = \"pulse\"\n"), 0o620),
        (format!("#{}", "x".repeat(16 * 1024)), 0o600),
    ];
    for (content, mode) in cases {
        let e = env();
        write_toml(&e, &content, mode);
        assert_eq!(
            exit_code(&e, &[]),
            Some(78),
            "mode {mode:o}, {:?}",
            &content[..content.len().min(40)]
        );
    }
    let e = env();
    let target = e.config.path().join("real.toml");
    fs::write(&target, format!("[devices]\n\"{key}\" = \"pulse\"\n")).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&target, e.config.path().join("soos").join("lights.toml")).unwrap();
    assert_eq!(exit_code(&e, &[]), Some(78), "symlink");
}

/// ITA39/ITA40 (§3.4, §3.7): a valid 0644 `lights.toml` whose hash matches no device is
/// accepted: the service runs (no server needed while idle) and exits 0 on SIGTERM.
#[test]
fn test_ita40_binary_runs_with_valid_config_and_exits_0_on_sigterm() {
    let e = env();
    write_toml(
        &e,
        &format!("[devices]\n\"{}\" = \"steady\"\n", "cd".repeat(32)),
        0o644,
    );
    let mut child = command(&e, &["--port", "1"]).spawn().unwrap();
    let pid = child.id();
    thread::sleep(Duration::from_millis(700));
    assert!(
        child.try_wait().unwrap().is_none(),
        "the service keeps running while idle"
    );
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(wait_code(child, Duration::from_secs(5)), Some(0));
}
