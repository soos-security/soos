//! The main loop (spec §3.2): startup recovery, idle polling of the v2 alarm signal,
//! activation (snapshot, record before the first change, one driver per device),
//! deactivation (stop, join, restore in parallel, delete the record when all restored).

use std::fmt;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use soos_intruder::alarm_signal::read_alarm_signal;

use crate::driver::{
    choose_plan, effective_pattern, plan_after_custom_mode, plan_auto_saves, run_driver_checked,
    Clock, DriverSpec, Pattern, Plan,
};
use crate::overrides::{resolve_overrides, Overrides, WARN_OVERRIDE_AMBIGUOUS};
use crate::record::{
    delete_record, from_hex, identity_hash, match_record, read_record, replay_decision, snapshot,
    stable_hash, write_record, RecordDevice, RecordError, ReplayDecision, RestoreRecord,
    RECORD_VERSION, RESTORE_MAX_AGE_S, RESTORE_RETRY_MS,
};
use crate::sdk::codec::{
    encode_mode_record, encode_set_custom_mode, encode_update_leds, encode_update_mode,
    parse_mode_record, Controller, MODE_COLORS_PER_LED,
};
use crate::sdk::owner::{check_server_owner, OwnerError};
use crate::sdk::transport::{later, Connection, Endpoint, SdkError};

/// Poll period of the signal file while idle and while flashing.
pub const SIGNAL_POLL_MS: u64 = 250;
/// Bound of each driver join.
pub const DRIVER_JOIN_MS: u64 = 1000;
/// Overall bound of a restore.
pub const RESTORE_DEADLINE_MS: u64 = 5000;
/// The fixed log text of a skipped device (followed by its index only).
pub const LOG_DEVICE_SKIPPED: &str = "light device skipped";
/// The fixed WARN text of a listener owned by another uid.
pub const WARN_SERVER_NOT_OWNED: &str = "openrgb server not owned by the expected user";

/// The log sink: fixed texts and device indexes only, never names, serials or locations.
pub trait Log: Send + Sync {
    /// A WARN line.
    fn warn(&self, text: &str);
    /// An INFO line.
    fn info(&self, text: &str);
}

/// Production log: one line per call on stderr (journald).
#[derive(Debug, Clone, Copy, Default)]
pub struct StderrLog;

impl Log for StderrLog {
    fn warn(&self, text: &str) {
        let _ = writeln!(std::io::stderr().lock(), "soos-lights: WARN {text}");
    }

    fn info(&self, text: &str) {
        let _ = writeln!(std::io::stderr().lock(), "soos-lights: INFO {text}");
    }
}

/// WARN: no listener on an accepted address.
pub const WARN_SERVER_NOT_LISTENING: &str = "openrgb server not listening";
/// WARN: the listener table is too long (R-1: a busy host).
pub const WARN_SERVER_TABLE_TOO_LONG: &str = "openrgb listener table too long";
/// WARN: the listener table is malformed.
pub const WARN_SERVER_TABLE_MALFORMED: &str = "openrgb listener table malformed";
/// WARN: the listener table is unreadable.
pub const WARN_SERVER_TABLE_UNREADABLE: &str = "openrgb listener table unreadable";
/// WARN: connect, negotiation or listing failed.
pub const WARN_SERVER_UNAVAILABLE: &str = "openrgb server unavailable";
/// WARN: the negotiated protocol is below 3.
pub const WARN_PROTOCOL_UNSUPPORTED: &str = "openrgb protocol version unsupported";
/// WARN: the restore record could not be written (no device touched).
pub const WARN_RECORD_NOT_WRITTEN: &str = "lights restore record not written";
/// WARN: a device could not be restored (followed by its index when known).
pub const WARN_RESTORE_FAILED: &str = "light device restore failed";
/// WARN: the restored mode was not confirmed by the re-read (followed by its index).
pub const WARN_RESTORE_UNVERIFIED: &str = "light device restore unverified";
/// WARN: a restore record too old or dated in the future was dropped.
pub const WARN_RECORD_DROPPED: &str = "lights restore record dropped";
/// WARN: an unusable restore record was removed.
pub const WARN_RECORD_UNUSABLE: &str = "lights restore record unusable";
/// WARN: a panic was caught; the devices are restored and the service exits 1.
pub const WARN_INTERNAL_ERROR: &str = "lights internal error";
/// INFO: a device whose flash mode auto-saves is held steady (auditor constraint C11).
pub const INFO_AUTO_SAVE_STEADY: &str = "light device held steady (auto-saving mode)";

