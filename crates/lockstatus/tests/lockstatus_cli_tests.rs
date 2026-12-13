//! Contract tests of the `soos-lockstatus` binary (GitHub #401; matrix LKA6): `--once` always
//! exits 0, writes nothing to stderr and finishes within its budget, whatever the daemon does.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use common::{runtime_dir, Behavior, MockDaemon};
use soos_lockstatus::format::{IDLE_GLYPH, NOT_RECOGNIZED_GLYPH, SCANNING_STATIC_GLYPH};
use soos_lockstatus::ONCE_EXIT_BUDGET_MS;
use soos_protocol::LockWidgetState;

const BIN: &str = env!("CARGO_BIN_EXE_soos-lockstatus");
/// CI slack on top of the documented budget (process start on a loaded runner).
const SLACK: Duration = Duration::from_millis(900);

fn run(runtime: Option<&Path>, args: &[&str]) -> (Output, Duration) {
    let mut cmd = Command::new(BIN);
    cmd.args(args)
        .env_remove("XDG_RUNTIME_DIR")
        .env_remove("SOOS_REDUCE_MOTION")
        .stdin(Stdio::null());
    if let Some(dir) = runtime {
        cmd.env("XDG_RUNTIME_DIR", dir);
    }
    let start = Instant::now();
    let out = cmd.output().unwrap();
    (out, start.elapsed())
}

fn once(runtime: Option<&Path>, socket: &Path, extra: &[&str]) -> (Output, Duration) {
    let mut args = vec!["--once", "--socket", socket.to_str().unwrap()];
    args.extend_from_slice(extra);
    run(runtime, &args)
}

fn assert_quiet_success(out: &Output) {
    assert!(out.status.success(), "{:?}", out.status);
    assert_eq!(out.status.code(), Some(0));
    assert!(
        out.stderr.is_empty(),
        "stderr must stay empty: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_lka6_once_budget_constant() {
    assert_eq!(ONCE_EXIT_BUDGET_MS, 300);
}

#[test]
fn test_lka6_once_prints_each_state() {
    let dir = runtime_dir();
    for (state, text) in [
        (LockWidgetState::Idle, ""),
        (LockWidgetState::Scanning, "Scanning"),
        (LockWidgetState::NotRecognized, "Not recognized"),
        // GitHub #680 (DBI22): the presence intent prompt.
        (LockWidgetState::AwaitingIntent, "Blink twice to unlock"),
    ] {
        let daemon = MockDaemon::start(Behavior::Answer(state, 2));
        // A fresh runtime directory each time: the shared cache is keyed by socket anyway.
        let (out, _) = once(Some(dir.path()), &daemon.path, &[]);
        assert_quiet_success(&out);
        assert_eq!(String::from_utf8(out.stdout).unwrap(), text);
        let (out, _) = once(
            Some(dir.path()),
            &daemon.path,
            &["--format", "glyph", "--reduce-motion"],
        );
        assert_quiet_success(&out);
        let expected = match state {
            LockWidgetState::Idle => IDLE_GLYPH,
            LockWidgetState::Scanning | LockWidgetState::AwaitingIntent => SCANNING_STATIC_GLYPH,
            LockWidgetState::NotRecognized => NOT_RECOGNIZED_GLYPH,
        };
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    }
}

#[test]
fn test_lka6_reduce_motion_env_selects_the_static_glyph() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 1));
    let out = Command::new(BIN)
        .args(["--once", "--format", "glyph", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("SOOS_REDUCE_MOTION", "1")
        .output()
        .unwrap();
    assert_quiet_success(&out);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        SCANNING_STATIC_GLYPH
    );
}

