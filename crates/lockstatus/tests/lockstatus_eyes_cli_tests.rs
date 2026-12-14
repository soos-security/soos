//! Contract of the `soos-lockstatus` binary with `--eyes` (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §4.1 and §9.1; matrix LEY4): `--eyes` is accepted only with
//! `--watch` (quiet usage errors with `--once` and `--alarm-frame`, exit 2 otherwise), the
//! `eyes` key follows `$XDG_CONFIG_HOME/soos/lock-eyes.toml`, the daemon is never contacted while
//! the setting is off, plain `--watch` lines are unchanged byte for byte while the setting is
//! on, and the exact argv of the shipped `LockEyesFeed.qml` is accepted (LMF5 style).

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

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use clap::error::ErrorKind;
use common::{runtime_dir, Behavior, MockDaemon};
use soos_lockstatus::args::{Args, EYES_OUTSIDE_WATCH};
use soos_protocol::LockWidgetState;

const BIN: &str = env!("CARGO_BIN_EXE_soos-lockstatus");
const EYES_TEXT: &str = "--eyes is accepted only with --watch";
/// The exact process argv of `LockEyesFeed.qml` after the program path (spec §4.1).
const FEED_FLAGS: [&str; 4] = ["--watch", "--remote-view", "--alarm", "--eyes"];

fn argv(args: &[&str]) -> Vec<String> {
    std::iter::once("soos-lockstatus")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// A private home: `HOME` and `XDG_CONFIG_HOME` point into it, so the real user setting is
/// never read.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { dir }
    }

    fn config(&self) -> std::path::PathBuf {
        self.dir.path().join("config")
    }

    /// Writes `lock-eyes.toml` (0600) under `$XDG_CONFIG_HOME/soos` (0700).
    fn write_setting(&self, text: &str) {
        let soos = self.config().join("soos");
        std::fs::create_dir_all(&soos).unwrap();
        std::fs::set_permissions(self.config(), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&soos, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = soos.join("lock-eyes.toml");
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn apply(&self, cmd: &mut Command) {
        cmd.env("HOME", self.dir.path())
            .env("XDG_CONFIG_HOME", self.config())
            .env_remove("SOOS_REDUCE_MOTION");
    }
}

fn run_quick(home: &Home, args: &[&str]) -> Output {
    let mut cmd = Command::new(BIN);
    cmd.args(args)
        .env_remove("XDG_RUNTIME_DIR")
        .stdin(Stdio::null());
    home.apply(&mut cmd);
    cmd.output().unwrap()
}

/// The first `--watch` line of `args` (program started with `runtime` and `home`), within 5 s.
fn first_watch_line(home: &Home, runtime: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new(BIN);
    cmd.args(args)
        .env("XDG_RUNTIME_DIR", runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    home.apply(&mut cmd);
    let mut child = cmd.spawn().unwrap();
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
    String::from_utf8(line).unwrap()
}

/// LEY4: `try_parse_checked` accepts `--eyes` with `--watch` in every combination and refuses
/// it in every other mode with [`EYES_OUTSIDE_WATCH`].
#[test]
fn test_ley4_try_parse_checked_eyes_only_with_watch() {
    assert_eq!(EYES_OUTSIDE_WATCH, EYES_TEXT);
    for args in [
        &["--watch", "--eyes"][..],
        &["--watch", "--eyes", "--alarm"],
        &["--watch", "--eyes", "--remote-view"],
        &FEED_FLAGS,
        &[
            "--watch",
            "--eyes",
            "--interval-ms",
            "2000",
            "--socket",
            "/x",
        ],
    ] {
        let parsed = Args::try_parse_checked(argv(args))
            .unwrap_or_else(|e| panic!("{args:?} must be accepted: {e}"));
        assert!(parsed.watch && parsed.eyes, "{args:?}");
    }
    let parsed = Args::try_parse_checked(argv(&["--watch"])).unwrap();
    assert!(!parsed.eyes, "--eyes is off by default");
    for args in [
        &["--once", "--eyes"][..],
        &["--once", "--format", "glyph", "--eyes"],
        &[
            "--alarm-frame",
            "--on-path",
            "/a",
            "--off-path",
            "/b",
            "--eyes",
        ],
        &["--alarm-svg", "on", "--frame-size", "1x1", "--eyes"],
    ] {
        match Args::try_parse_checked(argv(args)) {
            Ok(parsed) => panic!("{args:?} must be refused, got Ok({parsed:?})"),
            Err(err) => {
                assert_eq!(err.kind(), ErrorKind::ArgumentConflict, "{args:?}: {err}");
                assert!(
                    err.to_string().contains(EYES_TEXT),
                    "{args:?}: error must name {EYES_TEXT:?}, got {err}"
                );
            }
        }
    }
}

/// LEY4: `--eyes` outside `--watch` is quiet with `--once` and `--alarm-frame` (exit 0,
/// nothing printed) and a reported usage error (exit 2) otherwise.
#[test]
fn test_ley4_eyes_requires_watch_quiet_usage() {
    let home = Home::new();
    for args in [
        &["--once", "--format", "glyph", "--eyes"][..],
        &["--once", "--format", "label", "--eyes"],
        &[
            "--alarm-frame",
            "--on-path",
            "/a",
            "--off-path",
            "/b",
            "--eyes",
        ],
    ] {
        let out = run_quick(&home, args);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {:?}", out.status);
        assert!(
            out.stdout.is_empty(),
            "{args:?}: a refused flag prints nothing, got {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(out.stderr.is_empty(), "{args:?}: stderr stays empty");
    }
    let out = run_quick(
        &home,
        &["--alarm-svg", "on", "--frame-size", "1x1", "--eyes"],
    );
    assert_eq!(out.status.code(), Some(2), "{:?}", out.status);
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(EYES_TEXT),
        "stderr names the misplaced flag: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run_quick(&home, &["--eyes"]);
    assert_eq!(out.status.code(), Some(2), "--eyes alone is no mode");
}

/// LEY4: `--watch --remote-view --alarm --eyes` reports the density of a valid setting after
/// the other keys.
#[test]
fn test_ley4_watch_eyes_reports_the_setting_density() {
    let home = Home::new();
    home.write_setting("enabled = true\ndensity = 160\n");
    let runtime = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 3));
    let socket = daemon.path.to_str().unwrap().to_owned();
    let mut args = FEED_FLAGS.to_vec();
    args.extend(["--socket", socket.as_str()]);
    assert_eq!(
        first_watch_line(&home, runtime.path(), &args),
        r#"{"state":"scanning","available":true,"sequence":3,"remote_view":false,"alarm":false,"eyes":160}"#
    );
}

/// LEY4: without a setting (the default) the line is the unavailable view with `"eyes":0`
/// and the daemon is never contacted.
#[test]
fn test_ley4_watch_eyes_off_never_contacts_the_daemon() {
    let home = Home::new();
    let runtime = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 3));
    let socket = daemon.path.to_str().unwrap().to_owned();
    let mut args = FEED_FLAGS.to_vec();
    args.extend(["--socket", socket.as_str()]);
    assert_eq!(
        first_watch_line(&home, runtime.path(), &args),
        r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":false,"eyes":0}"#
    );
    home.write_setting("enabled = false\ndensity = 200\n");
    assert_eq!(
        first_watch_line(&home, runtime.path(), &args),
        r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":false,"eyes":0}"#
    );
    assert_eq!(daemon.connections(), 0, "no daemon contact while off");
}