/// Everything the loop needs.
#[derive(Debug, Clone)]
pub struct Options {
    /// The server.
    pub endpoint: Endpoint,
    /// The uid every listener on the port must belong to.
    pub expected_server_uid: u32,
    /// Reduced motion.
    pub reduce_motion: bool,
    /// `$XDG_RUNTIME_DIR` (signal file and restore record).
    pub runtime_dir: PathBuf,
    /// The user (owner of the signal file, the record and the directory).
    pub uid: u32,
    /// The per-device overrides.
    pub overrides: Overrides,
    /// The `soos` state directory of the durable base copy (Part 3b §3b.3a), or `None`: no
    /// copy is read or written, so no base-off is ever sent.
    pub state_dir: Option<PathBuf>,
}

/// Why an activation touched nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActivationError {
    /// The listener-owner check refused the server.
    #[error("openrgb server refused")]
    ServerRefused,
    /// Connect, negotiation or listing failed.
    #[error("openrgb server unavailable")]
    ServerUnavailable,
    /// The negotiated version is below 3.
    #[error("openrgb protocol version unsupported")]
    UnsupportedProtocol,
    /// The restore record could not be written: no device was touched.
    #[error("lights restore record not written")]
    RecordWrite,
}

/// The wall clock in unix ms; `None` before the epoch.
fn now_unix_ms() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
}

fn with_index(text: &str, index: u32) -> String {
    format!("{text} {index}")
}

/// The owner check with its fixed WARN (auditor constraint C9).
fn owner_ok(options: &Options, log: &dyn Log) -> bool {
    match check_server_owner(options.endpoint.port, options.expected_server_uid) {
        Ok(()) => true,
        Err(e) => {
            log.warn(match e {
                OwnerError::NotOwned => WARN_SERVER_NOT_OWNED,
                OwnerError::NoListener => WARN_SERVER_NOT_LISTENING,
                OwnerError::TooLong => WARN_SERVER_TABLE_TOO_LONG,
                OwnerError::Malformed => WARN_SERVER_TABLE_MALFORMED,
                OwnerError::Io => WARN_SERVER_TABLE_UNREADABLE,
            });
            false
        }
    }
}

/// Connects and negotiates; the version must equal `expected` when given (C12).
fn open(
    endpoint: &Endpoint,
    expected: Option<u32>,
    limit: Option<Instant>,
) -> Result<(Connection, u32), SdkError> {
    let mut conn = Connection::connect_until(endpoint, limit)?;
    let version = conn.negotiate()?;
    if expected.is_some_and(|v| v != version) {
        return Err(SdkError::UnsupportedProtocol);
    }
    Ok((conn, version))
}

/// Reads every controller; a codec refusal of one device skips it (the stream stays in
/// sync); after a transport error, one reconnect (owner check plus negotiation) reads the
/// rest, else the devices already read are used (auditor constraints C5, C6).
fn read_controllers(
    options: &Options,
    conn: &mut Connection,
    protocol: u32,
    count: u32,
    log: &dyn Log,
) -> Vec<(u32, Controller)> {
    let mut out = Vec::new();
    let mut reconnected = false;
    let mut index = 0u32;
    while index < count {
        match conn.controller(index, protocol) {
            Ok(c) => {
                out.push((index, c));
                index = index.saturating_add(1);
            }
            Err(_) if !conn.is_broken() => {
                log.info(&with_index(LOG_DEVICE_SKIPPED, index));
                index = index.saturating_add(1);
            }
            Err(_) => {
                if reconnected || !owner_ok(options, log) {
                    break;
                }
                reconnected = true;
                match open(&options.endpoint, Some(protocol), None) {
                    Ok((c, _)) => *conn = c,
                    Err(_) => break,
                }
            }
        }
    }
    out
}