#[test]
fn test_lka6_once_with_daemon_down_is_idle_quiet_and_fast() {
    let dir = runtime_dir();
    let absent = dir.path().join("absent.sock");
    for format in ["text", "glyph", "label"] {
        let (out, elapsed) = once(Some(dir.path()), &absent, &["--format", format]);
        assert_quiet_success(&out);
        let expected = if format == "text" { "" } else { IDLE_GLYPH };
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected, "{format}");
        assert!(
            elapsed < Duration::from_millis(ONCE_EXIT_BUDGET_MS) + SLACK,
            "{elapsed:?}"
        );
    }
}

#[test]
fn test_lka6_once_with_stalled_daemon_finishes_within_budget() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Stall(Duration::from_secs(5)));
    let (out, elapsed) = once(Some(dir.path()), &daemon.path, &[]);
    assert_quiet_success(&out);
    assert_eq!(out.stdout, b"");
    assert!(
        elapsed < Duration::from_millis(ONCE_EXIT_BUDGET_MS) + SLACK,
        "{elapsed:?}"
    );
}

#[test]
fn test_lka6_once_with_refusal_or_old_daemon_renders_idle() {
    let dir = runtime_dir();
    for behavior in [
        Behavior::Close,
        Behavior::Refuse(
            soos_protocol::Verdict::ProtocolError,
            soos_protocol::ReasonClass::RateLimited,
        ),
        Behavior::Raw(vec![0, 0, 0, 0]),
    ] {
        let daemon = MockDaemon::start(behavior);
        let (out, _) = once(Some(dir.path()), &daemon.path, &["--format", "label"]);
        assert_quiet_success(&out);
        assert_eq!(String::from_utf8(out.stdout).unwrap(), IDLE_GLYPH);
    }
}

#[test]
fn test_lka6_once_without_runtime_dir_is_idle_without_daemon_contact() {
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 1));
    let (out, _) = once(None, &daemon.path, &[]);
    assert_quiet_success(&out);
    assert_eq!(out.stdout, b"");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(daemon.connections(), 0);
}

#[test]
fn test_lka6_once_tolerates_a_closed_stdout() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 1));
    let mut child = Command::new(BIN)
        .args(["--once", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Close the read end before the child writes.
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert_quiet_success(&out);
}

#[test]
fn test_lka6_once_usage_error_stays_silent() {
    let (out, _) = run(None, &["--once", "--format", "json"]);
    assert_quiet_success(&out);
    assert!(out.stdout.is_empty());
    let (out, _) = run(None, &["--once", "--no-such-flag"]);
    assert_quiet_success(&out);
}

#[test]
fn test_lka6_usage_error_without_once_is_reported() {
    let (out, _) = run(None, &["--no-such-flag"]);
    assert!(!out.status.success());
    assert!(!out.stderr.is_empty());
    let (out, _) = run(None, &[]);
    assert!(!out.status.success(), "a mode is required");
}

#[test]
fn test_lka6_watch_prints_json_lines() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 3));
    let mut child = Command::new(BIN)
        .args(["--watch", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        use std::io::Read;
        if stdout.read(&mut byte).unwrap() == 0 || byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    child.kill().unwrap();
    let _ = child.wait();
    assert_eq!(
        String::from_utf8(line).unwrap(),
        r#"{"state":"scanning","available":true,"sequence":3}"#
    );
}

#[test]
fn test_lka6_watch_exits_zero_when_stdout_closes() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Idle, 0));
    let mut child = Command::new(BIN)
        .args(["--watch", "--interval-ms", "250", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    // Make the state change so that a write is attempted.
    std::thread::sleep(Duration::from_millis(300));
    daemon.set_behavior(Behavior::Answer(LockWidgetState::Scanning, 1));
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "watch did not exit on a closed stdout"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(0));
}

#[test]
fn test_lka6_watch_exits_when_stdout_closes_while_the_state_is_stable() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Idle, 0));
    let mut child = Command::new(BIN)
        .args(["--watch", "--interval-ms", "250", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Read the first line, then close the pipe; the state never changes afterwards.
    let mut stdout = child.stdout.take().unwrap();
    let mut byte = [0u8; 1];
    loop {
        use std::io::Read;
        if stdout.read(&mut byte).unwrap() == 0 || byte[0] == b'\n' {
            break;
        }
    }
    drop(stdout);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("watch kept polling after its reader went away");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(0));
    let polls = daemon.requests();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(daemon.requests(), polls, "no poll after the exit");
}

