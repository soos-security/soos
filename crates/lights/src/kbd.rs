//! The UPower keyboard backlight fallback (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.3–§5.7): the decision (`auto` blinks unless a
//! running OpenRGB activation drives a laptop-type device, owner ruling QK1), one driver per
//! backlight (the lights table, transitions only, at least `KBD_MIN_WRITE_GAP_MS` between
//! write starts, slow-EC switch to the 1 Hz pulse), the capture before the first write in the
//! durable record `lights-kbd.json`, the verified restore, the replay, and the `probe
//! kbd-list` / `probe kbd-flash` logic over the [`KbdBus`] seam.
//!
//! Logs carry only the fixed texts below, optionally followed by a backlight index: never a
//! path, LED name, level, maximum or bus error.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use soos_kbd_backlight::{
    BacklightPath, KbdBus, KbdError, UPowerKbd, CONNECT_TIMEOUT_MS, MAX_BACKLIGHTS,
};

use crate::driver::{pattern_steps, step_position, Clock, Pattern, STOP_POLL_MS};
use crate::kbd_record::{
    delete_kbd_record, read_kbd_record, write_kbd_record, KbdRecord, KbdRecordEntry,
    KBD_RECORD_FILE_NAME, KBD_RECORD_MAX_AGE_S, KBD_RECORD_VERSION,
};
use crate::lifecycle::{
    ensure_state_dir, wall_clock_ms, Log, Options, DRIVER_JOIN_MS, DRIVER_START_LEAD_MS,
};
use crate::record::RecordError;
use crate::sdk::transport::later;

/// OpenRGB `DEVICE_TYPE_LAPTOP` (OpenRGB 1.0rc3 `RGBController.h:217`): a laptop controller
/// may write the same LED UPower exposes (Asus TUF). The only type that suppresses the
/// UPower blink (QK1 ruling); `DEVICE_TYPE_KEYBOARD` (5) never does, so no constant names it.
pub const OPENRGB_TYPE_LAPTOP: i32 = 19;
/// Never two `SetBrightness` starts closer than this on one backlight.
pub const KBD_MIN_WRITE_GAP_MS: u64 = 100;
/// A `SetBrightness` round trip longer than this is slow.
pub const KBD_SLOW_CALL_MS: u64 = 100;
/// This many consecutive slow writes switch a strobing backlight to the 1 Hz pulse.
pub const KBD_SLOW_STREAK: u32 = 3;
/// Bound of the whole keyboard restore (all backlights in parallel).
pub const KBD_RESTORE_DEADLINE_MS: u64 = 3_000;
/// Bound of `KbdActivation::start` on the loop thread (connect, enumerate, capture, record).
pub const KBD_START_DEADLINE_MS: u64 = 2_000;

/// INFO: zero handled backlights (the owner's host, every alarm).
pub const INFO_NO_KBD_BACKLIGHT: &str = "no keyboard backlight";
/// INFO: the bus or UPower is unavailable (no retry until the next live period).
pub const INFO_UPOWER_UNAVAILABLE: &str = "upower unavailable";
/// INFO: the UPower blink stopped because OpenRGB now drives a laptop-type device.
pub const INFO_KBD_LEFT_TO_OPENRGB_LAPTOP: &str = "keyboard backlight left to openrgb laptop";
/// INFO: a backlight not captured (followed by its index); never written.
pub const INFO_KBD_SKIPPED: &str = "keyboard backlight skipped";
/// INFO: a strobing backlight switched to the pulse after slow writes (followed by its
/// index).
pub const INFO_KBD_SLOW_PULSE: &str = "keyboard backlight slow: pulse";
/// INFO: a backlight dropped for this activation after a second failure (followed by its
/// index); still restored at the end.
pub const INFO_KBD_DROPPED: &str = "keyboard backlight dropped";
/// WARN: UPower refused a change (`Denied`; followed by the index).
pub const WARN_KBD_NOT_ALLOWED: &str = "keyboard backlight not allowed";
/// WARN: the restored level was not confirmed by the read back (followed by the index).
pub const WARN_KBD_RESTORE_UNVERIFIED: &str = "keyboard backlight restore unverified";
/// WARN: the durable record could not be written: the keyboard is not touched (C17).
pub const WARN_KBD_RECORD_NOT_WRITTEN: &str = "keyboard backlight record not written: not blinked";
/// WARN: an old or unusable record was deleted instead of replayed.
pub const WARN_KBD_RECORD_DROPPED: &str = "keyboard backlight record dropped";
/// INFO: a level was replayed from the record (followed by the index).
pub const INFO_KBD_REPLAYED: &str = "keyboard backlight replayed";
/// WARN: `probe kbd-flash` refused because a `lights-kbd.json` exists.
pub const WARN_KBD_RECORD_PRESENT: &str =
    "keyboard backlight record present: probe kbd-flash refused";