/// Every controller of a fresh enumeration on `conn` (no reconnect).
fn enumerate(conn: &mut Connection, protocol: u32) -> Result<Vec<(u32, Controller)>, SdkError> {
    let count = conn.controller_count()?;
    let mut out = Vec::new();
    for index in 0..count {
        match conn.controller(index, protocol) {
            Ok(c) => out.push((index, c)),
            Err(_) if !conn.is_broken() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------------------

/// The outcome of one device restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restore {
    /// Restored and verified, or already in its snapshot state.
    Restored,
    /// The device is gone (or its identity is ambiguous): nothing to restore.
    Vanished,
    /// Not restored: kept in the record.
    Failed,
}

/// Whether a device already shows its snapshot: the active mode index and record, and the
/// colours when that mode is per-LED.
fn shows_snapshot(c: &Controller, snap: &RecordDevice, protocol: u32) -> bool {
    let Some(mode) = c.modes.get(c.active_mode) else {
        return false;
    };
    let same_mode = u32::try_from(c.active_mode).ok() == Some(snap.mode_index)
        && encode_mode_record(mode, protocol)
            .is_ok_and(|bytes| crate::record::to_hex(&bytes) == snap.mode);
    same_mode && (mode.color_mode != MODE_COLORS_PER_LED || c.colors == snap.colors)
}

/// Finds the snapshot's device on `conn`: the index hint first, verified by the full
/// identity; else an enumeration matched by [`match_record`] (auditor constraint C14).
fn locate(
    conn: &mut Connection,
    protocol: u32,
    hint: Option<u32>,
    all: &[RecordDevice],
    pos: usize,
) -> Result<Option<(u32, Controller)>, SdkError> {
    let snap = all.get(pos).ok_or(SdkError::Unexpected)?;
    if let Some(index) = hint {
        match conn.controller(index, protocol) {
            Ok(c) if identity_hash(&c) == snap.id => return Ok(Some((index, c))),
            Ok(_) => {}
            Err(_) if !conn.is_broken() => {}
            Err(e) => return Err(e),
        }
    }
    let current = enumerate(conn, protocol)?;
    let found = match_record(all, &current)
        .into_iter()
        .find(|(p, _)| *p == pos)
        .and_then(|(_, index)| current.into_iter().find(|(i, _)| *i == index));
    Ok(found)
}

/// Restores one device (spec §3.5 "Restore per device", auditor constraints C12 to C14):
/// locate it by identity, skip it when it already shows its snapshot, check the stored mode
/// against the device as read (index in range, record parses, same name, colours fit), then
/// `UPDATEMODE`, `UPDATELEDS` for a per-LED mode, and a re-read; one retry, then a WARN.
fn restore_device(
    endpoint: &Endpoint,
    protocol: u32,
    hint: Option<u32>,
    all: &[RecordDevice],
    pos: usize,
    limit: Instant,
    log: &dyn Log,
) -> Restore {
    let Some(snap) = all.get(pos) else {
        return Restore::Failed;
    };
    let Ok((mut conn, _)) = open(endpoint, Some(protocol), Some(limit)) else {
        return Restore::Failed;
    };
    let (index, current) = match locate(&mut conn, protocol, hint, all, pos) {
        Ok(Some(found)) => found,
        Ok(None) => return Restore::Vanished,
        Err(_) => return Restore::Failed,
    };
    if shows_snapshot(&current, snap, protocol) {
        return Restore::Restored;
    }
    let identity = identity_hash(&current);
    let Some(mode_index) = usize::try_from(snap.mode_index)
        .ok()
        .filter(|i| *i < current.modes.len())
    else {
        return Restore::Failed;
    };
    let Some(mode) = from_hex(&snap.mode).and_then(|raw| parse_mode_record(&raw, protocol).ok())
    else {
        return Restore::Failed;
    };
    if current.modes.get(mode_index).map(|m| &m.name) != Some(&mode.name) {
        return Restore::Failed;
    }
    let per_led = mode.color_mode == MODE_COLORS_PER_LED;
    if per_led && snap.colors.len() != current.leds.len() {
        return Restore::Failed;
    }
    let Ok(wire_index) = i32::try_from(mode_index) else {
        return Restore::Failed;
    };
    let Ok(mode_packet) = encode_update_mode(index, wire_index, &mode, protocol) else {
        return Restore::Failed;
    };
    let leds_packet = if per_led {
        match encode_update_leds(index, &snap.colors) {
            Ok(p) => Some(p),
            Err(_) => return Restore::Failed,
        }
    } else {
        None
    };
    for _ in 0..2 {
        if conn.send(&mode_packet).is_err() {
            return Restore::Failed;
        }
        if let Some(p) = &leds_packet {
            if conn.send(p).is_err() {
                return Restore::Failed;
            }
        }
        match conn.controller(index, protocol) {
            Ok(c) if identity_hash(&c) == identity && c.active_mode == mode_index => {
                return Restore::Restored;
            }
            Ok(_) => {}
            Err(_) => return Restore::Failed,
        }
    }
    log.warn(&with_index(WARN_RESTORE_UNVERIFIED, index));
    Restore::Failed
}

/// A device to restore: its index hint and the driver to wait for first.
struct RestoreItem {
    hint: Option<u32>,
    driver: Option<Worker>,
}

/// Restores every record device in parallel scoped threads, all I/O clipped to `deadline`;
/// a device whose driver has not ended by then is not touched (auditor constraints C19,
/// C20). Every thread is bounded by the deadline (connect, reads and writes are clipped to
/// it), so the scope ends right after it.
fn restore_all(
    endpoint: &Endpoint,
    protocol: u32,
    all: &[RecordDevice],
    items: Vec<RestoreItem>,
    deadline: Instant,
    log: &dyn Log,
) -> Vec<Restore> {
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .into_iter()
            .enumerate()
            .map(|(pos, item)| {
                let spawned = thread::Builder::new()
                    .name("lights-restore".to_owned())
                    .spawn_scoped(scope, move || {
                        if let Some(worker) = item.driver {
                            if !worker.wait(deadline) {
                                return Restore::Failed;
                            }
                        }
                        restore_device(endpoint, protocol, item.hint, all, pos, deadline, log)
                    });
                spawned.ok()
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.map_or(Restore::Failed, |h| h.join().unwrap_or(Restore::Failed)))
            .collect()
    })
}

/// Records the outcome of a restore pass: deletes the record when nothing is left, else
/// rewrites it with only the unresolved devices (auditor constraint C26a).
fn settle(
    options: &Options,
    template: &RestoreRecord,
    results: &[Restore],
    log: &dyn Log,
) -> RestoreReport {
    let mut report = RestoreReport::default();
    let mut unresolved = Vec::new();
    for (device, result) in template.devices.iter().zip(results) {
        match result {
            Restore::Restored => report.restored = report.restored.saturating_add(1),
            Restore::Vanished => {}
            Restore::Failed => {
                report.failed = report.failed.saturating_add(1);
                unresolved.push(device.clone());
            }
        }
    }
    if unresolved.is_empty() {
        report.record_deleted = delete_record(&options.runtime_dir).is_ok();
    } else {
        log.warn(WARN_RESTORE_FAILED);
        if unresolved.len() < template.devices.len() {
            let kept = RestoreRecord {
                devices: unresolved,
                ..template.clone()
            };
            let _ = write_record(&options.runtime_dir, options.uid, &kept);
        }
    }
    report
}

// ---------------------------------------------------------------------------------------
// Activation
// ---------------------------------------------------------------------------------------

/// One driver thread.
struct Worker {
    handle: JoinHandle<()>,
}

/// Poll period of the bounded driver waits.
const JOIN_POLL_MS: u64 = 10;

impl Worker {
    /// Waits (bounded) for the driver to end; `true` when it ended (a panicked driver counts
    /// as ended).
    fn ended_by(&self, deadline: Instant) -> bool {
        while !self.handle.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(JOIN_POLL_MS));
        }
        true
    }

    /// Waits for the driver until `deadline`, then joins it; `false` when it is still running.
    fn wait(self, deadline: Instant) -> bool {
        if !self.ended_by(deadline) {
            return false;
        }
        let _ = self.handle.join();
        true
    }
}