/// RVI9 (GitHub #763, second slice): `--watch --remote-view` adds the `remote_view` key to every
/// line; `--remote-view` without `--watch` is a usage error (silent with `--once`).
#[test]
fn test_rvi_watch_remote_view_flag_prints_the_key() {
    let dir = runtime_dir();
    let daemon = MockDaemon::start(Behavior::AnswerRemoteView(LockWidgetState::Idle, 4));
    let mut child = Command::new(BIN)
        .args(["--watch", "--remote-view", "--socket"])
        .arg(&daemon.path)
        .env("XDG_RUNTIME_DIR", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        use std::io::Read;
        if stdout.read(&mut byte).unwrap() == 0 || byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    child.kill().unwrap();
    let _ = child.wait();
    assert_eq!(
        String::from_utf8(line).unwrap(),
        r#"{"state":"idle","available":true,"sequence":4,"remote_view":true}"#
    );

    let socket = dir.path().join("absent.sock");
    let (out, _) = once(Some(dir.path()), &socket, &["--remote-view"]);
    assert!(out.status.success(), "--once never fails");
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let (out, _) = run(None, &["--remote-view"]);
    assert!(!out.status.success(), "--remote-view requires --watch");
}

// ---------------------------------------------------------------------------------------------
// LMF (Lockstatus Mode Flags; GitHub #743 follow-up, finding P-1 of walkthrough 409; spec
// `AI/architect_spec_lockstatus_mode_flags.md` §6): every mode flag is refused outside its mode.
// ---------------------------------------------------------------------------------------------

use clap::error::ErrorKind;
use soos_lockstatus::args::{
    Args, ALARM_OUTSIDE_WATCH, FORMAT_OUTSIDE_ONCE, FRAME_PATHS_OUTSIDE_ALARM_FRAME,
    INTERVAL_OUTSIDE_WATCH, REMOTE_VIEW_OUTSIDE_WATCH,
};
use soos_lockstatus::format::OutputFormat;
use soos_lockstatus::DEFAULT_POLL_INTERVAL_MS;

/// `argv` with the program name in front.
fn argv(args: &[&str]) -> Vec<String> {
    std::iter::once("soos-lockstatus")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect()
}

fn assert_refused(args: &[&str], text: &str) {
    match Args::try_parse_checked(argv(args)) {
        Ok(parsed) => panic!("{args:?} must be refused with {text:?}, got Ok({parsed:?})"),
        Err(err) => {
            assert_eq!(
                err.kind(),
                ErrorKind::ArgumentConflict,
                "{args:?}: wrong error kind: {err}"
            );
            assert!(
                err.to_string().contains(text),
                "{args:?}: error must name {text:?}, got {err}"
            );
        }
    }
}

fn assert_accepted(args: &[&str]) -> Args {
    match Args::try_parse_checked(argv(args)) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{args:?} must be accepted, got {err}"),
    }
}