/// `probe kbd-list`: the bus answered but UPower did not (exit 1).
pub const PROBE_UPOWER_UNAVAILABLE: &str = "upower unavailable";
/// `probe kbd-list`: no system bus (exit 1).
pub const PROBE_BUS_UNAVAILABLE: &str = "system bus unavailable";
/// `probe kbd-list`: the behaviour line of a backlight that blinks.
pub const PROBE_LINE_BLINKS: &str = "  during the alarm: blinks with the lights rhythm";
/// `probe kbd-list`: the behaviour line when an OpenRGB laptop controller is driven (`auto`).
pub const PROBE_LINE_LEFT_TO_OPENRGB: &str =
    "  during the alarm: left to OpenRGB (an OpenRGB laptop controller is driven)";
/// `probe kbd-list`: the behaviour line of mode `off`.
pub const PROBE_LINE_DISABLED: &str = "  during the alarm: disabled (keyboard_backlight mode off)";
/// `probe kbd-list`: the level of a listed backlight could not be read.
pub const PROBE_UNREADABLE: &str = "unreadable";

/// The keyboard mode (`lights.toml` `[keyboard_backlight] mode`, `--keyboard-backlight`,
/// NixOS `services.soos.lights.keyboardBacklight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum KbdMode {
    /// Blink unless a running OpenRGB activation drives a laptop-type device (type 19).
    #[default]
    Auto,
    /// Always blink (even beside an OpenRGB laptop controller).
    On,
    /// Never blink (the bus is used only to replay an existing record).
    Off,
}

/// Whether the OpenRGB side of this activation drives a laptop controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenRgbLaptop {
    /// An OpenRGB activation is running and drives (not skips) a device of type 19.
    Driven,
    /// No OpenRGB activation (server absent, refused, unsupported, record not written), or
    /// one that drives no type-19 device (type-5 keyboards included).
    NotDriven,
}

/// `true` iff any driven device's type is [`OPENRGB_TYPE_LAPTOP`].
#[must_use]
pub fn drives_laptop(driven_types: &[i32]) -> bool {
    driven_types.contains(&OPENRGB_TYPE_LAPTOP)
}

/// `Auto` → `NotDriven`; `On` → always; `Off` → never.
#[must_use]
pub fn kbd_wanted(mode: KbdMode, openrgb: OpenRgbLaptop) -> bool {
    match mode {
        KbdMode::Auto => openrgb == OpenRgbLaptop::NotDriven,
        KbdMode::On => true,
        KbdMode::Off => false,
    }
}

/// The resolved mode: the CLI flag wins over `lights.toml`, else `Auto`.
#[must_use]
pub fn resolve_mode(cli: Option<KbdMode>, file: Option<KbdMode>) -> KbdMode {
    cli.or(file).unwrap_or_default()
}

/// The keyboard part of [`Options`].
#[derive(Debug, Clone, Default)]
pub struct KbdOptions {
    /// Resolved mode: `--keyboard-backlight` wins over `lights.toml`, else `Auto`.
    pub mode: KbdMode,
    /// `lights.toml` `[keyboard_backlight] pattern`, else `None` (strobe).
    pub pattern: Option<Pattern>,
    /// The bus socket; `None` disables the keyboard path entirely (no connection is ever
    /// opened). `cli.rs` sets `Some(SYSTEM_BUS_SOCKET)`; library tests set a fake bus or
    /// `None`.
    pub bus_socket: Option<PathBuf>,
}

/// One keyboard driver's job (its own connection to `socket`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbdDriverSpec {
    /// The bus socket.
    pub socket: PathBuf,
    /// The user (SASL `EXTERNAL`).
    pub uid: u32,
    /// The backlight.
    pub path: BacklightPath,
    /// Its maximum level (the "on" level).
    pub max: i32,
    /// Its index in the listing (logs only).
    pub index: usize,
    /// The pattern.
    pub pattern: Pattern,
    /// Reduced motion.
    pub reduced: bool,
    /// The step origin on the [`Clock`] scale.
    pub origin_ms: u64,
}

/// How a keyboard driver ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbdDriverOutcome {
    /// The stop flag was raised.
    Stopped,
    /// Dropped after a failed retry (INFO `keyboard backlight dropped`).
    Dropped,
    /// A write answered `Denied` (WARN `keyboard backlight not allowed`, no retry; the
    /// denied write changed nothing, and the backlight is still restored at the end).
    Denied,
}

/// A fixed log text followed by a backlight index.
fn with_index(text: &str, index: usize) -> String {
    format!("{text} {index}")
}