/// A running flash.
pub struct Activation {
    drivers: usize,
    options: Options,
    protocol: u32,
    log: Arc<dyn Log>,
    stop: Arc<AtomicBool>,
    /// The record as written: every device to restore, in order.
    record: RestoreRecord,
    /// Per record device: its index hint and its driver, if any.
    items: Vec<RestoreItem>,
}

impl fmt::Debug for Activation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Activation")
            .field("drivers", &self.drivers)
            .field("protocol", &self.protocol)
            .field("devices", &self.record.devices.len())
            .finish_non_exhaustive()
    }
}

/// The result of a restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RestoreReport {
    /// Devices restored and verified by a re-read.
    pub restored: usize,
    /// Devices whose restore failed.
    pub failed: usize,
    /// The record was deleted (every device restored).
    pub record_deleted: bool,
}

impl Activation {
    /// The number of driver threads started.
    #[must_use]
    pub fn device_count(&self) -> usize {
        self.drivers
    }

    /// Stops and joins every driver (bounded), restores every snapshotted device (dropped
    /// ones included) in parallel within [`RESTORE_DEADLINE_MS`], and deletes the record when
    /// all restored.
    #[must_use]
    pub fn deactivate(self) -> RestoreReport {
        self.stop.store(true, Ordering::SeqCst);
        let join_deadline = later(Instant::now(), DRIVER_JOIN_MS);
        let mut items = self.items;
        for item in &mut items {
            // Join the drivers that end within DRIVER_JOIN_MS; a later one is awaited inside
            // its device's restore thread, never written over (C19).
            if let Some(worker) = item.driver.take() {
                if worker.ended_by(join_deadline) {
                    let _ = worker.wait(join_deadline);
                } else {
                    item.driver = Some(worker);
                }
            }
        }
        let deadline = later(Instant::now(), RESTORE_DEADLINE_MS);
        let results = if owner_ok(&self.options, self.log.as_ref()) {
            restore_all(
                &self.options.endpoint,
                self.protocol,
                &self.record.devices,
                items,
                deadline,
                self.log.as_ref(),
            )
        } else {
            vec![Restore::Failed; self.record.devices.len()]
        };
        settle(&self.options, &self.record, &results, self.log.as_ref())
    }
}

