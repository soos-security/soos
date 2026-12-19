//! `soos-sonar-helper`: the user-level audio helper of the experimental ultrasonic sonar
//! (GitHub #819 PR 2). Runs in the owner's session, never as root.

#![forbid(unsafe_code)]

use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::ExitCode;

use soos_sonar_helper::audio::SystemAudio;
use soos_sonar_helper::cli::{
    parse_args, run, run_forwarding, Mode, EXIT_FAILED, EXIT_USAGE, USAGE,
};
use soos_sonar_helper::link::{DaemonLink, DAEMON_SOCKET};
use soos_sonar_helper::store::{state_dir, FileStore};
use soos_sonar_helper::tools::SystemQueryRunner;

/// The process's effective UID, read from `/proc/self` (no `unsafe`, no extra dependency).
fn effective_uid() -> Option<u32> {
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

/// `XDG_RUNTIME_DIR` when it is an absolute directory owned by `uid` and not group or world
/// writable: the session's audio sockets live there.
fn runtime_dir(uid: u32) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let meta = std::fs::metadata(&dir).ok()?;
    (dir.is_absolute() && meta.is_dir() && meta.uid() == uid && meta.mode() & 0o022 == 0)
        .then_some(dir)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mode = match parse_args(&args) {
        Ok(mode) => mode,
        Err(message) => {
            let _ = writeln!(out, "error usage {message}\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    if matches!(mode, Mode::Help | Mode::Version) {
        let mut unused = soos_sonar_helper::audio::SystemAudio::new(
            SystemQueryRunner::new(PathBuf::from("/")),
            PathBuf::from("/"),
        );
        let mut no_store = FileStore::new(None, 0);
        return ExitCode::from(run(mode, &mut unused, &mut no_store, &mut out));
    }
    let Some(uid) = effective_uid() else {
        let _ = writeln!(out, "error environment uid-unknown");
        return ExitCode::from(EXIT_USAGE);
    };
    if uid == 0 {
        let _ = writeln!(out, "error environment root-refused");
        return ExitCode::from(EXIT_USAGE);
    }
    let Some(dir) = runtime_dir(uid) else {
        let _ = writeln!(out, "error environment runtime-dir");
        return ExitCode::from(EXIT_USAGE);
    };
    let mut backend = SystemAudio::new(SystemQueryRunner::new(dir.clone()), dir);
    // GitHub #819 PR 4: the calibrated baseline (echo magnitudes, never audio), the only file
    // the helper writes, in the owner's own state directory.
    let mut store = FileStore::new(
        state_dir(
            std::env::var("XDG_STATE_HOME").ok().as_deref(),
            std::env::var("HOME").ok().as_deref(),
        ),
        uid,
    );
    // GitHub #819 PR 3: `--monitor` also sends every verdict to the daemon (one-way, the
    // verdict class only); self-test and calibration only print.
    if matches!(mode, Mode::Monitor(_)) {
        let link = match DaemonLink::spawn(PathBuf::from(DAEMON_SOCKET)) {
            Ok(link) => link,
            Err(_) => {
                let _ = writeln!(out, "monitor failed link-thread");
                return ExitCode::from(EXIT_FAILED);
            }
        };
        let code = run_forwarding(mode, &mut backend, &mut store, &mut out, &mut |report| {
            link.offer(report.verdict);
        });
        drop(link);
        return ExitCode::from(code);
    }
    ExitCode::from(run(mode, &mut backend, &mut store, &mut out))
}