fn stopped(stop: &AtomicBool) -> bool {
    stop.load(Ordering::SeqCst)
}

/// The time left before `deadline` (zero once passed).
fn remaining(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// Runs one backlight until `stop`: at each step boundary of `steps` (or, when `None`, of
/// `driver::pattern_steps(spec.pattern, spec.reduced)`), the level of the current step
/// (max or 0) only when it differs from the last level written; never two write starts
/// closer than [`KBD_MIN_WRITE_GAP_MS`]; [`KBD_SLOW_STREAK`] round trips over
/// [`KBD_SLOW_CALL_MS`] (measured with `Instant`) switch a strobe to the pulse; one
/// reconnect and retry on an error, then dropped. `steps` is a test seam.
///
/// Every wait goes through `clock`, to the exact step boundary or gap end, in slices of at
/// most `STOP_POLL_MS`; the stop flag is checked after every sleep and before every call,
/// reconnect and retry (auditor constraints 18, 19).
#[must_use]
pub fn run_kbd_driver(
    spec: &KbdDriverSpec,
    steps: Option<&[(bool, u64)]>,
    clock: &dyn Clock,
    stop: &AtomicBool,
    log: &dyn Log,
) -> KbdDriverOutcome {
    let mut table: &[(bool, u64)] =
        steps.unwrap_or_else(|| pattern_steps(spec.pattern, spec.reduced));
    // Only the lights strobe downgrades; a pulse, steady or injected table never changes.
    let mut strobing = steps.is_none() && spec.pattern == Pattern::Strobe && !spec.reduced;
    let mut conn: Option<UPowerKbd> = None;
    let mut last_level: Option<i32> = None;
    let mut last_start: Option<u64> = None;
    let mut slow: u32 = 0;
    let mut retrying = false;
    loop {
        if stopped(stop) {
            return KbdDriverOutcome::Stopped;
        }
        let now = clock.now_ms();
        let poll = now.saturating_add(STOP_POLL_MS);
        let (target, next_event) = if table.is_empty() {
            (spec.max, poll)
        } else {
            let pos = step_position(table, spec.origin_ms, now);
            (if pos.on { spec.max } else { 0 }, pos.ends_at_ms)
        };
        if last_level == Some(target) {
            // Transitions only: wait for the next boundary (no keep-alive, no resend).
            clock.sleep_until_ms(next_event.min(poll));
            continue;
        }
        // The rate bound: the next start at least the gap (+1 ms for the millisecond
        // truncation of the clock) after the previous one.
        if let Some(earliest) = last_start.map(|t| t.saturating_add(KBD_MIN_WRITE_GAP_MS + 1)) {
            if now < earliest {
                clock.sleep_until_ms(earliest.min(poll));
                continue;
            }
        }
        let Some(bus) = conn.as_mut() else {
            match UPowerKbd::connect(
                &spec.socket,
                spec.uid,
                Duration::from_millis(CONNECT_TIMEOUT_MS),
            ) {
                Ok(c) => conn = Some(c),
                Err(_) if retrying => {
                    log.info(&with_index(INFO_KBD_DROPPED, spec.index));
                    return KbdDriverOutcome::Dropped;
                }
                Err(_) => retrying = true,
            }
            // Back to the top: the stop flag and the current step are checked again.
            continue;
        };
        let start = clock.now_ms();
        let began = Instant::now();
        let result = bus.set_brightness(&spec.path, target);
        let took = began.elapsed();
        last_start = Some(start);
        match result {
            Ok(()) => {
                last_level = Some(target);
                retrying = false;
                if took > Duration::from_millis(KBD_SLOW_CALL_MS) {
                    slow = slow.saturating_add(1);
                } else {
                    slow = 0;
                }
                if strobing && slow >= KBD_SLOW_STREAK {
                    // The same origin: only the table changes.
                    table = pattern_steps(Pattern::Pulse, false);
                    strobing = false;
                    log.info(&with_index(INFO_KBD_SLOW_PULSE, spec.index));
                }
            }
            Err(KbdError::Denied) => {
                log.warn(&with_index(WARN_KBD_NOT_ALLOWED, spec.index));
                return KbdDriverOutcome::Denied;
            }
            Err(_) if retrying => {
                log.info(&with_index(INFO_KBD_DROPPED, spec.index));
                return KbdDriverOutcome::Dropped;
            }
            Err(_) => {
                // One reconnect and one retry of the then-current level (after the gap).
                conn = None;
                retrying = true;
            }
        }
    }
}

/// The result of a keyboard restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KbdRestoreReport {
    /// Backlights restored and verified by a read back.
    pub restored: usize,
    /// Backlights left in the record (failed, unverified, denied).
    pub failed: usize,
    /// The record file was deleted (every entry restored and no entry kept).
    pub record_deleted: bool,
}