/// A device found at activation.
struct Found {
    index: u32,
    /// The full identity hash of the device as read (each driver re-checks it).
    identity: String,
    plan: Plan,
    override_pattern: Option<Pattern>,
}

/// Which devices an activation drives: all of them (the service), or one with a forced
/// pattern (`soos-lights probe flash`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Every device of the server.
    All,
    /// One device index, with this pattern (still subject to the auto-save rule, C11).
    One(u32, Pattern),
}

/// Starts a flash: owner check, connect, negotiate, list, snapshot, write the record, spawn
/// one driver per usable device.
///
/// # Errors
/// [`ActivationError`].
pub fn activate(
    options: &Options,
    clock: Arc<dyn Clock>,
    log: Arc<dyn Log>,
) -> Result<Activation, ActivationError> {
    activate_scoped(options, &clock, &log, Scope::All)
}

/// [`activate`] restricted to a [`Scope`].
pub(crate) fn activate_scoped(
    options: &Options,
    clock: &Arc<dyn Clock>,
    log: &Arc<dyn Log>,
    scope: Scope,
) -> Result<Activation, ActivationError> {
    if !owner_ok(options, log.as_ref()) {
        return Err(ActivationError::ServerRefused);
    }
    let (mut conn, protocol) = match open(&options.endpoint, None, None) {
        Ok(opened) => opened,
        Err(SdkError::UnsupportedProtocol) => {
            log.warn(WARN_PROTOCOL_UNSUPPORTED);
            return Err(ActivationError::UnsupportedProtocol);
        }
        Err(_) => {
            log.warn(WARN_SERVER_UNAVAILABLE);
            return Err(ActivationError::ServerUnavailable);
        }
    };
    let Ok(count) = conn.controller_count() else {
        log.warn(WARN_SERVER_UNAVAILABLE);
        return Err(ActivationError::ServerUnavailable);
    };
    let mut listed = read_controllers(options, &mut conn, protocol, count, log.as_ref());
    if let Scope::One(only, _) = scope {
        listed.retain(|(i, _)| *i == only);
    }

    // Overrides by the location-free hash, unique among the connected devices.
    let stable_ids: Vec<String> = listed.iter().map(|(_, c)| stable_hash(c)).collect();
    let resolution = resolve_overrides(&options.overrides, &stable_ids);
    if resolution.ambiguous {
        log.warn(WARN_OVERRIDE_AMBIGUOUS);
    }

    let mut found: Vec<Found> = Vec::new();
    let mut snapshots: Vec<RecordDevice> = Vec::new();
    let mut usable: Vec<(u32, Controller)> = Vec::new();
    for (k, (index, c)) in listed.into_iter().enumerate() {
        let plan = choose_plan(&c);
        let snap = snapshot(&c, protocol);
        match (&plan, snap) {
            (Plan::Skip, _) | (_, Err(_)) => log.info(&with_index(LOG_DEVICE_SKIPPED, index)),
            (_, Ok(snap)) => {
                let override_pattern = match scope {
                    Scope::One(_, pattern) => Some(pattern),
                    Scope::All => resolution.patterns.get(k).copied().flatten(),
                };
                found.push(Found {
                    index,
                    identity: identity_hash(&c),
                    plan,
                    override_pattern,
                });
                snapshots.push(snap);
                usable.push((index, c));
            }
        }
    }

    // A kept record (a failed earlier restore) is carried forward: its entries replace the
    // fresh snapshots of the same devices, and its other entries stay (C26b).
    let now = now_unix_ms().unwrap_or(0);
    let mut written_unix_ms = now;
    let mut hints: Vec<Option<u32>> = found.iter().map(|f| Some(f.index)).collect();
    if let Ok(Some(kept)) = read_record(&options.runtime_dir, options.uid) {
        let fits = kept.port == options.endpoint.port
            && replay_decision(&kept, now, options.endpoint.port, protocol)
                == ReplayDecision::Replay;
        if fits {
            let pairs = match_record(&kept.devices, &usable);
            for (pos, old) in kept.devices.iter().enumerate() {
                match pairs.iter().find(|(p, _)| *p == pos) {
                    Some((_, index)) => {
                        if let Some(k) = found.iter().position(|f| f.index == *index) {
                            if let Some(slot) = snapshots.get_mut(k) {
                                *slot = old.clone();
                            }
                        }
                    }
                    None => {
                        snapshots.push(old.clone());
                        hints.push(None);
                    }
                }
            }
            written_unix_ms = kept.written_unix_ms.min(now);
        }
    }

    let record = RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms,
        port: options.endpoint.port,
        protocol,
        devices: snapshots,
    };
    if write_record(&options.runtime_dir, options.uid, &record).is_err() {
        log.warn(WARN_RECORD_NOT_WRITTEN);
        return Err(ActivationError::RecordWrite);
    }

    // The custom-mode path, after the record (C17): one SETCUSTOMMODE, one re-read.
    for f in &mut found {
        if f.plan != Plan::CustomMode {
            continue;
        }
        let reread = conn
            .send(&encode_set_custom_mode(f.index))
            .and_then(|()| conn.controller(f.index, protocol));
        f.plan = match reread {
            Ok(c) => plan_after_custom_mode(&c),
            Err(_) => Plan::Skip,
        };
        if f.plan == Plan::Skip {
            log.info(&with_index(LOG_DEVICE_SKIPPED, f.index));
        }
    }
    drop(conn);

    let stop = Arc::new(AtomicBool::new(false));
    let origin_ms = clock.now_ms();
    let mut items: Vec<RestoreItem> = hints
        .into_iter()
        .map(|hint| RestoreItem { hint, driver: None })
        .collect();
    let mut drivers = 0usize;
    for (k, f) in found.into_iter().enumerate() {
        let Some(pattern) = effective_pattern(&f.plan, f.override_pattern) else {
            continue;
        };
        if plan_auto_saves(&f.plan) {
            log.info(&with_index(INFO_AUTO_SAVE_STEADY, f.index));
        }
        let spec = DriverSpec {
            endpoint: options.endpoint,
            device_index: f.index,
            protocol,
            plan: f.plan,
            pattern,
            reduced: options.reduce_motion,
            origin_ms,
        };
        let (clock, stop, identity) = (Arc::clone(clock), Arc::clone(&stop), f.identity);
        let spawned = thread::Builder::new()
            .name(format!("lights-driver-{}", f.index))
            .spawn(move || {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    run_driver_checked(&spec, Some(&identity), clock.as_ref(), &stop)
                }));
            });
        if let (Ok(handle), Some(item)) = (spawned, items.get_mut(k)) {
            item.driver = Some(Worker { handle });
            drivers = drivers.saturating_add(1);
        }
    }
    Ok(Activation {
        drivers,
        options: options.clone(),
        protocol,
        log: Arc::clone(log),
        stop,
        record,
        items,
    })
}

