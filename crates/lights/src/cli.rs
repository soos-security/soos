//! Command line (spec §3.7): `soos-lights [--port N] [--ipv6] [--server-uid U]
//! [--reduce-motion] [--keyboard-backlight auto|on|off]`, `SOOS_REDUCE_MOTION=1|0` with the
//! precedence of `Docs/LOCKSCREEN_WIDGET.md` §8, and the `probe` subcommand (P1, never run by
//! the unit).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use nix::fcntl::{Flock, FlockArg};

use soos_kbd_backlight::SYSTEM_BUS_SOCKET;

use crate::driver::SystemClock;
use crate::kbd::{resolve_mode, KbdMode, KbdOptions};
use crate::lifecycle::{install_signal_flag, run, Log, Options, StderrLog};
use crate::overrides::{overrides_path, read_overrides, EXIT_CONFIG};
use crate::record::check_private_dir;
use crate::sdk::owner::DEFAULT_SERVER_UID;
use crate::sdk::transport::{Endpoint, DEFAULT_PORT};

/// The arguments of the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunArgs {
    /// `--port`, `1..=65535`, default 6742.
    pub port: u16,
    /// `--ipv6`.
    pub ipv6: bool,
    /// `--server-uid`, default 0.
    pub server_uid: u32,
    /// `--reduce-motion`, else `SOOS_REDUCE_MOTION`, else full motion.
    pub reduce_motion: bool,
    /// `--keyboard-backlight auto|on|off` (Part 5 §5.3); wins over `lights.toml`.
    pub keyboard_backlight: Option<KbdMode>,
}

impl Default for RunArgs {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            ipv6: false,
            server_uid: DEFAULT_SERVER_UID,
            reduce_motion: false,
            keyboard_backlight: None,
        }
    }
}

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// The service.
    Run(RunArgs),
    /// `soos-lights probe …` with its remaining arguments.
    Probe(Vec<String>),
}

/// A bad argument (exit 78).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    /// An unknown flag, a missing value, or a value out of range.
    #[error("soos-lights: invalid argument")]
    Invalid,
}

/// The lock file of the single instance, in the runtime directory (auditor constraint C27).
pub const LOCK_FILE_NAME: &str = "soos-lights.lock";
/// WARN: the runtime directory is unusable.
pub const WARN_RUNTIME_DIR: &str = "lights runtime directory unusable";
/// WARN: another instance holds the lock.
pub const WARN_ALREADY_RUNNING: &str = "lights already running";
/// WARN: a refused `lights.toml`.
pub const WARN_OVERRIDES_REFUSED: &str = "lights.toml refused";
/// WARN: a bad argument.
pub const WARN_BAD_ARGUMENT: &str = "invalid argument";

/// The value of a flag that takes one.
fn value<'a>(it: &mut std::slice::Iter<'a, String>) -> Result<&'a str, CliError> {
    it.next().map(String::as_str).ok_or(CliError::Invalid)
}

/// Parses the arguments of the service (and the shared server flags of `probe`): each flag
/// at most once.
pub(crate) fn parse_run_flags(
    args: &[String],
    reduce_motion_env: Option<&str>,
    mut extra: impl FnMut(&str, &mut std::slice::Iter<'_, String>) -> Result<bool, CliError>,
) -> Result<RunArgs, CliError> {
    let mut out = RunArgs::default();
    let mut seen: Vec<&str> = Vec::new();
    let mut flag_reduce = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let flag = arg.as_str();
        if seen.contains(&flag) {
            return Err(CliError::Invalid);
        }
        match flag {
            "--port" => {
                let port: u16 = value(&mut it)?.parse().map_err(|_| CliError::Invalid)?;
                if port == 0 {
                    return Err(CliError::Invalid);
                }
                out.port = port;
            }
            "--ipv6" => out.ipv6 = true,
            "--server-uid" => {
                out.server_uid = value(&mut it)?.parse().map_err(|_| CliError::Invalid)?;
            }
            "--reduce-motion" => flag_reduce = true,
            "--keyboard-backlight" => {
                out.keyboard_backlight = Some(match value(&mut it)? {
                    "auto" => KbdMode::Auto,
                    "on" => KbdMode::On,
                    "off" => KbdMode::Off,
                    _ => return Err(CliError::Invalid),
                });
            }
            other => {
                if !extra(other, &mut it)? {
                    return Err(CliError::Invalid);
                }
            }
        }
        seen.push(flag);
    }
    // The flag wins; else `SOOS_REDUCE_MOTION=1` reduces and `0` (or any other value) does
    // not (`Docs/LOCKSCREEN_WIDGET.md` §8).
    out.reduce_motion = flag_reduce || reduce_motion_env == Some("1");
    Ok(out)
}