/// Restores one backlight over `bus`: read first (nothing to write when equal), else set the
/// target (clamped to `0..=max`) and read back; a mismatch gets one retry, then a WARN.
/// `Denied` keeps the entry with one WARN. `true` when restored and verified.
fn restore_one(
    bus: &mut dyn KbdBus,
    path: &BacklightPath,
    target: i32,
    max: i32,
    index: usize,
    log: &dyn Log,
) -> bool {
    let target = target.clamp(0, max.max(0));
    match bus.brightness(path) {
        Ok(v) if v == target => return true,
        Ok(_) => {}
        Err(_) => return false,
    }
    for _ in 0..2 {
        match bus.set_brightness(path, target) {
            Ok(()) => {}
            Err(KbdError::Denied) => {
                log.warn(&with_index(WARN_KBD_NOT_ALLOWED, index));
                return false;
            }
            Err(_) => return false,
        }
        match bus.brightness(path) {
            Ok(v) if v == target => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    log.warn(&with_index(WARN_KBD_RESTORE_UNVERIFIED, index));
    false
}

/// Waits (polling, bounded) for a driver thread to end; `true` when it ended (a panicked
/// driver counts as ended).
fn ended_by(handle: &JoinHandle<()>, deadline: Instant) -> bool {
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// One captured backlight of an activation.
struct KbdItem {
    index: usize,
    path: BacklightPath,
    max: i32,
    /// The level to restore (captured, or carried from a blink level).
    level: i32,
    driver: Option<JoinHandle<()>>,
}

/// A running keyboard blink.
pub struct KbdActivation {
    socket: PathBuf,
    uid: u32,
    state_dir: PathBuf,
    log: Arc<dyn Log>,
    stop: Arc<AtomicBool>,
    /// The record as written (handled backlights and kept entries).
    record: KbdRecord,
    items: Vec<KbdItem>,
    drivers: usize,
}

impl fmt::Debug for KbdActivation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KbdActivation")
            .field("backlights", &self.items.len())
            .field("drivers", &self.drivers)
            .finish_non_exhaustive()
    }
}

/// A backlight as captured at the start.
struct Captured {
    index: usize,
    path: BacklightPath,
    max: i32,
    level: i32,
}

/// Lists and captures every backlight (repeated paths skipped, the first kept); a backlight
/// whose capture fails, whose level is outside `0..=max`, or that the deadline did not
/// reach is skipped with an INFO and never written.
fn capture(
    bus: &mut dyn KbdBus,
    deadline: Instant,
    log: &dyn Log,
) -> Result<Vec<Captured>, KbdError> {
    let list = bus.backlights()?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (index, path) in list.into_iter().enumerate() {
        if !seen.insert(path.clone()) {
            continue;
        }
        if Instant::now() >= deadline {
            log.info(&with_index(INFO_KBD_SKIPPED, index));
            continue;
        }
        let read = bus
            .max_brightness(&path)
            .and_then(|max| bus.brightness(&path).map(|level| (max, level)));
        match read {
            Ok((max, level)) if (0..=max).contains(&level) => out.push(Captured {
                index,
                path,
                max,
                level,
            }),
            _ => log.info(&with_index(INFO_KBD_SKIPPED, index)),
        }
    }
    Ok(out)
}

/// Whether a record written at `written` is within [`KBD_RECORD_MAX_AGE_S`] of `now` (a date
/// that far in the future is not).
fn within_age(written: u64, now: u64) -> bool {
    let max = KBD_RECORD_MAX_AGE_S.saturating_mul(1000);
    now.saturating_sub(written) <= max && written.saturating_sub(now) <= max
}

/// Writes the activation record (§5.5 "Activation order", carry F3): an existing record
/// entry replaces the fresh level only when its path and `max` match, the record is within
/// the age bound, and the fresh level is 0 or `max`; entries not handled now are kept. A
/// refused or unparsable old record is never used. `None` when nothing could be written
/// (the keyboard is then not touched).
fn write_activation_record(
    dir: &Path,
    uid: u32,
    captured: &mut [Captured],
    now: u64,
) -> Option<KbdRecord> {
    if !ensure_state_dir(dir, uid) {
        return None;
    }
    let old = match read_kbd_record(dir, uid) {
        Ok(Some(r)) if within_age(r.written_unix_ms, now) => Some(r),
        _ => None,
    };
    let mut kept: Vec<KbdRecordEntry> = Vec::new();
    let mut older = false;
    if let Some(old) = &old {
        for e in &old.backlights {
            match captured.iter_mut().find(|c| c.path.as_str() == e.path) {
                Some(c) => {
                    if c.max == e.max && (c.level == 0 || c.level == c.max) {
                        c.level = e.level;
                        older = true;
                    }
                }
                None => {
                    kept.push(e.clone());
                    older = true;
                }
            }
        }
    }
    let mut backlights: Vec<KbdRecordEntry> = captured
        .iter()
        .map(|c| KbdRecordEntry {
            path: c.path.as_str().to_owned(),
            level: c.level,
            max: c.max,
        })
        .collect();
    backlights.extend(kept);
    if backlights.len() > MAX_BACKLIGHTS {
        return None;
    }
    // One date per record (the format has no per-entry date): carried or kept entries keep the
    // age of the record they came from, so the seven-day bound cannot be renewed by later
    // alarms; a backlight captured fresh beside them inherits that older date (documented in
    // `Docs/LIGHTS_CRATE.md` section 11).
    let written_unix_ms = match &old {
        Some(o) if older => o.written_unix_ms.min(now),
        _ => now,
    };
    let record = KbdRecord {
        v: KBD_RECORD_VERSION,
        written_unix_ms,
        backlights,
    };
    write_kbd_record(dir, uid, &record).ok()?;
    Some(record)
}

impl KbdActivation {
    /// The decision (§5.3), then connect, `backlights()`, capture (max, level), carry,
    /// the durable record, and one driver per captured backlight, all within
    /// [`KBD_START_DEADLINE_MS`]. `None` when nothing blinks (not wanted, no bus socket, bus
    /// or UPower unavailable, zero backlights, record not written).
    #[must_use]
    pub fn start(
        options: &Options,
        clock: Arc<dyn Clock>,
        log: Arc<dyn Log>,
        openrgb: OpenRgbLaptop,
    ) -> Option<Self> {
        if !kbd_wanted(options.kbd.mode, openrgb) {
            if options.kbd.mode == KbdMode::Auto && openrgb == OpenRgbLaptop::Driven {
                log.info(INFO_KBD_LEFT_TO_OPENRGB_LAPTOP);
            }
            return None;
        }
        let socket = options.kbd.bus_socket.clone()?;
        let deadline = later(Instant::now(), KBD_START_DEADLINE_MS);
        let mut bus = match UPowerKbd::connect(&socket, options.uid, remaining(deadline)) {
            Ok(b) => b,
            Err(_) => {
                log.info(INFO_UPOWER_UNAVAILABLE);
                return None;
            }
        };
        bus.set_deadline(Some(deadline));
        let mut captured = match capture(&mut bus, deadline, log.as_ref()) {
            Ok(c) => c,
            Err(_) => {
                log.info(INFO_UPOWER_UNAVAILABLE);
                return None;
            }
        };
        drop(bus);
        if captured.is_empty() {
            log.info(INFO_NO_KBD_BACKLIGHT);
            return None;
        }
        // C17: the record is durable before any driver thread exists.
        let record = options.state_dir.as_deref().and_then(|dir| {
            write_activation_record(dir, options.uid, &mut captured, wall_clock_ms())
        });
        let (Some(record), Some(state_dir)) = (record, options.state_dir.clone()) else {
            log.warn(WARN_KBD_RECORD_NOT_WRITTEN);
            return None;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let origin_ms = clock.now_ms().saturating_add(DRIVER_START_LEAD_MS);
        let pattern = options.kbd.pattern.unwrap_or(Pattern::Strobe);
        let mut items = Vec::new();
        let mut drivers = 0usize;
        for c in captured {
            let spec = KbdDriverSpec {
                socket: socket.clone(),
                uid: options.uid,
                path: c.path.clone(),
                max: c.max,
                index: c.index,
                pattern,
                reduced: options.reduce_motion,
                origin_ms,
            };
            let (clock, log, stop) = (Arc::clone(&clock), Arc::clone(&log), Arc::clone(&stop));
            let driver = thread::Builder::new()
                .name(format!("lights-kbd-{}", c.index))
                .spawn(move || {
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        run_kbd_driver(&spec, None, clock.as_ref(), &stop, log.as_ref())
                    }));
                })
                .ok();
            if driver.is_some() {
                drivers = drivers.saturating_add(1);
            }
            items.push(KbdItem {
                index: c.index,
                path: c.path,
                max: c.max,
                level: c.level,
                driver,
            });
        }
        Some(Self {
            socket,
            uid: options.uid,
            state_dir,
            log,
            stop,
            record,
            items,
            drivers,
        })
    }

    /// The number of driver threads started.
    #[must_use]
    pub fn backlight_count(&self) -> usize {
        self.drivers
    }

    /// Raises the stop flag of every driver (the restore is [`Self::deactivate`]).
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stops and joins every driver (bounded), restores every captured backlight in
    /// parallel within [`KBD_RESTORE_DEADLINE_MS`], and updates or deletes the record.
    #[must_use]
    pub fn deactivate(mut self) -> KbdRestoreReport {
        self.stop.store(true, Ordering::SeqCst);
        let mut items = std::mem::take(&mut self.items);
        let join_deadline = later(Instant::now(), DRIVER_JOIN_MS);
        for item in &mut items {
            // A driver still inside a call at the join deadline is awaited by its restore
            // thread, never written over.
            if let Some(h) = item.driver.take() {
                if ended_by(&h, join_deadline) {
                    let _ = h.join();
                } else {
                    item.driver = Some(h);
                }
            }
        }
        let deadline = later(Instant::now(), KBD_RESTORE_DEADLINE_MS);
        let (socket, uid, log) = (&self.socket, self.uid, self.log.as_ref());
        let results: Vec<(String, bool)> = thread::scope(|scope| {
            let handles: Vec<_> = items
                .into_iter()
                .map(|item| {
                    let path = item.path.as_str().to_owned();
                    let spawned = thread::Builder::new()
                        .name("lights-kbd-restore".to_owned())
                        .spawn_scoped(scope, move || {
                            if let Some(h) = item.driver {
                                if !ended_by(&h, deadline) {
                                    return false;
                                }
                                let _ = h.join();
                            }
                            let Ok(mut bus) = UPowerKbd::connect(
                                socket,
                                uid,
                                remaining(deadline).min(Duration::from_millis(CONNECT_TIMEOUT_MS)),
                            ) else {
                                return false;
                            };
                            bus.set_deadline(Some(deadline));
                            restore_one(&mut bus, &item.path, item.level, item.max, item.index, log)
                        })
                        .ok();
                    (path, spawned)
                })
                .collect();
            handles
                .into_iter()
                .map(|(path, h)| (path, h.is_some_and(|h| h.join().unwrap_or(false))))
                .collect()
        });
        settle_record(&self.state_dir, self.uid, &self.record, &results)
    }
}

