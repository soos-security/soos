//! Contract of the intruder alarm modes of the `soos-lockstatus` binary (GitHub #743 part 4,
//! architect spec `AI/architect_spec_intruder_alarm.md` §4.2.3–§4.2.6 and §4.6 tests 11–17;
//! matrix ITA43–ITA45): `--alarm-frame` for hyprlock's `reload_cmd`, `--alarm-svg` set-up frames,
//! `--watch --alarm`, and the regressions of the existing modes.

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

use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{runtime_dir, Behavior, MockDaemon};
use soos_intruder::alarm_signal::{write_alarm_signal, AlarmSignal, ALARM_SIGNAL_FILE_NAME};
use soos_lockstatus::alarm::alarm_svg;
use soos_protocol::LockWidgetState;

const BIN: &str = env!("CARGO_BIN_EXE_soos-lockstatus");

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

fn frame(runtime: Option<&Path>) -> (Output, Duration) {
    run(
        runtime,
        &["--alarm-frame", "--on-path", "/on", "--off-path", "/off"],
    )
}

fn unix_now_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn uid() -> u32 {
    soos_lockstatus::current_uid()
}

/// Writes a signal live for the next 35 s.
fn write_live(dir: &Path) {
    let now = unix_now_ms();
    write_alarm_signal(dir, uid(), &AlarmSignal::flashing(now, now)).unwrap();
}

