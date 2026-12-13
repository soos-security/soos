//! `soos-lights probe …` (spec §3.9, P1; auditor constraints C30, C31): an interactive
//! subcommand the unit never runs.
//!
//! - `probe list [--port N] [--ipv6] [--server-uid U] [--capture DIR --redact]`: the
//!   negotiated protocol and every device (index, type, product name, mode names and flags,
//!   LED count, zone names, the two identity hashes; never a serial or a location). With
//!   `--capture DIR --redact`, each controller description is saved with its serial and
//!   location blanked (re-encoded, so every size field is consistent); there is no
//!   unredacted capture.
//!   After each device, the after-alarm line (`after.rs`: restored as read, or set to white
//!   when OpenRGB cannot read its lighting, or left dark) and, for a saving base, the
//!   base-off line (Part 3b §3b.6). It writes nothing and never touches the base copy.
//! - `probe flash --device N [--pattern strobe|pulse|steady] --seconds S [server flags]`: the
//!   same path as the service (instance lock, `lights.toml`, owner check, negotiation, the
//!   record and the base copy before the change, the base-off, the signal flags, the
//!   identity-verified restore and the auto-save rule) for one device. Without `--pattern`
//!   the device gets its `lights.toml` pattern under the service's uniqueness rule.
//! - `probe kbd-list [run flags]` (Part 5 §5.7): the UPower keyboard backlights on the pinned
//!   system bus (count, then per backlight its maximum, level and LED name element, and what
//!   it does during the alarm). It writes nothing.
//! - `probe kbd-flash --kbd K [--pattern strobe|pulse|steady] [--seconds S] [run flags]`: the
//!   service path for one keyboard backlight (instance lock, refused when a `lights-kbd.json`
//!   exists, record before the change, signal flags, verified restore). The arguments and the
//!   record are checked before any bus connection.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::after::{
    after_state, AfterState, AFTER_LINE_CURRENT, AFTER_LINE_LEFT_DARK, AFTER_LINE_SAVING_BASE,
    AFTER_LINE_WHITE,
};
use crate::base::base_off;
use crate::cli::{
    current_uid, parse_run_flags, runtime_dir, take_lock, CliError, WARN_ALREADY_RUNNING,
    WARN_BAD_ARGUMENT, WARN_OVERRIDES_REFUSED, WARN_RUNTIME_DIR,
};
use soos_kbd_backlight::{KbdError, UPowerKbd, SYSTEM_BUS_SOCKET};

use crate::driver::{choose_plan, Clock, Pattern, Plan, SystemClock};
use crate::kbd::{
    drives_laptop, flash_one, kbd_record_present, probe_lines, resolve_mode, FlashError, KbdMode,
    KbdOptions, OpenRgbLaptop, PROBE_BUS_UNAVAILABLE, PROBE_UPOWER_UNAVAILABLE,
    WARN_KBD_RECORD_PRESENT,
};
use crate::lifecycle::{activate_scoped, install_signal_flag, Log, Options, Scope, StderrLog};
use crate::overrides::{overrides_path, read_overrides, state_dir, Overrides, EXIT_CONFIG};
use crate::record::{identity_hash, read_record, stable_hash};
use crate::sdk::codec::{encode_controller, Controller};
use crate::sdk::owner::check_server_owner;
use crate::sdk::transport::{later, Connection, Endpoint};

/// The longest `probe flash` run.
const MAX_FLASH_SECONDS: u64 = 600;
/// The stop-flag poll of `probe flash`.
const FLASH_POLL_MS: u64 = 100;

/// The `probe` entry; returns the exit code.
pub(crate) fn main(args: &[String], reduce_motion_env: Option<&str>) -> i32 {
    let log = StderrLog;
    let result = match args.split_first() {
        Some((cmd, rest)) if cmd == "list" => list(rest, reduce_motion_env),
        Some((cmd, rest)) if cmd == "flash" => flash(rest, reduce_motion_env),
        Some((cmd, rest)) if cmd == "kbd-list" => kbd_list(rest, reduce_motion_env),
        Some((cmd, rest)) if cmd == "kbd-flash" => kbd_flash(rest, reduce_motion_env),
        _ => Err(CliError::Invalid),
    };
    result.unwrap_or_else(|_| {
        log.warn(WARN_BAD_ARGUMENT);
        EXIT_CONFIG
    })
}