impl Drop for KbdActivation {
    fn drop(&mut self) {
        // Defence in depth: a dropped activation never keeps blinking (the restore stays in
        // `deactivate`).
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// After a restore: removes the restored entries from the record (the only writer of the
/// file at this point) and deletes it when empty.
fn settle_record(
    dir: &Path,
    uid: u32,
    record: &KbdRecord,
    results: &[(String, bool)],
) -> KbdRestoreReport {
    let mut report = KbdRestoreReport::default();
    let mut restored: HashSet<&str> = HashSet::new();
    for (path, ok) in results {
        if *ok {
            report.restored = report.restored.saturating_add(1);
            restored.insert(path.as_str());
        } else {
            report.failed = report.failed.saturating_add(1);
        }
    }
    let left: Vec<KbdRecordEntry> = record
        .backlights
        .iter()
        .filter(|e| !restored.contains(e.path.as_str()))
        .cloned()
        .collect();
    if left.is_empty() {
        report.record_deleted = delete_kbd_record(dir).is_ok();
    } else if left.len() != record.backlights.len() {
        let rest = KbdRecord {
            backlights: left,
            ..record.clone()
        };
        let _ = write_kbd_record(dir, uid, &rest);
    }
    report
}

/// One replay attempt of `lights-kbd.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbdRecovery {
    /// No record (or no bus socket configured).
    NoRecord,
    /// Every entry was handled and the file deleted.
    Done,
    /// Entries remain for a later replay.
    Kept,
    /// Older than `KBD_RECORD_MAX_AGE_S` or unusable: deleted with a WARN.
    Dropped,
}

/// The per-service-run state of the replay (one `Denied` WARN per run).
#[derive(Debug, Clone, Default)]
pub struct KbdReplayState {
    denied_warned: bool,
}

/// What the replay does with one entry.
enum Replay {
    /// Handled (equal, replayed, `max` changed, or a user level): removed from the record.
    Drop,
    /// Kept for a later replay (UPower or the path unavailable, a failed or denied write).
    Keep,
}

/// One entry of the §5.5 replay table.
fn replay_entry(
    bus: &mut UPowerKbd,
    entry: &KbdRecordEntry,
    position: usize,
    log: &dyn Log,
    state: &mut KbdReplayState,
) -> Replay {
    let Ok(path) = BacklightPath::parse(&entry.path) else {
        return Replay::Drop;
    };
    let max = match bus.max_brightness(&path) {
        Ok(m) => m,
        Err(_) => return Replay::Keep,
    };
    if max != entry.max {
        return Replay::Drop;
    }
    let current = match bus.brightness(&path) {
        Ok(v) => v,
        Err(_) => return Replay::Keep,
    };
    if current == entry.level || (current != 0 && current != max) {
        return Replay::Drop;
    }
    match bus.set_brightness(&path, entry.level) {
        Ok(()) => {}
        Err(KbdError::Denied) => {
            if !state.denied_warned {
                log.warn(&with_index(WARN_KBD_NOT_ALLOWED, position));
                state.denied_warned = true;
            }
            return Replay::Keep;
        }
        Err(_) => return Replay::Keep,
    }
    match bus.brightness(&path) {
        Ok(v) if v == entry.level => {
            log.info(&with_index(INFO_KBD_REPLAYED, position));
            Replay::Drop
        }
        _ => Replay::Keep,
    }
}

/// Replays the record once under [`KBD_START_DEADLINE_MS`] (§5.5 "Replay" table).
#[must_use]
pub fn recover_kbd_record(
    options: &Options,
    now_unix_ms: u64,
    log: &dyn Log,
    state: &mut KbdReplayState,
) -> KbdRecovery {
    let (Some(socket), Some(dir)) = (
        options.kbd.bus_socket.as_deref(),
        options.state_dir.as_deref(),
    ) else {
        return KbdRecovery::NoRecord;
    };
    // The file is checked before any connect: no record, no connection.
    let record = match read_kbd_record(dir, options.uid) {
        Ok(None) => return KbdRecovery::NoRecord,
        Ok(Some(r)) => r,
        Err(RecordError::Io) => return KbdRecovery::Kept,
        Err(_) => {
            // Refused (link, owner, mode, size, content): never followed or trusted; only
            // the name is unlinked.
            log.warn(WARN_KBD_RECORD_DROPPED);
            let _ = delete_kbd_record(dir);
            return KbdRecovery::Dropped;
        }
    };
    if !within_age(record.written_unix_ms, now_unix_ms) {
        log.warn(WARN_KBD_RECORD_DROPPED);
        let _ = delete_kbd_record(dir);
        return KbdRecovery::Dropped;
    }
    let deadline = later(Instant::now(), KBD_START_DEADLINE_MS);
    let Ok(mut bus) = UPowerKbd::connect(socket, options.uid, remaining(deadline)) else {
        return KbdRecovery::Kept;
    };
    bus.set_deadline(Some(deadline));
    let mut keep = Vec::new();
    for (position, entry) in record.backlights.iter().enumerate() {
        if let Replay::Keep = replay_entry(&mut bus, entry, position, log, state) {
            keep.push(entry.clone());
        }
    }
    drop(bus);
    if keep.is_empty() {
        let _ = delete_kbd_record(dir);
        return KbdRecovery::Done;
    }
    if keep.len() != record.backlights.len() {
        let rest = KbdRecord {
            backlights: keep,
            ..record
        };
        let _ = write_kbd_record(dir, options.uid, &rest);
    }
    KbdRecovery::Kept
}

/// The behaviour line of `probe kbd-list`.
fn behaviour_line(mode: KbdMode, openrgb: OpenRgbLaptop) -> &'static str {
    match (mode, openrgb) {
        (KbdMode::Off, _) => PROBE_LINE_DISABLED,
        (KbdMode::Auto, OpenRgbLaptop::Driven) => PROBE_LINE_LEFT_TO_OPENRGB,
        _ => PROBE_LINE_BLINKS,
    }
}