// ---------------------------------------------------------------------------------------
// Recovery and the loop
// ---------------------------------------------------------------------------------------

/// One startup recovery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    /// No record.
    NoRecord,
    /// Replayed (or nothing to change) and deleted.
    Restored,
    /// Kept for a later retry (failed restore, server down, other protocol).
    Kept,
    /// Older than `RESTORE_MAX_AGE_S`: deleted with a WARN.
    Dropped,
}

/// Replays the record once if it exists and may be replayed.
#[must_use]
pub fn recover_once(options: &Options, now_unix_ms: u64, log: &dyn Log) -> RecoveryOutcome {
    let record = match read_record(&options.runtime_dir, options.uid) {
        Ok(None) => return RecoveryOutcome::NoRecord,
        Ok(Some(r)) => r,
        Err(RecordError::Io) => return RecoveryOutcome::Kept,
        Err(_) => {
            log.warn(WARN_RECORD_UNUSABLE);
            let _ = delete_record(&options.runtime_dir);
            return RecoveryOutcome::Dropped;
        }
    };
    if replay_decision(&record, now_unix_ms, record.port, record.protocol) == ReplayDecision::Drop {
        log.warn(WARN_RECORD_DROPPED);
        let _ = delete_record(&options.runtime_dir);
        return RecoveryOutcome::Dropped;
    }
    if record.port != options.endpoint.port {
        return RecoveryOutcome::Kept;
    }
    if !owner_ok(options, log) {
        return RecoveryOutcome::Kept;
    }
    let Ok((mut conn, protocol)) = open(&options.endpoint, None, None) else {
        return RecoveryOutcome::Kept;
    };
    if replay_decision(&record, now_unix_ms, options.endpoint.port, protocol)
        != ReplayDecision::Replay
    {
        return RecoveryOutcome::Kept;
    }
    let Ok(current) = enumerate(&mut conn, protocol) else {
        return RecoveryOutcome::Kept;
    };
    drop(conn);
    let pairs = match_record(&record.devices, &current);
    let mut items = Vec::new();
    let mut vanished = Vec::new();
    for pos in 0..record.devices.len() {
        let hint = pairs.iter().find(|(p, _)| *p == pos).map(|(_, i)| *i);
        vanished.push(hint.is_none());
        items.push(RestoreItem { hint, driver: None });
    }
    let deadline = later(Instant::now(), RESTORE_DEADLINE_MS);
    let mut results = restore_all(
        &options.endpoint,
        protocol,
        &record.devices,
        items,
        deadline,
        log,
    );
    for (r, gone) in results.iter_mut().zip(vanished) {
        if gone {
            *r = Restore::Vanished;
        }
    }
    let report = settle(options, &record, &results, log);
    if report.failed == 0 {
        RecoveryOutcome::Restored
    } else {
        RecoveryOutcome::Kept
    }
}