#[test]
fn test_lmf1_try_parse_checked_refuses_mode_flags_outside_their_mode() {
    let svg = ["--alarm-svg", "on", "--frame-size", "1x1"];
    let frame = ["--alarm-frame", "--on-path", "/a", "--off-path", "/b"];
    let with = |base: &[&str], extra: &[&str]| -> Vec<String> {
        base.iter().chain(extra).map(|s| (*s).to_owned()).collect()
    };
    let cases: Vec<(Vec<String>, &str)> = vec![
        // --format outside --once (an explicit default included).
        (
            with(&["--watch"], &["--format", "text"]),
            FORMAT_OUTSIDE_ONCE,
        ),
        (
            with(&["--watch"], &["--format", "label"]),
            FORMAT_OUTSIDE_ONCE,
        ),
        (with(&svg, &["--format", "glyph"]), FORMAT_OUTSIDE_ONCE),
        (with(&frame, &["--format", "label"]), FORMAT_OUTSIDE_ONCE),
        // --interval-ms outside --watch (an explicit default included).
        (
            with(&["--once"], &["--interval-ms", "500"]),
            INTERVAL_OUTSIDE_WATCH,
        ),
        (
            with(&["--once"], &["--interval-ms", "300"]),
            INTERVAL_OUTSIDE_WATCH,
        ),
        (
            with(&svg, &["--interval-ms", "250"]),
            INTERVAL_OUTSIDE_WATCH,
        ),
        (
            with(&frame, &["--interval-ms", "250"]),
            INTERVAL_OUTSIDE_WATCH,
        ),
        // --remote-view outside --watch.
        (
            with(&["--once"], &["--remote-view"]),
            REMOTE_VIEW_OUTSIDE_WATCH,
        ),
        (with(&svg, &["--remote-view"]), REMOTE_VIEW_OUTSIDE_WATCH),
        (with(&frame, &["--remote-view"]), REMOTE_VIEW_OUTSIDE_WATCH),
        // Order of several violations: --alarm, frame paths, --remote-view, --format,
        // --interval-ms.
        (
            with(
                &svg,
                &["--interval-ms", "300", "--format", "glyph", "--remote-view"],
            ),
            REMOTE_VIEW_OUTSIDE_WATCH,
        ),
        (
            with(&svg, &["--interval-ms", "300", "--format", "glyph"]),
            FORMAT_OUTSIDE_ONCE,
        ),
        (
            with(&["--once"], &["--alarm", "--remote-view"]),
            ALARM_OUTSIDE_WATCH,
        ),
    ];
    for (args, text) in &cases {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_refused(&refs, text);
    }
}

#[test]
fn test_lmf2_try_parse_checked_accepts_flags_in_their_mode() {
    for args in [
        &["--once"][..],
        &["--once", "--format", "text"],
        &["--once", "--format", "glyph"],
        &["--once", "--format", "label"],
        &[
            "--once",
            "--format",
            "label",
            "--reduce-motion",
            "--socket",
            "/s",
        ],
        &["--watch"],
        &["--watch", "--interval-ms", "250"],
        &["--watch", "--interval-ms", "0"],
        &[
            "--watch",
            "--remote-view",
            "--alarm",
            "--interval-ms",
            "2000",
        ],
        &[
            "--alarm-frame",
            "--on-path",
            "~/.config/hypr/soos-alarm-on-1920x1080.svg",
            "--off-path",
            "~/.config/hypr/soos-alarm-off-1920x1080.svg",
        ],
        &["--alarm-svg", "on", "--frame-size", "1920x1080"],
        &["--alarm-svg", "off", "--frame-size", "1920x1080"],
    ] {
        assert_accepted(args);
    }

    // The explicit values reach the fields.
    let parsed = assert_accepted(&["--once", "--format", "glyph"]);
    assert_eq!(parsed.format, OutputFormat::Glyph);
    let parsed = assert_accepted(&["--watch", "--interval-ms", "250", "--remote-view"]);
    assert_eq!(parsed.interval_ms, 250);
    assert!(parsed.remote_view);
    let parsed = assert_accepted(&["--watch", "--interval-ms", "0"]);
    assert_eq!(parsed.interval_ms, 0, "clamped later, as today");

    // Defaults when absent.
    for args in [
        &["--once"][..],
        &["--watch"],
        &["--alarm-svg", "on", "--frame-size", "1x1"],
    ] {
        let parsed = assert_accepted(args);
        assert_eq!(parsed.format, OutputFormat::Text, "{args:?}");
        assert_eq!(parsed.interval_ms, DEFAULT_POLL_INTERVAL_MS, "{args:?}");
        assert!(!parsed.remote_view, "{args:?}");
    }

    // The existing refusals keep their texts.
    assert_refused(&["--once", "--alarm"], ALARM_OUTSIDE_WATCH);
    assert_refused(
        &["--alarm-svg", "on", "--frame-size", "1x1", "--alarm"],
        ALARM_OUTSIDE_WATCH,
    );
    assert_refused(
        &["--once", "--on-path", "/a"],
        FRAME_PATHS_OUTSIDE_ALARM_FRAME,
    );
    assert_refused(
        &["--watch", "--off-path", "/b"],
        FRAME_PATHS_OUTSIDE_ALARM_FRAME,
    );
}