/// The `probe kbd-list` lines and exit code over the seam: `upower unavailable` (1), or
/// `upower keyboard backlights: N`, then per backlight `kbd K: max M, level L (<suffix>)` and
/// its behaviour line (0). Writes nothing.
#[must_use]
pub fn probe_lines(
    bus: &mut dyn KbdBus,
    mode: KbdMode,
    openrgb: OpenRgbLaptop,
) -> (Vec<String>, i32) {
    let Ok(list) = bus.backlights() else {
        return (vec![PROBE_UPOWER_UNAVAILABLE.to_owned()], 1);
    };
    let mut lines = vec![format!("upower keyboard backlights: {}", list.len())];
    for (k, path) in list.iter().enumerate() {
        // The suffix passed `BacklightPath` validation ([A-Za-z0-9_]): no terminal escape.
        let read = bus
            .max_brightness(path)
            .and_then(|max| bus.brightness(path).map(|level| (max, level)));
        lines.push(match read {
            Ok((max, level)) => format!("kbd {k}: max {max}, level {level} ({})", path.suffix()),
            Err(_) => format!("kbd {k}: {PROBE_UNREADABLE} ({})", path.suffix()),
        });
        lines.push(behaviour_line(mode, openrgb).to_owned());
    }
    (lines, 0)
}