fn assert_quiet_success(out: &Output) {
    assert_eq!(out.status.code(), Some(0), "{:?}", out.status);
    assert!(
        out.stderr.is_empty(),
        "stderr must stay empty: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

/// Line reader over a child's stdout with a per-line timeout (`poll(2)`), so a silent child
/// never blocks the test; dropping it closes the pipe.
struct Lines {
    out: ChildStdout,
    buf: Vec<u8>,
}

impl Lines {
    fn of(child: &mut Child) -> Self {
        Self {
            out: child.stdout.take().unwrap(),
            buf: Vec::new(),
        }
    }

    /// The next line (without its newline), or `None` at EOF or after `timeout`.
    fn next(&mut self, timeout: Duration) -> Option<String> {
        use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=pos).collect();
                return Some(String::from_utf8(line[..pos].to_vec()).unwrap());
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            let ms = u16::try_from(left.as_millis().max(1)).unwrap_or(u16::MAX);
            let mut fds = [PollFd::new(self.out.as_fd(), PollFlags::POLLIN)];
            if poll(&mut fds, PollTimeout::from(ms)).unwrap() == 0 {
                continue;
            }
            let mut chunk = [0u8; 512];
            let n = self.out.read(&mut chunk).unwrap();
            if n == 0 {
                return None;
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

fn kill(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------------------------------------------------------------------------------------
// Test 11: --alarm-frame without a signal.
// ---------------------------------------------------------------------------------------------

/// ITA44 (Part 4 test 11): without a signal the off path is printed verbatim (no newline),
/// exit 0, stderr empty, well within 1 s (the 50 ms budget is documented; CI bounds it loosely).
#[test]
fn test_ita44_alarm_frame_without_signal_prints_the_off_path() {
    let dir = runtime_dir();
    let (out, elapsed) = frame(Some(dir.path()));
    assert_quiet_success(&out);
    assert_eq!(stdout(&out), "/off");
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    // The longest accepted path (1024 bytes) is printed verbatim, `~` included.
    let long = format!("~/{}", "a".repeat(1022));
    assert_eq!(long.len(), 1024);
    let (out, _) = run(
        Some(dir.path()),
        &["--alarm-frame", "--on-path", "/on", "--off-path", &long],
    );
    assert_quiet_success(&out);
    assert_eq!(stdout(&out), long);
    // Never writes a file into the runtime directory.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Test 12: --alarm-frame blinks while live, stays off while idle.
// ---------------------------------------------------------------------------------------------

/// ITA44 (Part 4 test 12): with a live signal, repeated runs over at most 4.5 s print both
/// `/on` and `/off` and nothing else (0.5 Hz blink).
#[test]
fn test_ita44_alarm_frame_blinks_while_the_signal_is_live() {
    let dir = runtime_dir();
    write_live(dir.path());
    let start = Instant::now();
    let (mut saw_on, mut saw_off) = (false, false);
    while start.elapsed() < Duration::from_millis(4500) && !(saw_on && saw_off) {
        let (out, _) = frame(Some(dir.path()));
        assert_quiet_success(&out);
        match stdout(&out).as_str() {
            "/on" => saw_on = true,
            "/off" => saw_off = true,
            other => panic!("unexpected frame {other:?}"),
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(saw_on, "the on frame was never printed while live");
    assert!(saw_off, "the off frame was never printed while live");
}

/// ITA44 (Part 4 test 12): with the idle signal, only `/off` over 2.5 s.
#[test]
fn test_ita44_alarm_frame_stays_off_while_idle() {
    let dir = runtime_dir();
    write_alarm_signal(dir.path(), uid(), &AlarmSignal::idle()).unwrap();
    let start = Instant::now();
    let mut runs = 0;
    while start.elapsed() < Duration::from_millis(2500) {
        let (out, _) = frame(Some(dir.path()));
        assert_quiet_success(&out);
        assert_eq!(stdout(&out), "/off");
        runs += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(runs >= 3);
}

// ---------------------------------------------------------------------------------------------
// Test 13: fail-off on the runtime directory.
// ---------------------------------------------------------------------------------------------

/// ITA44 (Part 4 test 13): `XDG_RUNTIME_DIR` unset, or a `0o755` directory holding a live
/// signal: `/off`.
#[test]
fn test_ita44_alarm_frame_is_fail_off_without_a_private_runtime_dir() {
    let (out, _) = frame(None);
    assert_quiet_success(&out);
    assert_eq!(stdout(&out), "/off");

    let dir = runtime_dir();
    write_live(dir.path());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    for _ in 0..6 {
        let (out, _) = frame(Some(dir.path()));
        assert_quiet_success(&out);
        assert_eq!(stdout(&out), "/off", "a 0o755 runtime directory");
        std::thread::sleep(Duration::from_millis(400));
    }
}

// ---------------------------------------------------------------------------------------------
// Test 14: quiet usage errors.
// ---------------------------------------------------------------------------------------------

/// ITA44 (Part 4 test 14): a usage error with `--alarm-frame` prints nothing and exits 0 (a
/// configuration mistake never reaches hyprlock's log).
#[test]
fn test_ita44_alarm_frame_usage_errors_are_quiet() {
    let dir = runtime_dir();
    write_live(dir.path());
    let too_long = format!("/{}", "a".repeat(1024));
    assert_eq!(too_long.len(), 1025);
    let cases: Vec<Vec<&str>> = vec![
        vec!["--alarm-frame", "--on-path", "/on"],
        vec!["--alarm-frame", "--off-path", "/off"],
        vec!["--alarm-frame"],
        vec!["--alarm-frame", "--on-path", "", "--off-path", "/off"],
        vec!["--alarm-frame", "--on-path", "/on", "--off-path", ""],
        vec!["--alarm-frame", "--on-path", "/o\nn", "--off-path", "/off"],
        vec!["--alarm-frame", "--on-path", "/on", "--off-path", "/o\nff"],
        vec![
            "--alarm-frame",
            "--on-path",
            "/o\x1bn",
            "--off-path",
            "/off",
        ],
        vec![
            "--alarm-frame",
            "--on-path",
            "/on",
            "--off-path",
            "/o\x1bff",
        ],
        vec![
            "--alarm-frame",
            "--on-path",
            "/on",
            "--off-path",
            too_long.as_str(),
        ],
        vec![
            "--alarm-frame",
            "--on-path",
            too_long.as_str(),
            "--off-path",
            "/off",
        ],
        vec![
            "--alarm-frame",
            "--on-path",
            "/on",
            "--off-path",
            "/off",
            "--no-such-flag",
        ],
    ];
    for args in cases {
        let (out, _) = run(Some(dir.path()), &args);
        assert_quiet_success(&out);
        assert!(out.stdout.is_empty(), "{args:?} printed {:?}", stdout(&out));
    }
}

// ---------------------------------------------------------------------------------------------
// Test 15: --alarm-svg.
// ---------------------------------------------------------------------------------------------

/// ITA45 (Part 4 test 15): `--alarm-svg on|off --frame-size WxH` prints the frame and one
/// newline; a bad size or `--frame-size` without `--alarm-svg` is a reported usage error.
#[test]
fn test_ita45_alarm_svg_prints_the_frame() {
    for (word, on) in [("on", true), ("off", false)] {
        let (out, _) = run(None, &["--alarm-svg", word, "--frame-size", "1920x1080"]);
        assert_eq!(out.status.code(), Some(0), "{word}");
        assert!(out.stderr.is_empty(), "{word}");
        let expected = alarm_svg(on, 1920, 1080).unwrap() + "\n";
        assert_eq!(stdout(&out), expected, "{word}");
    }
    for args in [
        vec!["--alarm-svg", "on", "--frame-size", "0x1"],
        vec!["--alarm-svg", "on", "--frame-size", "8193x1"],
        vec!["--alarm-svg", "on"],
        vec!["--alarm-svg", "maybe", "--frame-size", "1x1"],
        vec!["--frame-size", "1920x1080"],
    ] {
        let (out, _) = run(None, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(!out.stderr.is_empty(), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Test 16: --watch --alarm.
// ---------------------------------------------------------------------------------------------

/// ITA43 (Part 4 test 16): with no daemon and a live signal, the first line carries
/// `"alarm":true`; deleting the file yields `"alarm":false` within 2 s; the process exits 0
/// when stdout closes.
#[test]
fn test_ita43_watch_alarm_follows_the_signal_without_daemon() {
    let dir = runtime_dir();
    write_live(dir.path());
    let socket = dir.path().join("absent.sock");
    let mut child = Command::new(BIN)
        .args(["--watch", "--alarm", "--socket"])
        .arg(&socket)
        .env("XDG_RUNTIME_DIR", dir.path())
        .env_remove("SOOS_REDUCE_MOTION")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = Lines::of(&mut child);
    let first = lines.next(Duration::from_secs(5));
    let Some(first) = first else {
        kill(child);
        panic!("no first line");
    };
    assert_eq!(
        first,
        r#"{"state":"idle","available":false,"sequence":0,"alarm":true}"#
    );
    std::fs::remove_file(dir.path().join(ALARM_SIGNAL_FILE_NAME)).unwrap();
    let removed = Instant::now();
    let mut saw_false = false;
    while let Some(left) = Duration::from_secs(2).checked_sub(removed.elapsed()) {
        let Some(line) = lines.next(left) else { break };
        if line.contains(r#""alarm":false"#) {
            assert_eq!(
                line,
                r#"{"state":"idle","available":false,"sequence":0,"alarm":false}"#
            );
            saw_false = true;
            break;
        }
    }
    if !saw_false {
        kill(child);
        panic!("no \"alarm\":false line within 2 s of deleting the signal");
    }
    // Close our end of the pipe: the process ends normally.
    drop(lines);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            kill(child);
            panic!("--watch --alarm did not exit when stdout closed");
        }
        // No state change is needed: the loop checks its output before every step.
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(0));
}

// ---------------------------------------------------------------------------------------------
// Test 17: regressions.
// ---------------------------------------------------------------------------------------------

/// ITA43 (Part 4 test 17): with a live signal, `--once --format text|glyph|label` prints
/// exactly what it prints without one.
#[test]
fn test_ita43_once_is_unchanged_by_a_live_signal() {
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::NotRecognized, 2));
    let with = runtime_dir();
    write_live(with.path());
    let without = runtime_dir();
    let socket = daemon.path.to_str().unwrap();
    for format in ["text", "glyph", "label"] {
        let args = ["--once", "--format", format, "--socket", socket];
        let (a, _) = run(Some(with.path()), &args);
        let (b, _) = run(Some(without.path()), &args);
        assert_quiet_success(&a);
        assert_quiet_success(&b);
        assert!(!b.stdout.is_empty(), "{format}");
        assert_eq!(a.stdout, b.stdout, "{format}");
    }
}

fn first_watch_line(runtime: &Path, socket: &Path, extra: &[&str]) -> String {
    let mut child = Command::new(BIN)
        .arg("--watch")
        .args(extra)
        .arg("--socket")
        .arg(socket)
        .env("XDG_RUNTIME_DIR", runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = Lines::of(&mut child);
    let line = lines.next(Duration::from_secs(5));
    kill(child);
    line.expect("a first --watch line")
}

/// ITA43 (Part 4 test 17): with a live signal, plain `--watch` and `--watch --remote-view`
/// lines carry no `alarm` key.
#[test]
fn test_ita43_watch_without_alarm_flag_has_no_alarm_key() {
    let dir = runtime_dir();
    write_live(dir.path());
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Idle, 4));
    assert_eq!(
        first_watch_line(dir.path(), &daemon.path, &[]),
        r#"{"state":"idle","available":true,"sequence":4}"#
    );
    assert_eq!(
        first_watch_line(dir.path(), &daemon.path, &["--remote-view"]),
        r#"{"state":"idle","available":true,"sequence":4,"remote_view":false}"#
    );
}

/// ITA43 (Part 4 test 17): exact argv. `--alarm` without a mode and `--alarm` with
/// `--alarm-svg` are reported usage errors (exit 2); next to `--once` or `--alarm-frame` the
/// quiet usage-error rule wins (nothing printed, exit 0).
#[test]
fn test_ita43_alarm_flag_usage_errors() {
    for args in [
        vec!["--alarm"],
        vec!["--alarm", "--alarm-svg", "on", "--frame-size", "1x1"],
    ] {
        let (out, _) = run(None, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(!out.stderr.is_empty(), "{args:?}");
    }
    let dir = runtime_dir();
    write_live(dir.path());
    for args in [
        vec!["--once", "--alarm"],
        vec![
            "--alarm-frame",
            "--on-path",
            "/a",
            "--off-path",
            "/b",
            "--alarm",
        ],
    ] {
        let (out, _) = run(Some(dir.path()), &args);
        assert_quiet_success(&out);
        assert!(out.stdout.is_empty(), "{args:?} printed {:?}", stdout(&out));
    }
}