/// Runs `args` with `XDG_RUNTIME_DIR` unset, waiting at most 5 s; a child still running at the
/// deadline is killed and reaped (the test then fails instead of hanging).
fn run_bounded(args: &[&str]) -> (Output, bool) {
    let mut child = Command::new(BIN)
        .args(args)
        .env_remove("XDG_RUNTIME_DIR")
        .env_remove("SOOS_REDUCE_MOTION")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exited = false;
    while Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !exited {
        let _ = child.kill();
    }
    (child.wait_with_output().unwrap(), exited)
}

#[test]
fn test_lmf3_misplaced_mode_flags_are_reported_usage_errors() {
    let dir = runtime_dir();
    let absent = dir.path().join("absent.sock");
    let absent = absent.to_str().unwrap();
    let svg = ["--alarm-svg", "on", "--frame-size", "1x1"];
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            svg.iter().copied().chain(["--format", "glyph"]).collect(),
            FORMAT_OUTSIDE_ONCE,
        ),
        (
            svg.iter()
                .copied()
                .chain(["--interval-ms", "300"])
                .collect(),
            INTERVAL_OUTSIDE_WATCH,
        ),
        (
            svg.iter().copied().chain(["--remote-view"]).collect(),
            REMOTE_VIEW_OUTSIDE_WATCH,
        ),
        (
            vec!["--watch", "--format", "label", "--socket", absent],
            FORMAT_OUTSIDE_ONCE,
        ),
    ];
    for (args, text) in &cases {
        let (out, exited) = run_bounded(args);
        assert!(exited, "{args:?}: still running after 5 s (flag ignored)");
        assert_eq!(out.status.code(), Some(2), "{args:?}: {:?}", out.status);
        assert!(
            out.stdout.is_empty(),
            "{args:?}: stdout must stay empty: {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(text),
            "{args:?}: stderr must name {text:?}, got {stderr:?}"
        );
    }
}