/// Why `flash_one` touched nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FlashError {
    /// A `lights-kbd.json` exists (exit 78).
    #[error("keyboard backlight record present")]
    RecordPresent,
    /// The index is not in the listing (exit 78).
    #[error("no such keyboard backlight")]
    BadIndex,
    /// The bus, UPower or the capture failed (exit 1).
    #[error("keyboard backlight unavailable")]
    Unavailable,
    /// The record could not be written (exit 1).
    #[error("keyboard backlight record not written")]
    RecordNotWritten,
}

/// Whether anything (even a refused file or a link) sits at the record name.
#[must_use]
pub fn kbd_record_present(state_dir: &Path) -> bool {
    match fs::symlink_metadata(state_dir.join(KBD_RECORD_FILE_NAME)) {
        Ok(_) => true,
        Err(e) => e.kind() != ErrorKind::NotFound,
    }
}

/// `probe kbd-flash` over the seam: the service path for backlight `index` (record before
/// the change, blink with `pattern`, else the `lights.toml` pattern, else strobe, for
/// `duration_ms` or until `stop`, verified restore, record deleted).
///
/// # Errors
/// [`FlashError`].
#[allow(
    clippy::too_many_arguments,
    reason = "The probe's one-backlight service path: seam, options, clock, log and the request"
)]
pub fn flash_one(
    bus: &mut dyn KbdBus,
    options: &Options,
    clock: &dyn Clock,
    log: &dyn Log,
    index: usize,
    pattern: Option<Pattern>,
    duration_ms: u64,
    stop: &AtomicBool,
) -> Result<KbdRestoreReport, FlashError> {
    let Some(dir) = options.state_dir.as_deref() else {
        return Err(FlashError::RecordNotWritten);
    };
    if kbd_record_present(dir) {
        log.warn(WARN_KBD_RECORD_PRESENT);
        return Err(FlashError::RecordPresent);
    }
    let Some(socket) = options.kbd.bus_socket.clone() else {
        return Err(FlashError::Unavailable);
    };
    let list = bus.backlights().map_err(|_| FlashError::Unavailable)?;
    let Some(path) = list.get(index).cloned() else {
        return Err(FlashError::BadIndex);
    };
    let max = bus
        .max_brightness(&path)
        .map_err(|_| FlashError::Unavailable)?;
    let level = bus.brightness(&path).map_err(|_| FlashError::Unavailable)?;
    if !(0..=max).contains(&level) {
        return Err(FlashError::Unavailable);
    }
    let record = KbdRecord {
        v: KBD_RECORD_VERSION,
        written_unix_ms: wall_clock_ms(),
        backlights: vec![KbdRecordEntry {
            path: path.as_str().to_owned(),
            level,
            max,
        }],
    };
    if !ensure_state_dir(dir, options.uid) || write_kbd_record(dir, options.uid, &record).is_err() {
        log.warn(WARN_KBD_RECORD_NOT_WRITTEN);
        return Err(FlashError::RecordNotWritten);
    }
    let spec = KbdDriverSpec {
        socket,
        uid: options.uid,
        path: path.clone(),
        max,
        index,
        pattern: pattern.or(options.kbd.pattern).unwrap_or(Pattern::Strobe),
        reduced: options.reduce_motion,
        origin_ms: clock.now_ms().saturating_add(DRIVER_START_LEAD_MS),
    };
    let driver_stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let driver = thread::Builder::new()
            .name(format!("lights-kbd-{index}"))
            .spawn_scoped(scope, || {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    run_kbd_driver(&spec, None, clock, &driver_stop, log)
                }));
            })
            .ok();
        let end = later(Instant::now(), duration_ms);
        while Instant::now() < end
            && !stopped(stop)
            && driver.as_ref().is_some_and(|h| !h.is_finished())
        {
            thread::sleep(remaining(end).min(Duration::from_millis(STOP_POLL_MS)));
        }
        driver_stop.store(true, Ordering::SeqCst);
        // The driver ends within one stop poll and one call; the restore never writes while
        // it may still be inside a call.
        if let Some(h) = driver {
            let _ = h.join();
        }
    });
    // A fresh connection under the restore deadline, as the service (C22): the listing
    // connection may have been idle for the whole flash (up to 600 s) and closed by the bus.
    let deadline = later(Instant::now(), KBD_RESTORE_DEADLINE_MS);
    let restored = match UPowerKbd::connect(&spec.socket, options.uid, remaining(deadline)) {
        Ok(mut fresh) => {
            fresh.set_deadline(Some(deadline));
            restore_one(&mut fresh, &path, level, max, index, log)
        }
        Err(_) => false,
    };
    let results = [(path.as_str().to_owned(), restored)];
    Ok(settle_record(dir, options.uid, &record, &results))
}