/// Writes one stdout line (interactive output, never the log sink).
fn out(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

fn endpoint_of(port: u16, ipv6: bool) -> Endpoint {
    Endpoint { port, ipv6 }
}

/// Owner check, connect and negotiate, with a message on failure.
fn connect(endpoint: &Endpoint, server_uid: u32) -> Option<(Connection, u32)> {
    if check_server_owner(endpoint.port, server_uid).is_err() {
        StderrLog.warn("openrgb server refused by the listener-owner check");
        return None;
    }
    let mut conn = Connection::connect(endpoint).ok()?;
    let version = conn.negotiate().ok()?;
    Some((conn, version))
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One device, without its serial or location.
fn describe(index: u32, c: &Controller) {
    out(&format!(
        "device {index}: type {} name {:?} leds {}",
        c.device_type,
        lossy(&c.name),
        c.leds.len()
    ));
    for (i, m) in c.modes.iter().enumerate() {
        let active = if i == c.active_mode { " (active)" } else { "" };
        out(&format!(
            "  mode {i}: {:?} flags 0x{:x} color_mode {}{active}",
            lossy(&m.name),
            m.flags,
            m.color_mode
        ));
    }
    for z in &c.zones {
        out(&format!(
            "  zone {:?} leds {}",
            lossy(&z.name),
            z.leds_count
        ));
    }
    out(&format!("  id {}", identity_hash(c)));
    out(&format!("  id_stable {}", stable_hash(c)));
    out(match after_state(c) {
        AfterState::Current => AFTER_LINE_CURRENT,
        AfterState::White { .. } => AFTER_LINE_WHITE,
        AfterState::LeftDark => AFTER_LINE_LEFT_DARK,
    });
    if base_off(c, &choose_plan(c)).is_some() {
        out(AFTER_LINE_SAVING_BASE);
    }
}

/// Saves a redacted controller description: serial and location blanked, `create_new`
/// 0600, never following a link.
fn capture(dir: &std::path::Path, index: u32, c: &Controller, protocol: u32) -> bool {
    let mut redacted = c.clone();
    redacted.serial.clear();
    redacted.location.clear();
    let Ok(bytes) = encode_controller(&redacted, protocol) else {
        return false;
    };
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir.join(format!("controller-{index}-v{protocol}.bin")))
        .and_then(|mut f| f.write_all(&bytes))
        .is_ok()
}

fn list(args: &[String], reduce_motion_env: Option<&str>) -> Result<i32, CliError> {
    let mut capture_dir: Option<PathBuf> = None;
    let mut redact = false;
    let run = parse_run_flags(args, reduce_motion_env, |flag, it| match flag {
        "--capture" => {
            capture_dir = Some(PathBuf::from(it.next().ok_or(CliError::Invalid)?));
            Ok(true)
        }
        "--redact" => {
            redact = true;
            Ok(true)
        }
        _ => Ok(false),
    })?;
    // There is no unredacted capture path (auditor constraint C30).
    if capture_dir.is_some() && !redact {
        return Err(CliError::Invalid);
    }
    let endpoint = endpoint_of(run.port, run.ipv6);
    let Some((mut conn, protocol)) = connect(&endpoint, run.server_uid) else {
        return Ok(1);
    };
    out(&format!("protocol {protocol}"));
    let Ok(count) = conn.controller_count() else {
        return Ok(1);
    };
    let mut code = 0;
    for index in 0..count {
        match conn.controller(index, protocol) {
            Ok(c) => {
                describe(index, &c);
                if let Some(dir) = &capture_dir {
                    if !capture(dir, index, &c, protocol) {
                        out(&format!("  capture failed for device {index}"));
                        code = 1;
                    }
                }
            }
            Err(e) => {
                out(&format!("device {index}: refused ({e})"));
                if conn.is_broken() {
                    return Ok(1);
                }
            }
        }
    }
    Ok(code)
}

fn flash(args: &[String], reduce_motion_env: Option<&str>) -> Result<i32, CliError> {
    let mut device: Option<u32> = None;
    let mut pattern: Option<Pattern> = None;
    let mut seconds: Option<u64> = None;
    let run = parse_run_flags(args, reduce_motion_env, |flag, it| {
        let mut next = || it.next().map(String::as_str).ok_or(CliError::Invalid);
        match flag {
            "--device" => device = Some(next()?.parse().map_err(|_| CliError::Invalid)?),
            "--pattern" => {
                pattern = Some(match next()? {
                    "strobe" => Pattern::Strobe,
                    "pulse" => Pattern::Pulse,
                    "steady" => Pattern::Steady,
                    _ => return Err(CliError::Invalid),
                });
            }
            "--seconds" => seconds = Some(next()?.parse().map_err(|_| CliError::Invalid)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let Some(device) = device else {
        return Err(CliError::Invalid);
    };
    let seconds = seconds.unwrap_or(10);
    if seconds == 0 || seconds > MAX_FLASH_SECONDS {
        return Err(CliError::Invalid);
    }
    let log: Arc<dyn Log> = Arc::new(StderrLog);
    let uid = current_uid();
    let Some(dir) = runtime_dir(uid) else {
        log.warn(WARN_RUNTIME_DIR);
        return Ok(EXIT_CONFIG);
    };
    let Some(_lock) = take_lock(&dir) else {
        log.warn(WARN_ALREADY_RUNNING);
        return Ok(EXIT_CONFIG);
    };
    // A pending restore record belongs to the service: never overwrite it.
    if !matches!(read_record(&dir, uid), Ok(None)) {
        log.warn("lights restore record present: probe flash refused");
        return Ok(EXIT_CONFIG);
    }
    // `lights.toml` as the service reads it (Part 3b §3b.6): refused → 78 before any
    // connection, with or without `--pattern`.
    let config_home = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    let overrides = match overrides_path(config_home.as_deref(), home.as_deref()) {
        Some(path) => match read_overrides(&path, uid) {
            Ok(o) => o,
            Err(e) => {
                log.warn(WARN_OVERRIDES_REFUSED);
                return Ok(e.exit_code());
            }
        },
        None => Overrides::default(),
    };
    let state_dir = state_dir(
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        home.as_deref(),
    );
    let stop = Arc::new(AtomicBool::new(false));
    if install_signal_flag(&stop).is_err() {
        return Ok(1);
    }
    let options = Options {
        endpoint: endpoint_of(run.port, run.ipv6),
        expected_server_uid: run.server_uid,
        reduce_motion: run.reduce_motion,
        runtime_dir: dir,
        uid,
        overrides,
        state_dir,
        // `probe flash` drives one OpenRGB device only: the keyboard path stays disabled.
        kbd: KbdOptions::default(),
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let Ok(activation) = activate_scoped(&options, &clock, &log, Scope::One(device, pattern))
    else {
        return Ok(1);
    };
    let end = later(Instant::now(), seconds.saturating_mul(1000));
    while Instant::now() < end && !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(FLASH_POLL_MS));
    }
    let report = activation.deactivate();
    out(&format!(
        "restored {} failed {}",
        report.restored, report.failed
    ));
    Ok(i32::from(report.failed != 0))
}

/// Reads `lights.toml` as the service does; `Err(exit code)` on a refusal.
fn overrides_for(uid: u32) -> Result<Overrides, i32> {
    let config_home = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    match overrides_path(config_home.as_deref(), home.as_deref()) {
        Some(path) => read_overrides(&path, uid).map_err(|e| {
            StderrLog.warn(WARN_OVERRIDES_REFUSED);
            e.exit_code()
        }),
        None => Ok(Overrides::default()),
    }
}

/// Whether the OpenRGB listing (owner check and connect) has a non-skipped type-19 device;
/// an unreachable server counts as none.
fn openrgb_laptop(endpoint: &Endpoint, server_uid: u32) -> OpenRgbLaptop {
    let Some((mut conn, protocol)) = connect(endpoint, server_uid) else {
        return OpenRgbLaptop::NotDriven;
    };
    let Ok(count) = conn.controller_count() else {
        return OpenRgbLaptop::NotDriven;
    };
    let mut types = Vec::new();
    for index in 0..count {
        match conn.controller(index, protocol) {
            Ok(c) if choose_plan(&c) != Plan::Skip => types.push(c.device_type),
            Ok(_) => {}
            Err(_) if conn.is_broken() => break,
            Err(_) => {}
        }
    }
    if drives_laptop(&types) {
        OpenRgbLaptop::Driven
    } else {
        OpenRgbLaptop::NotDriven
    }
}

/// Connects to the keyboard bus of `kbd` (the pinned system bus).
fn kbd_connect(kbd: &KbdOptions, uid: u32) -> Result<UPowerKbd, KbdError> {
    let socket = kbd.bus_socket.as_deref().ok_or(KbdError::BusUnavailable)?;
    UPowerKbd::connect(
        socket,
        uid,
        Duration::from_millis(soos_kbd_backlight::CONNECT_TIMEOUT_MS),
    )
}

fn kbd_list(args: &[String], reduce_motion_env: Option<&str>) -> Result<i32, CliError> {
    let run = parse_run_flags(args, reduce_motion_env, |_, _| Ok(false))?;
    let uid = current_uid();
    let overrides = match overrides_for(uid) {
        Ok(o) => o,
        Err(code) => return Ok(code),
    };
    let kbd = KbdOptions {
        mode: resolve_mode(run.keyboard_backlight, overrides.keyboard_backlight.mode),
        pattern: overrides.keyboard_backlight.pattern,
        bus_socket: Some(PathBuf::from(SYSTEM_BUS_SOCKET)),
    };
    let mut bus = match kbd_connect(&kbd, uid) {
        Ok(b) => b,
        Err(KbdError::ServiceUnavailable) => {
            out(PROBE_UPOWER_UNAVAILABLE);
            return Ok(1);
        }
        Err(_) => {
            out(PROBE_BUS_UNAVAILABLE);
            return Ok(1);
        }
    };
    let verdict = if kbd.mode == KbdMode::Auto {
        openrgb_laptop(&endpoint_of(run.port, run.ipv6), run.server_uid)
    } else {
        OpenRgbLaptop::NotDriven
    };
    let (lines, code) = probe_lines(&mut bus, kbd.mode, verdict);
    for line in &lines {
        out(line);
    }
    Ok(code)
}

/// The exit code of a `flash_one` refusal.
fn flash_exit(e: FlashError) -> i32 {
    match e {
        FlashError::RecordPresent | FlashError::BadIndex => EXIT_CONFIG,
        FlashError::Unavailable | FlashError::RecordNotWritten => 1,
    }
}

fn kbd_flash(args: &[String], reduce_motion_env: Option<&str>) -> Result<i32, CliError> {
    let mut kbd_index: Option<usize> = None;
    let mut pattern: Option<Pattern> = None;
    let mut seconds: Option<u64> = None;
    let run = parse_run_flags(args, reduce_motion_env, |flag, it| {
        let mut next = || it.next().map(String::as_str).ok_or(CliError::Invalid);
        match flag {
            "--kbd" => kbd_index = Some(next()?.parse().map_err(|_| CliError::Invalid)?),
            "--pattern" => {
                pattern = Some(match next()? {
                    "strobe" => Pattern::Strobe,
                    "pulse" => Pattern::Pulse,
                    "steady" => Pattern::Steady,
                    _ => return Err(CliError::Invalid),
                });
            }
            "--seconds" => seconds = Some(next()?.parse().map_err(|_| CliError::Invalid)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let Some(kbd_index) = kbd_index else {
        return Err(CliError::Invalid);
    };
    let seconds = seconds.unwrap_or(10);
    if seconds == 0 || seconds > MAX_FLASH_SECONDS {
        return Err(CliError::Invalid);
    }
    let log = StderrLog;
    let uid = current_uid();
    let Some(dir) = runtime_dir(uid) else {
        log.warn(WARN_RUNTIME_DIR);
        return Ok(EXIT_CONFIG);
    };
    let Some(_lock) = take_lock(&dir) else {
        log.warn(WARN_ALREADY_RUNNING);
        return Ok(EXIT_CONFIG);
    };
    let home = std::env::var("HOME").ok();
    let state_dir = state_dir(
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        home.as_deref(),
    );
    // Any file at the record name (even a refused one) belongs to the service: refused
    // before any bus connection.
    if state_dir.as_deref().is_some_and(kbd_record_present) {
        log.warn(WARN_KBD_RECORD_PRESENT);
        return Ok(EXIT_CONFIG);
    }
    let overrides = match overrides_for(uid) {
        Ok(o) => o,
        Err(code) => return Ok(code),
    };
    let stop = Arc::new(AtomicBool::new(false));
    if install_signal_flag(&stop).is_err() {
        return Ok(1);
    }
    let kbd = KbdOptions {
        // The user asked explicitly: the mode is forced on.
        mode: KbdMode::On,
        pattern: overrides.keyboard_backlight.pattern,
        bus_socket: Some(PathBuf::from(SYSTEM_BUS_SOCKET)),
    };
    let options = Options {
        endpoint: endpoint_of(run.port, run.ipv6),
        expected_server_uid: run.server_uid,
        reduce_motion: run.reduce_motion,
        runtime_dir: dir,
        uid,
        overrides,
        state_dir,
        kbd,
    };
    let mut bus = match kbd_connect(&options.kbd, uid) {
        Ok(b) => b,
        Err(_) => {
            out(PROBE_BUS_UNAVAILABLE);
            return Ok(1);
        }
    };
    let clock = SystemClock::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        flash_one(
            &mut bus,
            &options,
            &clock,
            &log,
            kbd_index,
            pattern,
            seconds.saturating_mul(1000),
            &stop,
        )
    }));
    Ok(match result {
        Ok(Ok(report)) => {
            out(&format!(
                "restored {} failed {}",
                report.restored, report.failed
            ));
            i32::from(report.failed != 0)
        }
        Ok(Err(e)) => flash_exit(e),
        Err(_) => 1,
    })
}