#[test]
fn test_lmf4_misplaced_mode_flags_stay_quiet_with_once_and_alarm_frame() {
    let frame = ["--alarm-frame", "--on-path", "/a", "--off-path", "/b"];
    let cases: Vec<Vec<&str>> = vec![
        vec!["--once", "--format", "glyph", "--remote-view"],
        vec!["--once", "--format", "glyph", "--interval-ms", "300"],
        frame.iter().copied().chain(["--format", "label"]).collect(),
        frame
            .iter()
            .copied()
            .chain(["--interval-ms", "250"])
            .collect(),
        frame.iter().copied().chain(["--remote-view"]).collect(),
    ];
    for args in &cases {
        let (out, _) = run(None, args);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {:?}", out.status);
        assert!(
            out.stdout.is_empty(),
            "{args:?}: a refused flag prints nothing, got {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(
            out.stderr.is_empty(),
            "{args:?}: stderr must stay empty, got {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The argv of a complete fenced `Docs/LOCKSCREEN_WIDGET.md` or hyprlock config line, or `None`
/// when the line is not a complete invocation.
fn invocation_of_line(line: &str) -> Option<Vec<String>> {
    let line = line.trim_start();
    let rest = if let Some(rest) = line.strip_prefix("soos-lockstatus ") {
        rest
    } else if let Some(rest) = line.strip_prefix("reload_cmd = soos-lockstatus ") {
        rest
    } else if let Some(after) = line.strip_prefix("text = cmd[update:") {
        let (digits, tail) = after.split_once(']')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        tail.strip_prefix(" soos-lockstatus ")?
    } else {
        return None;
    };
    Some(
        rest.split_whitespace()
            .take_while(|word| !word.starts_with('>'))
            .map(str::to_owned)
            .collect(),
    )
}

/// Every complete `soos-lockstatus` invocation shipped in the repository (spec §6 LMF5).
fn shipped_invocations() -> Vec<(String, Vec<String>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    let mut found = Vec::new();

    // Docs fenced code blocks and the waybar "exec" value.
    let doc = read("Docs/LOCKSCREEN_WIDGET.md");
    let mut fenced = false;
    for (index, line) in doc.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            if let Some(args) = invocation_of_line(line) {
                found.push((format!("Docs/LOCKSCREEN_WIDGET.md:{}", index + 1), args));
            }
        }
    }
    const EXEC: &str = "\"exec\": \"soos-lockstatus ";
    for (index, line) in doc.lines().enumerate() {
        let mut tail = line;
        while let Some(at) = tail.find(EXEC) {
            let value = &tail[at + EXEC.len()..];
            let end = value
                .find('"')
                .expect("closing quote of the waybar exec value");
            found.push((
                format!("Docs/LOCKSCREEN_WIDGET.md:{} (waybar exec)", index + 1),
                value[..end].split_whitespace().map(str::to_owned).collect(),
            ));
            tail = &value[end..];
        }
    }

    // Packaged hyprlock snippet.
    let conf = read("packaging/lockscreen/hyprlock-soos.conf");
    for (index, line) in conf.lines().enumerate() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(args) = invocation_of_line(line) {
            found.push((
                format!("packaging/lockscreen/hyprlock-soos.conf:{}", index + 1),
                args,
            ));
        }
    }

    // GNOME extension fixed argument list.
    let ext = read("packaging/gnome-shell/soos-lockscreen@soos/extension.js");
    const SPAWN: &str = "Gio.Subprocess.new([path,";
    let mut tail = ext.as_str();
    while let Some(at) = tail.find(SPAWN) {
        let list = &tail[at + SPAWN.len()..];
        let end = list.find(']').expect("closing bracket of the argv list");
        found.push((
            "packaging/gnome-shell/soos-lockscreen@soos/extension.js".to_owned(),
            list[..end]
                .split(',')
                .map(|item| item.trim().trim_matches('\'').trim_matches('"').to_owned())
                .filter(|item| !item.is_empty())
                .collect(),
        ));
        tail = &list[end..];
    }
    found
}

#[test]
fn test_lmf5_shipped_lockscreen_argv_are_accepted() {
    let found = shipped_invocations();
    let has = |flags: &[&str]| {
        found
            .iter()
            .filter(|(_, args)| flags.iter().all(|flag| args.iter().any(|arg| arg == flag)))
            .count()
    };
    let counts = [
        ("total", found.len(), 10),
        ("--once", has(&["--once"]), 1),
        (
            "--watch --remote-view",
            has(&["--watch", "--remote-view"]),
            1,
        ),
        ("--alarm-frame", has(&["--alarm-frame"]), 1),
        ("--alarm-svg", has(&["--alarm-svg"]), 1),
    ];
    for (name, count, minimum) in counts {
        assert!(
            count >= minimum,
            "extraction of the shipped invocations is broken: {name} found {count}, expected at \
             least {minimum} (counts found/expected: {:?}; invocations: {found:?})",
            counts
                .iter()
                .map(|(n, c, m)| format!("{n} {c}/{m}"))
                .collect::<Vec<_>>()
        );
    }
    for (source, args) in &found {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(err) = Args::try_parse_checked(argv(&refs)) {
            panic!("{source}: shipped argv {args:?} is refused: {err}");
        }
    }
}
