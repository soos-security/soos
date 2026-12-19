//! `soos-sonar-helper`: the user-level audio helper of the experimental ultrasonic sonar
//! (GitHub #819 PR 2). Runs in the owner's session, never as root.

#![forbid(unsafe_code)]

use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::ExitCode;

use soos_sonar_helper::audio::SystemAudio;
use soos_sonar_helper::cli::{parse_args, run, Mode, EXIT_USAGE, USAGE};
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
        return ExitCode::from(run(mode, &mut unused, &mut out));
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
    ExitCode::from(run(mode, &mut backend, &mut out))
}