/// LEY4: with the setting on, plain `--watch` and `--watch --remote-view --alarm` lines are
/// unchanged byte for byte (no `eyes` key without `--eyes`).
#[test]
fn test_ley4_plain_watch_lines_unchanged() {
    let home = Home::new();
    home.write_setting("enabled = true\ndensity = 200\n");
    let runtime = runtime_dir();
    let daemon = MockDaemon::start(Behavior::Answer(LockWidgetState::Scanning, 3));
    let socket = daemon.path.to_str().unwrap().to_owned();
    assert_eq!(
        first_watch_line(&home, runtime.path(), &["--watch", "--socket", &socket]),
        r#"{"state":"scanning","available":true,"sequence":3}"#
    );
    assert_eq!(
        first_watch_line(
            &home,
            runtime.path(),
            &["--watch", "--remote-view", "--alarm", "--socket", &socket]
        ),
        r#"{"state":"scanning","available":true,"sequence":3,"remote_view":false,"alarm":false}"#
    );
}

/// The argv list of the only `command:` of `LockEyesFeed.qml`: the first element is the
/// program path property (not a string), the rest are string literals.
fn feed_argv() -> (String, Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/quickshell/SoosLockEyes/LockEyesFeed.qml");
    let qml =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let code: String = qml
        .lines()
        .map(|l| match l.find("//") {
            Some(i) if !l[..i].contains('"') => &l[..i],
            _ => l,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let commands: Vec<usize> = code.match_indices("command:").map(|(i, _)| i).collect();
    assert_eq!(
        commands.len(),
        1,
        "LockEyesFeed.qml has exactly one `command:`"
    );
    let rest = &code[commands[0] + "command:".len()..];
    let open = rest.find('[').expect("`command:` is a list");
    assert!(
        rest[..open].trim().is_empty(),
        "`command:` is a literal list, got {:?}",
        &rest[..open]
    );
    let close = rest[open..].find(']').expect("closing bracket") + open;
    let items: Vec<String> = rest[open + 1..close]
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    assert!(!items.is_empty());
    let program = items[0].clone();
    let flags = items[1..]
        .iter()
        .map(|item| {
            assert!(
                item.len() >= 2 && item.starts_with('"') && item.ends_with('"'),
                "every flag is a string literal, got {item:?}"
            );
            item[1..item.len() - 1].to_owned()
        })
        .collect();
    (program, flags)
}

/// LEY4 (LMF5 style): the argv of the shipped `LockEyesFeed.qml` is the fixed argv of §4.1 and
/// `try_parse_checked` accepts it.
#[test]
fn test_ley4_feed_argv_accepted() {
    let (program, flags) = feed_argv();
    assert!(
        !program.starts_with('"')
            && program
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_'),
        "the program is a property reference, not a shell string: {program:?}"
    );
    assert_eq!(flags, FEED_FLAGS, "the fixed argv of spec §4.1");
    let parsed = Args::try_parse_checked(argv(&FEED_FLAGS))
        .unwrap_or_else(|e| panic!("the shipped feed argv is refused: {e}"));
    assert!(parsed.watch && parsed.remote_view && parsed.alarm && parsed.eyes);
}