/// Parses the arguments (without the program name) and `SOOS_REDUCE_MOTION`.
///
/// # Errors
/// [`CliError::Invalid`].
pub fn parse_args(
    args: &[String],
    reduce_motion_env: Option<&str>,
) -> Result<Invocation, CliError> {
    if let Some((first, rest)) = args.split_first() {
        if first == "probe" {
            return Ok(Invocation::Probe(rest.to_vec()));
        }
    }
    parse_run_flags(args, reduce_motion_env, |_, _| Ok(false)).map(Invocation::Run)
}

/// A process-wide panic hook with a fixed line: no payload, so no server string can reach
/// the journal (auditor constraint C21).
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|_| {
        let _ = writeln!(
            std::io::stderr().lock(),
            "soos-lights: WARN lights internal error"
        );
    }));
}

/// The real uid.
pub(crate) fn current_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// `$XDG_RUNTIME_DIR`: set, absolute, a directory owned by the user with `mode & 0o077 == 0`.
pub(crate) fn runtime_dir(uid: u32) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !dir.is_absolute() || check_private_dir(&dir, uid).is_err() {
        return None;
    }
    Some(dir)
}

/// Takes the single-instance lock for the process lifetime (auditor constraint C27).
pub(crate) fn take_lock(dir: &Path) -> Option<Flock<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir.join(LOCK_FILE_NAME))
        .ok()?;
    Flock::lock(file, FlockArg::LockExclusiveNonblock).ok()
}

/// The process entry: parse (78), validate `$XDG_RUNTIME_DIR` (78), read `lights.toml`
/// (78), install the signal flags, run; returns the exit code.
#[must_use]
pub fn main_with(args: Vec<String>) -> i32 {
    install_panic_hook();
    let log = StderrLog;
    let env_reduce = std::env::var("SOOS_REDUCE_MOTION").ok();
    let invocation = match parse_args(&args, env_reduce.as_deref()) {
        Ok(i) => i,
        Err(_) => {
            log.warn(WARN_BAD_ARGUMENT);
            return EXIT_CONFIG;
        }
    };
    let run_args = match invocation {
        Invocation::Probe(rest) => return crate::probe::main(&rest, env_reduce.as_deref()),
        Invocation::Run(a) => a,
    };
    let uid = current_uid();
    let Some(dir) = runtime_dir(uid) else {
        log.warn(WARN_RUNTIME_DIR);
        return EXIT_CONFIG;
    };
    let Some(_lock) = take_lock(&dir) else {
        log.warn(WARN_ALREADY_RUNNING);
        return EXIT_CONFIG;
    };
    let config_home = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    let overrides = match overrides_path(config_home.as_deref(), home.as_deref()) {
        Some(path) => match read_overrides(&path, uid) {
            Ok(o) => o,
            Err(e) => {
                log.warn(WARN_OVERRIDES_REFUSED);
                return e.exit_code();
            }
        },
        None => crate::overrides::Overrides::default(),
    };
    // The durable base copy directory (Part 3b §3b.3a), resolved once at start.
    let state_dir = crate::overrides::state_dir(
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        home.as_deref(),
    );
    let stop = Arc::new(AtomicBool::new(false));
    if install_signal_flag(&stop).is_err() {
        return 1;
    }
    // The keyboard fallback (Part 5 §5.3): the flag wins over `lights.toml`; the pinned
    // system bus socket, never an address from the environment.
    let kbd = KbdOptions {
        mode: resolve_mode(
            run_args.keyboard_backlight,
            overrides.keyboard_backlight.mode,
        ),
        pattern: overrides.keyboard_backlight.pattern,
        bus_socket: Some(PathBuf::from(SYSTEM_BUS_SOCKET)),
    };
    let options = Options {
        endpoint: Endpoint {
            port: run_args.port,
            ipv6: run_args.ipv6,
        },
        expected_server_uid: run_args.server_uid,
        reduce_motion: run_args.reduce_motion,
        runtime_dir: dir,
        uid,
        overrides,
        state_dir,
        kbd,
    };
    run(
        &options,
        Arc::new(SystemClock::new()),
        stop,
        Arc::new(StderrLog),
    )
}