/// The state of a kept record while idle (auditor constraint C25).
struct Pending {
    /// When the retries of this record started (monotonic bound of `RESTORE_MAX_AGE_S`).
    since: Instant,
    /// The next retry.
    next: Instant,
}

impl Pending {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            next: later(now, RESTORE_RETRY_MS),
        }
    }
}

/// Updates the pending state after a recovery attempt.
fn after_recovery(outcome: RecoveryOutcome, pending: &mut Option<Pending>, now: Instant) {
    match outcome {
        RecoveryOutcome::Kept => {
            let since = pending.as_ref().map_or(now, |p| p.since);
            *pending = Some(Pending {
                since,
                next: later(now, RESTORE_RETRY_MS),
            });
        }
        RecoveryOutcome::NoRecord | RecoveryOutcome::Restored | RecoveryOutcome::Dropped => {
            *pending = None;
        }
    }
}

/// Whether the alarm signal is live now (the v2 rule; a clock before the epoch is not live).
fn signal_live(options: &Options) -> bool {
    now_unix_ms().is_some_and(|now| {
        read_alarm_signal(&options.runtime_dir, options.uid).is_some_and(|s| s.is_live(now))
    })
}

/// The service loop (spec §3.2) with the activation kept outside, so the panic path of
/// [`run`] can restore it.
fn run_loop(
    options: &Options,
    clock: &Arc<dyn Clock>,
    stop: &AtomicBool,
    log: &Arc<dyn Log>,
    active: &mut Option<Activation>,
) -> i32 {
    let mut pending: Option<Pending> = None;
    let mut blocked = false;
    let mut next_activation: Option<Instant> = None;
    if !stop.load(Ordering::SeqCst) {
        let outcome = recover_once(options, now_unix_ms().unwrap_or(0), log.as_ref());
        after_recovery(outcome, &mut pending, Instant::now());
    }
    loop {
        if stop.load(Ordering::SeqCst) {
            if let Some(a) = active.take() {
                let _ = a.deactivate();
            }
            return 0;
        }
        let now = Instant::now();
        if signal_live(options) {
            let due = next_activation.is_none_or(|t| now >= t);
            if active.is_none() && !blocked && due {
                match activate_scoped(options, clock, log, Scope::All) {
                    Ok(a) => {
                        *active = Some(a);
                        pending = None;
                        next_activation = None;
                    }
                    // Fail-off until the next activation (spec §3.3 "Version").
                    Err(ActivationError::ServerRefused | ActivationError::UnsupportedProtocol) => {
                        blocked = true;
                    }
                    Err(ActivationError::ServerUnavailable | ActivationError::RecordWrite) => {
                        next_activation = Some(later(now, RESTORE_RETRY_MS));
                    }
                }
                continue;
            }
        } else {
            blocked = false;
            next_activation = None;
            if let Some(a) = active.take() {
                if !a.deactivate().record_deleted {
                    pending = Some(Pending::new(Instant::now()));
                }
            }
        }
        if active.is_none() {
            let retry = pending.as_ref().map(|p| (p.next, p.since));
            if let Some((next, since)) = retry {
                let max_age = Duration::from_secs(RESTORE_MAX_AGE_S);
                if now.saturating_duration_since(since) > max_age {
                    pending = None;
                } else if now >= next {
                    let outcome = recover_once(options, now_unix_ms().unwrap_or(0), log.as_ref());
                    after_recovery(outcome, &mut pending, Instant::now());
                }
            }
        }
        thread::sleep(Duration::from_millis(SIGNAL_POLL_MS));
    }
}

/// The service loop until `stop`; returns the exit code (0 on a stop, 1 on an unrecoverable
/// error after the restore).
#[must_use]
pub fn run(
    options: &Options,
    clock: Arc<dyn Clock>,
    stop: Arc<AtomicBool>,
    log: Arc<dyn Log>,
) -> i32 {
    let mut active: Option<Activation> = None;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_loop(options, &clock, &stop, &log, &mut active)
    }));
    match outcome {
        Ok(code) => code,
        Err(_) => {
            log.warn(WARN_INTERNAL_ERROR);
            if let Some(a) = active.take() {
                let _ = catch_unwind(AssertUnwindSafe(|| a.deactivate()));
            }
            1
        }
    }
}

/// Registers SIGTERM and SIGINT to raise `stop` (`signal_hook::flag`).
///
/// # Errors
/// The registration error.
pub fn install_signal_flag(stop: &Arc<AtomicBool>) -> std::io::Result<()> {
    signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(stop))?;
    signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(stop))?;
    Ok(())
}
