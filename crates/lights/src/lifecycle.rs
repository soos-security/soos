//! The main loop (spec §3.2): startup recovery, idle polling of the v2 alarm signal,
//! activation (snapshot, record before the first change, the durable base copy and the
//! base-off of saving bases (Part 3b), one driver per device), deactivation (stop, join,
//! restore in parallel, delete the record when all restored, forget the restored bases).

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, DirBuilder};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::DirBuilderExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use soos_intruder::alarm_signal::read_alarm_signal;

use crate::after::{snapshot_for_restore, AfterState};
use crate::base::{base_off, BaseOff, BASE_COPY_FILE_NAME, BASE_OFF_SETTLE_MS};
use crate::driver::{
    auto_saves, choose_plan, effective_pattern, plan_after_custom_mode, plan_auto_saves,
    run_driver_checked, Clock, DriverSpec, Pattern, Plan,
};
use crate::kbd::{
    recover_kbd_record, KbdActivation, KbdMode, KbdRecovery, KbdReplayState, KbdRestoreReport,
    OpenRgbLaptop, INFO_KBD_LEFT_TO_OPENRGB_LAPTOP,
};
use crate::overrides::{resolve_overrides, Overrides, WARN_OVERRIDE_AMBIGUOUS};
use crate::record::{
    check_owned_dir, delete_record, delete_record_file, from_hex, identity_hash, match_record,
    read_record, read_record_file, replay_decision, stable_hash, write_record, write_record_file,
    RecordDevice, RecordError, ReplayDecision, RestoreRecord, RECORD_VERSION, RESTORE_MAX_AGE_S,
    RESTORE_RETRY_MS,
};
use crate::sdk::codec::{
    encode_mode_record, encode_set_custom_mode, encode_update_leds, encode_update_mode,
    parse_mode_record, Controller, MAX_CONTROLLERS, MODE_COLORS_MODE_SPECIFIC, MODE_COLORS_PER_LED,
};
use crate::sdk::owner::{check_server_owner, OwnerError};
use crate::sdk::transport::{later, Connection, Endpoint, SdkError};

/// Poll period of the signal file while idle and while flashing.
pub const SIGNAL_POLL_MS: u64 = 250;
/// Bound of each driver join.
pub const DRIVER_JOIN_MS: u64 = 1000;
/// Overall bound of a restore.
pub const RESTORE_DEADLINE_MS: u64 = 5000;
/// The shared driver origin is set this far ahead of the spawn, which makes it very likely (not
/// guaranteed: a slow host or server can take longer) that every driver has finished its
/// connection setup (connect, negotiate, re-read) before the first step boundary. A ready
/// driver sends step 0 at once and its later frames land on the shared grid; a late one joins
/// at the current step (Part 3b, C3b-22; without the lead the first frame of each device was
/// late by its setup time and the shared grid looked shifted against it).
pub const DRIVER_START_LEAD_MS: u64 = 25;
/// The longest delay between two idle replays of the base copy: the delay starts at
/// `RESTORE_RETRY_MS` and doubles after each replay that leaves entries (server down, device
/// absent, refused copy), up to this cap (candid review of Part 3b, finding 2).
pub const COPY_RETRY_MAX_MS: u64 = 300_000;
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
/// WARN: the durable base copy could not be written, so no base is set to black in this
/// activation (Part 3b §3b.3a).
pub const WARN_BASE_COPY_NOT_WRITTEN: &str = "light base copy not written: base-off skipped";
/// WARN: the durable base copy or its directory is refused (link, owner, mode, size,
/// content); it is left as it is (logged once per unchanged refusal).
pub const WARN_BASE_COPY_REFUSED: &str = "light base copy refused";
/// INFO: a base-off write failed (followed by the device index); the device still strobes
/// and is restored.
pub const INFO_BASE_OFF_FAILED: &str = "light base-off failed";
/// INFO: the device list changed before the base-off: no base is set to black in this
/// activation (the indexes may name other devices).
pub const INFO_BASE_OFF_LIST_UPDATED: &str = "light base-off skipped: device list updated";
/// INFO: the confirm round trip after the base-off failed: the settle is skipped.
pub const INFO_BASE_OFF_CONFIRM_FAILED: &str = "light base-off confirm failed";
/// INFO: a saving base was written back from the durable copy (followed by the index).
pub const INFO_SAVING_BASE_REPLAYED: &str = "light saving base replayed";
/// INFO: a device whose lighting OpenRGB cannot read goes to white after the alarm
/// (followed by its index).
pub const INFO_UNREADABLE_WHITE: &str = "light lighting unreadable: white after the alarm";
/// WARN: a device whose lighting OpenRGB cannot read has no non-saving per-LED mode: it is
/// left dark after the alarm (followed by its index).
pub const WARN_UNREADABLE_LEFT_DARK: &str =
    "light lighting unreadable, no non-saving per-LED mode: left dark";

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
    /// The UPower keyboard backlight fallback (Part 5): mode, pattern, bus socket (`None` =
    /// the keyboard path is disabled, no connection is ever opened).
    pub kbd: crate::kbd::KbdOptions,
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

/// The wall clock in unix ms, 0 before the epoch (the keyboard record's dates).
pub(crate) fn wall_clock_ms() -> u64 {
    now_unix_ms().unwrap_or(0)
}

fn with_index(text: &str, index: u32) -> String {
    format!("{text} {index}")
}

/// The fixed WARN text of an owner-check refusal.
fn owner_warning(e: OwnerError) -> &'static str {
    match e {
        OwnerError::NotOwned => WARN_SERVER_NOT_OWNED,
        OwnerError::NoListener => WARN_SERVER_NOT_LISTENING,
        OwnerError::TooLong => WARN_SERVER_TABLE_TOO_LONG,
        OwnerError::Malformed => WARN_SERVER_TABLE_MALFORMED,
        OwnerError::Io => WARN_SERVER_TABLE_UNREADABLE,
    }
}

/// The owner check with its fixed WARN (auditor constraint C9).
fn owner_ok(options: &Options, log: &dyn Log) -> bool {
    match check_server_owner(options.endpoint.port, options.expected_server_uid) {
        Ok(()) => true,
        Err(e) => {
            log.warn(owner_warning(e));
            false
        }
    }
}

/// [`owner_ok`] whose WARN is logged once per change of the refusal (`last`), for the
/// repeated idle replay of the base copy.
fn owner_ok_quiet(options: &Options, log: &dyn Log, last: &mut Option<OwnerError>) -> bool {
    match check_server_owner(options.endpoint.port, options.expected_server_uid) {
        Ok(()) => {
            *last = None;
            true
        }
        Err(e) => {
            if *last != Some(e) {
                log.warn(owner_warning(e));
                *last = Some(e);
            }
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
// The per-process memory of spent saving restores (GitHub #743 Part 6, R6-1)
// ---------------------------------------------------------------------------------------
//
// In one process a saving entry gets at most one restore attempt from the idle replays
// (startup, the pending retry, the base copy), and none once any restore of it was sent and
// did not verify (spec Part 6 §6.1). The memory is never persisted.

/// At most this many identities in a `SavingGuard` (2 × `MAX_CONTROLLERS`); one more
/// saturates it.
pub const SAVING_GUARD_MAX: usize = 2 * MAX_CONTROLLERS as usize;

/// WARN (followed by the device index): a saving restore was sent and did not verify; the
/// idle replays of this process will not write that device's saving mode again.
pub const WARN_SAVING_RESTORE_HELD: &str = "light saving restore not repeated";

/// WARN, once per process: the guard is full; every saving restore is now held.
pub const WARN_SAVING_GUARD_FULL: &str = "light saving restore memory full";

/// The per-process memory of spent saving entries (GitHub #743 Part 6, R6-1).
#[derive(Debug, Default)]
pub struct SavingGuard {
    /// Spent ids, at most `SAVING_GUARD_MAX`.
    spent: HashSet<String>,
    /// Set by an insert beyond `SAVING_GUARD_MAX`: every id counts as spent.
    saturated: bool,
}

impl SavingGuard {
    /// `saturated || spent.contains(id)`.
    #[must_use]
    pub fn is_spent(&self, id: &str) -> bool {
        self.saturated || self.spent.contains(id)
    }

    /// Number of ids held (never above `SAVING_GUARD_MAX`).
    #[must_use]
    pub fn len(&self) -> usize {
        self.spent.len()
    }

    /// Whether no id is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spent.is_empty()
    }

    /// Marks `id` spent. Already held: no change. Full (`len == SAVING_GUARD_MAX`) and `id`
    /// not held: `saturated = true`, one WARN `WARN_SAVING_GUARD_FULL` on the first
    /// saturation only; the set is not grown.
    pub fn spend(&mut self, id: &str, log: &dyn Log) {
        if self.spent.contains(id) {
            return;
        }
        if self.spent.len() < SAVING_GUARD_MAX {
            self.spent.insert(id.to_owned());
        } else if !self.saturated {
            self.saturated = true;
            log.warn(WARN_SAVING_GUARD_FULL);
        }
    }

    /// Forgets `id` (a verified restore). Does not clear `saturated`.
    pub fn clear(&mut self, id: &str) {
        self.spent.remove(id);
    }
}

/// The outcome of one restore as the memory sees it (Part 6 F3, plan evaluation N1): the
/// pure classification `restore_device` maps its result through.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreVerdict {
    /// The device shows its snapshot (verified).
    Restored,
    /// Not restored; nothing spent (no attempt, or a non-saving entry).
    Failed,
    /// Not restored after a saving write was handed to the connection: the id is spent.
    SavingUnverified,
}

/// Classifies one restore (Part 6 F3): `verified` → `Restored`; else an attempt (the first
/// `UPDATEMODE` send returned `Ok`) on a `saving` entry → `SavingUnverified`; else `Failed`
/// (a failed first send is not an attempt and spends nothing).
#[doc(hidden)]
#[must_use]
pub fn restore_verdict(saving: bool, first_send_ok: bool, verified: bool) -> RestoreVerdict {
    if verified {
        RestoreVerdict::Restored
    } else if saving && first_send_ok {
        RestoreVerdict::SavingUnverified
    } else {
        RestoreVerdict::Failed
    }
}

// ---------------------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------------------

/// Classifies a restore thread that panicked (GitHub #836, auditor finding P-3 of Part 6): a
/// `saving` entry is `SavingUnverified` (spent: a write may have been handed over before the
/// panic, so the idle replays only read it afterwards); any other entry is `Failed` (today's
/// retry).
#[doc(hidden)]
#[must_use]
pub fn panicked_verdict(saving: bool) -> RestoreVerdict {
    if saving {
        RestoreVerdict::SavingUnverified
    } else {
        RestoreVerdict::Failed
    }
}

/// The outcome of one device restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restore {
    /// Restored and verified, or already in its snapshot state.
    Restored,
    /// The device is gone (or its identity is ambiguous): nothing to restore.
    Vanished,
    /// Not restored: kept in the record.
    Failed,
    /// Not restored after a saving write was handed to the connection (re-read mismatch
    /// after the C13 retry, or a send or re-read error after the first send). Kept in the
    /// record; the caller spends the id (Part 6 R6-1).
    SavingUnverified,
    /// Not restored and nothing written: a spent saving entry that does not show its
    /// snapshot (Part 6 R6-1).
    Held,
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
///
/// `spent` is the caller's memory of the entry (Part 6 R6-1): a spent saving entry that does
/// not show its snapshot is `Held` with no write. Every return after the encoding goes
/// through [`restore_verdict`], so an attempt (the first `UPDATEMODE` send returned `Ok`) on
/// a saving entry that does not verify is `SavingUnverified`. `saving_seen` is set once the
/// entry is known to be saving, before any write, so the joining thread can classify a panic
/// after that point (GitHub #836).
#[allow(
    clippy::too_many_arguments,
    reason = "the restore inputs are independent; a struct would only rename them"
)]
fn restore_device(
    endpoint: &Endpoint,
    protocol: u32,
    hint: Option<u32>,
    all: &[RecordDevice],
    pos: usize,
    limit: Instant,
    log: &dyn Log,
    spent: bool,
    saving_seen: &AtomicBool,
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
    let saving = current.modes.get(mode_index).is_some_and(auto_saves) || auto_saves(&mode);
    if saving {
        saving_seen.store(true, Ordering::SeqCst);
    }
    if saving && spent {
        return Restore::Held;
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
    // Set at the first `UPDATEMODE` send that returned `Ok` and never reset (spec Part 6
    // F3): from then on the packet may have been applied, so the call is an attempt.
    let mut first_send_ok = false;
    let mut verified = false;
    // A send or re-read error ended the loop (no "unverified" WARN, as before Part 6).
    let mut io_error = false;
    for _ in 0..2 {
        if conn.send(&mode_packet).is_err() {
            io_error = true;
            break;
        }
        first_send_ok = true;
        if let Some(p) = &leds_packet {
            if conn.send(p).is_err() {
                io_error = true;
                break;
            }
        }
        match conn.controller(index, protocol) {
            Ok(c) if identity_hash(&c) == identity && c.active_mode == mode_index => {
                verified = true;
                break;
            }
            Ok(_) => {}
            Err(_) => {
                io_error = true;
                break;
            }
        }
    }
    let unverified_after_retry = !verified && !io_error;
    match restore_verdict(saving, first_send_ok, verified) {
        RestoreVerdict::Restored => Restore::Restored,
        RestoreVerdict::Failed => {
            if unverified_after_retry {
                log.warn(&with_index(WARN_RESTORE_UNVERIFIED, index));
            }
            Restore::Failed
        }
        RestoreVerdict::SavingUnverified => {
            if unverified_after_retry {
                log.warn(&with_index(WARN_RESTORE_UNVERIFIED, index));
            }
            log.warn(&with_index(WARN_SAVING_RESTORE_HELD, index));
            Restore::SavingUnverified
        }
    }
}

/// A device to restore: its index hint and the driver to wait for first.
struct RestoreItem {
    hint: Option<u32>,
    driver: Option<Worker>,
}

/// Whether a record entry's stored mode auto-saves. A stored mode that does not parse reads
/// `false`: `restore_device` refuses it before any write.
fn entry_saves(entry: &RecordDevice, protocol: u32) -> bool {
    from_hex(&entry.mode)
        .and_then(|raw| parse_mode_record(&raw, protocol).ok())
        .is_some_and(|mode| auto_saves(&mode))
}

/// Restores every record device in parallel scoped threads, all I/O clipped to `deadline`;
/// a device whose driver has not ended by then is not touched (auditor constraints C19,
/// C20). Every thread is bounded by the deadline (connect, reads and writes are clipped to
/// it), so the scope ends right after it. `spent` holds the caller's memory of each record
/// entry, in record order (a missing value reads as `false`); the memory itself is never
/// touched inside the threads (Part 6, auditor constraint 5).
fn restore_all(
    endpoint: &Endpoint,
    protocol: u32,
    all: &[RecordDevice],
    items: Vec<RestoreItem>,
    deadline: Instant,
    log: &dyn Log,
    spent: &[bool],
) -> Vec<Restore> {
    run_restores(
        protocol,
        all,
        items,
        deadline,
        log,
        spent,
        |hint, pos, spent, saving_seen| {
            restore_device(
                endpoint,
                protocol,
                hint,
                all,
                pos,
                deadline,
                log,
                spent,
                saving_seen,
            )
        },
    )
}

/// The thread and join half of [`restore_all`], with the per-device restore as a parameter
/// (the production `restore_device`, or the test seam of GitHub #836). A thread that could
/// not be spawned is `Failed` (nothing ran). A thread that panicked is classified by
/// [`panicked_verdict`]: saving when the stored mode auto-saves or the restore had marked the
/// entry saving before the panic; a spent saving entry logs WARN `light saving restore not
/// repeated` (with the index hint when known).
#[allow(
    clippy::too_many_arguments,
    reason = "the restore inputs are independent; a struct would only rename them"
)]
fn run_restores<F>(
    protocol: u32,
    all: &[RecordDevice],
    items: Vec<RestoreItem>,
    deadline: Instant,
    log: &dyn Log,
    spent: &[bool],
    restore: F,
) -> Vec<Restore>
where
    F: Fn(Option<u32>, usize, bool, &AtomicBool) -> Restore + Sync,
{
    let hints: Vec<Option<u32>> = items.iter().map(|item| item.hint).collect();
    let seen: Vec<AtomicBool> = items.iter().map(|_| AtomicBool::new(false)).collect();
    let restore = &restore;
    let joined: Vec<Option<thread::Result<Restore>>> = thread::scope(|scope| {
        let handles: Vec<_> = items
            .into_iter()
            .zip(&seen)
            .enumerate()
            .map(|(pos, (item, saving_seen))| {
                let spawned = thread::Builder::new()
                    .name("lights-restore".to_owned())
                    .spawn_scoped(scope, move || {
                        let spent = spent.get(pos).copied().unwrap_or(false);
                        if let Some(worker) = item.driver {
                            if !worker.wait(deadline) {
                                return Restore::Failed;
                            }
                        }
                        restore(item.hint, pos, spent, saving_seen)
                    });
                spawned.ok()
            })
            .collect();
        handles.into_iter().map(|h| h.map(|h| h.join())).collect()
    });
    joined
        .into_iter()
        .enumerate()
        .map(|(pos, result)| match result {
            None => Restore::Failed,
            Some(Ok(restore)) => restore,
            Some(Err(_)) => {
                let saving = seen.get(pos).is_some_and(|s| s.load(Ordering::SeqCst))
                    || all.get(pos).is_some_and(|e| entry_saves(e, protocol));
                match panicked_verdict(saving) {
                    RestoreVerdict::SavingUnverified => {
                        match hints.get(pos).copied().flatten() {
                            Some(index) => {
                                log.warn(&with_index(WARN_SAVING_RESTORE_HELD, index));
                            }
                            None => log.warn(WARN_SAVING_RESTORE_HELD),
                        }
                        Restore::SavingUnverified
                    }
                    RestoreVerdict::Restored | RestoreVerdict::Failed => Restore::Failed,
                }
            }
        })
        .collect()
}

/// Test seam of GitHub #836 (never called by the service): one restore pass over `all` through
/// the production thread, join and panic classification of [`restore_all`] and the production
/// memory update, with `restore(pos, saving_seen)` in place of the device restore. A test
/// injects a panic here; production code has no panic path.
#[doc(hidden)]
pub fn restore_pass_for_test<F>(
    all: &[RecordDevice],
    protocol: u32,
    guard: &mut SavingGuard,
    log: &dyn Log,
    restore: F,
) where
    F: Fn(usize, &AtomicBool) -> RestoreVerdict + Sync,
{
    let items = all
        .iter()
        .map(|_| RestoreItem {
            hint: None,
            driver: None,
        })
        .collect();
    let spent: Vec<bool> = all.iter().map(|d| guard.is_spent(&d.id)).collect();
    let deadline = later(Instant::now(), RESTORE_DEADLINE_MS);
    let results = run_restores(
        protocol,
        all,
        items,
        deadline,
        log,
        &spent,
        |_, pos, _, saving_seen| match restore(pos, saving_seen) {
            RestoreVerdict::Restored => Restore::Restored,
            RestoreVerdict::Failed => Restore::Failed,
            RestoreVerdict::SavingUnverified => Restore::SavingUnverified,
        },
    );
    feed_guard(guard, all, &results, log);
}

/// Updates the memory after a restore pass, outside the restore threads (Part 6, auditor
/// constraint 5): `SavingUnverified` spends the id, `Restored` clears it, any other result
/// leaves it unchanged.
fn feed_guard(
    guard: &mut SavingGuard,
    devices: &[RecordDevice],
    results: &[Restore],
    log: &dyn Log,
) {
    for (device, result) in devices.iter().zip(results) {
        match result {
            Restore::SavingUnverified => guard.spend(&device.id, log),
            Restore::Restored => guard.clear(&device.id),
            Restore::Vanished | Restore::Failed | Restore::Held => {}
        }
    }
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
            Restore::Failed | Restore::SavingUnverified | Restore::Held => {
                report.failed = report.failed.saturating_add(1);
                unresolved.push(device.clone());
            }
        }
    }
    // A pass whose unresolved entries are all `Held` wrote nothing and logs nothing.
    let any_failure = results
        .iter()
        .any(|r| matches!(r, Restore::Failed | Restore::SavingUnverified));
    if unresolved.is_empty() {
        report.record_deleted = delete_record(&options.runtime_dir).is_ok();
    } else {
        if any_failure {
            log.warn(WARN_RESTORE_FAILED);
        }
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
// The durable base copy (Part 3b §3b.3a)
// ---------------------------------------------------------------------------------------

/// The per-process state of the base copy: the last refusal logged (one WARN per unchanged
/// refusal) and the entries whose replay failed (each replayed at most once per process, so
/// the idle tick never writes a saving mode repeatedly).
#[derive(Debug, Default)]
pub(crate) struct CopyState {
    refusal: Option<RecordError>,
    failed: HashSet<String>,
    /// The owner-check refusal last logged by the replay (one WARN per change).
    owner: Option<OwnerError>,
}

/// The base copy as read.
enum CopyRead {
    /// No state directory, no `soos` directory or no file: nothing to do.
    Missing,
    /// The directory or the file is refused: left as it is, never rewritten.
    Refused,
    /// The copy.
    Found(RestoreRecord),
}

/// Reads the base copy: the `soos` directory must be a real directory owned by the user
/// with no group or other write bit, the file passes [`read_record_file`]. A missing
/// directory or file is silent; a refusal is one WARN per unchanged refusal.
fn read_copy(options: &Options, log: &dyn Log, refusal: &mut Option<RecordError>) -> CopyRead {
    let Some(dir) = options.state_dir.as_deref() else {
        return CopyRead::Missing;
    };
    let result = match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(RecordError::UnsafeDir),
        Ok(_) => check_owned_dir(dir, options.uid)
            .and_then(|()| read_record_file(dir, BASE_COPY_FILE_NAME, options.uid)),
    };
    match result {
        Ok(None) => {
            *refusal = None;
            CopyRead::Missing
        }
        Ok(Some(copy)) => {
            *refusal = None;
            CopyRead::Found(copy)
        }
        Err(e) => {
            if *refusal != Some(e) {
                log.warn(WARN_BASE_COPY_REFUSED);
                *refusal = Some(e);
            }
            CopyRead::Refused
        }
    }
}

/// Creates the state directory when missing (§3b.3a "Directory creation"): an absolute path
/// without `..`; each missing component is created alone with mode 0700 (never
/// `create_dir_all`); an existing component must be a real directory (not a link); the last
/// one must then pass [`check_owned_dir`]. Bounded by the component count.
pub(crate) fn ensure_state_dir(dir: &Path, uid: u32) -> bool {
    if !dir.is_absolute() {
        return false;
    }
    let mut path = PathBuf::new();
    for component in dir.components() {
        match component {
            Component::RootDir | Component::Normal(_) => path.push(component.as_os_str()),
            Component::CurDir => continue,
            Component::ParentDir | Component::Prefix(_) => return false,
        }
        let is_real_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return false,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                match DirBuilder::new().mode(0o700).create(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists && is_real_dir(&path) => {}
                    Err(_) => return false,
                }
            }
            Err(_) => return false,
        }
    }
    check_owned_dir(dir, uid).is_ok()
}

/// Whether every colour is black (the low 24 bits; an empty list counts as black).
fn all_black(colors: &[u32]) -> bool {
    colors.iter().all(|c| c & 0x00FF_FFFF == 0)
}

/// Whether a device reads exactly the base-off state of a copy entry: the active mode index
/// is the entry's, that mode auto-saves and carries the entry's mode name, and its colours
/// (per-LED colours, or the mode's colours for a mode-specific mode) are all black.
fn in_base_off_state(entry: &RecordDevice, c: &Controller, protocol: u32) -> bool {
    let Some(active) = c.modes.get(c.active_mode) else {
        return false;
    };
    let Some(saved) = from_hex(&entry.mode).and_then(|raw| parse_mode_record(&raw, protocol).ok())
    else {
        return false;
    };
    let black = match active.color_mode {
        MODE_COLORS_PER_LED => all_black(&c.colors),
        MODE_COLORS_MODE_SPECIFIC => all_black(&active.colors),
        _ => false,
    };
    u32::try_from(c.active_mode).ok() == Some(entry.mode_index)
        && auto_saves(active)
        && active.name == saved.name
        && black
}

/// The outcome of writing the base copy at an activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyWrite {
    /// No state directory: no copy, no base-off, no WARN.
    NoStateDir,
    /// Not written (directory rule, refused or foreign copy, bounds, I/O): WARN, no base-off.
    Failed,
    /// On disk (synced).
    Written,
}

/// Writes the base copy of an activation: the existing entries (unmatched ones verbatim,
/// carried ones kept), minus the older entries of the devices that get a base-off now, plus
/// their real bases `fresh` (each `(position in usable, entry)`). Entries are matched against
/// `listing`, every device of the server, never only the scoped ones. A refused copy, or one for
/// another port or protocol (its entries cannot be merged), is never overwritten.
fn write_copy(
    options: &Options,
    protocol: u32,
    existing: &CopyRead,
    listing: &[(u32, Controller)],
    usable: &[(u32, Controller)],
    fresh: &[(usize, RecordDevice)],
) -> CopyWrite {
    let Some(dir) = options.state_dir.as_deref() else {
        return CopyWrite::NoStateDir;
    };
    let mut devices = match existing {
        CopyRead::Refused => return CopyWrite::Failed,
        CopyRead::Missing => Vec::new(),
        CopyRead::Found(copy) => {
            if copy.port != options.endpoint.port || copy.protocol != protocol {
                return CopyWrite::Failed;
            }
            // Matched on the full listing: an entry of a device outside the scope (a twin of
            // the device `probe flash` drives) is never bound to the scoped device (C3b-12).
            let pairs = match_record(&copy.devices, listing);
            let replaced = |pos: usize, d: &RecordDevice| {
                fresh.iter().any(|(k, e)| {
                    e.id == d.id
                        || usable.get(*k).is_some_and(|(index, _)| {
                            pairs.iter().any(|(p, i)| *p == pos && i == index)
                        })
                })
            };
            copy.devices
                .iter()
                .enumerate()
                .filter(|(pos, d)| !replaced(*pos, d))
                .map(|(_, d)| d.clone())
                .collect()
        }
    };
    devices.extend(fresh.iter().map(|(_, e)| e.clone()));
    let copy = RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: now_unix_ms().unwrap_or(0),
        port: options.endpoint.port,
        protocol,
        devices,
    };
    if !ensure_state_dir(dir, options.uid)
        || write_record_file(dir, BASE_COPY_FILE_NAME, options.uid, &copy).is_err()
    {
        return CopyWrite::Failed;
    }
    CopyWrite::Written
}

/// After a restore: removes from the copy the entries this activation manages (`managed`:
/// record position and copy entry id) whose device was restored; deletes the file when
/// empty. A refused or missing copy is left alone.
fn forget_restored(
    options: &Options,
    managed: &[(usize, String)],
    results: &[Restore],
    log: &dyn Log,
    refusal: &mut Option<RecordError>,
) {
    let restored: Vec<&String> = managed
        .iter()
        .filter(|(pos, _)| results.get(*pos) == Some(&Restore::Restored))
        .map(|(_, id)| id)
        .collect();
    let Some(dir) = options.state_dir.as_deref() else {
        return;
    };
    if restored.is_empty() {
        return;
    }
    let CopyRead::Found(mut copy) = read_copy(options, log, refusal) else {
        return;
    };
    let before = copy.devices.len();
    copy.devices.retain(|d| !restored.contains(&&d.id));
    if copy.devices.len() == before {
        return;
    }
    if copy.devices.is_empty() {
        let _ = delete_record_file(dir, BASE_COPY_FILE_NAME);
    } else {
        let _ = write_record_file(dir, BASE_COPY_FILE_NAME, options.uid, &copy);
    }
}

/// Sends one base-off on the activation connection: `UPDATELEDS` black (per-LED base), then
/// `UPDATEMODE` of the active saving mode; one attempt, no retry. Returns `(written, ok)`:
/// whether any packet was written, and whether every packet was. An encoding error skips
/// the device before any write.
fn send_base_off(conn: &mut Connection, index: u32, b: &BaseOff, protocol: u32) -> (bool, bool) {
    let leds = match b.black_leds {
        Some(n) => match encode_update_leds(index, &vec![0; n]) {
            Ok(p) => Some(p),
            Err(_) => return (false, false),
        },
        None => None,
    };
    let Ok(mode) = i32::try_from(b.mode_index)
        .map_err(|_| ())
        .and_then(|i| encode_update_mode(index, i, &b.mode, protocol).map_err(|_| ()))
    else {
        return (false, false);
    };
    let mut written = false;
    for packet in leds.iter().chain(std::iter::once(&mode)) {
        if conn.send(packet).is_err() {
            return (written, false);
        }
        written = true;
    }
    (written, true)
}

/// Replays the base copy (§3b.3a "Replay"): each entry matched (`match_record`) to a device
/// that reads exactly its base-off state is restored through [`restore_device`]; a device in
/// any other state drops its entry with no write; an absent device, an unreachable server,
/// another port or protocol keep it. A failed replay is not attempted again in this process.
/// An entry spent in `guard` (Part 6 R6-1, F1) is kept with no write whatever the device
/// shows. Returns whether entries remain (the idle tick tries again later).
pub(crate) fn recover_base_copy(
    options: &Options,
    log: &dyn Log,
    state: &mut CopyState,
    guard: &mut SavingGuard,
) -> bool {
    let copy = match read_copy(options, log, &mut state.refusal) {
        CopyRead::Missing => return false,
        CopyRead::Refused => return true,
        CopyRead::Found(copy) => copy,
    };
    let Some(dir) = options.state_dir.as_deref() else {
        return false;
    };
    if copy.devices.is_empty() {
        let _ = delete_record_file(dir, BASE_COPY_FILE_NAME);
        return false;
    }
    if copy.port != options.endpoint.port
        || copy
            .devices
            .iter()
            .all(|d| state.failed.contains(&d.id) || guard.is_spent(&d.id))
        || !owner_ok_quiet(options, log, &mut state.owner)
    {
        return true;
    }
    let Ok((mut conn, protocol)) = open(&options.endpoint, Some(copy.protocol), None) else {
        return true;
    };
    let Ok(current) = enumerate(&mut conn, protocol) else {
        return true;
    };
    drop(conn);
    let pairs = match_record(&copy.devices, &current);
    let deadline = later(Instant::now(), RESTORE_DEADLINE_MS);
    let mut keep = Vec::new();
    let mut changed = false;
    for (pos, entry) in copy.devices.iter().enumerate() {
        let device = pairs
            .iter()
            .find(|(p, _)| *p == pos)
            .and_then(|(_, index)| current.iter().find(|(i, _)| i == index));
        let Some((index, c)) = device else {
            keep.push(entry.clone());
            continue;
        };
        // A spent id means the runtime restore is unresolved: the device's current state was
        // not chosen by the user and must not drop the real base (Part 6 F1).
        if guard.is_spent(&entry.id) {
            keep.push(entry.clone());
            continue;
        }
        if !in_base_off_state(entry, c, protocol) {
            changed = true;
            continue;
        }
        if state.failed.contains(&entry.id) {
            keep.push(entry.clone());
            continue;
        }
        let hint = Some(*index);
        match restore_device(
            &options.endpoint,
            protocol,
            hint,
            &copy.devices,
            pos,
            deadline,
            log,
            false,
            &AtomicBool::new(false),
        ) {
            Restore::Restored => {
                guard.clear(&entry.id);
                log.info(&with_index(INFO_SAVING_BASE_REPLAYED, *index));
                changed = true;
            }
            Restore::Vanished => keep.push(entry.clone()),
            Restore::SavingUnverified => {
                state.failed.insert(entry.id.clone());
                guard.spend(&entry.id, log);
                keep.push(entry.clone());
            }
            // `Held` cannot happen here: this replay calls `restore_device` with `spent = false`
            // (a spent entry is kept above without any write). It is grouped with `Failed` so a
            // future change that makes it reachable keeps the entry instead of dropping it.
            Restore::Failed | Restore::Held => {
                state.failed.insert(entry.id.clone());
                keep.push(entry.clone());
            }
        }
    }
    if changed {
        if keep.is_empty() {
            let _ = delete_record_file(dir, BASE_COPY_FILE_NAME);
        } else {
            let kept = RestoreRecord {
                devices: keep.clone(),
                ..copy
            };
            let _ = write_record_file(dir, BASE_COPY_FILE_NAME, options.uid, &kept);
        }
    }
    !keep.is_empty()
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
    /// Whether a driver runs for a device of OpenRGB type 19 (laptop): the verdict of the
    /// keyboard decision (Part 5 §5.3, QK1).
    laptop_driven: bool,
    options: Options,
    protocol: u32,
    log: Arc<dyn Log>,
    stop: Arc<AtomicBool>,
    /// The record as written: every device to restore, in order.
    record: RestoreRecord,
    /// Per record device: its index hint and its driver, if any.
    items: Vec<RestoreItem>,
    /// The base copy entries this activation manages (base-off planned, and carried): record
    /// position and copy entry id; removed from the copy once restored (Part 3b §3b.3a).
    copy_managed: Vec<(usize, String)>,
    /// The base copy refusal last logged by this activation.
    copy_refusal: Option<RecordError>,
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

    /// Whether this activation drives (not skips) a device of OpenRGB type 19 (laptop), the
    /// verdict of the keyboard decision (Part 5 §5.3, QK1).
    #[must_use]
    pub fn drives_laptop(&self) -> bool {
        self.laptop_driven
    }

    /// Raises the stop flag of every driver; [`Self::deactivate`] is unchanged (Part 5 §5.6:
    /// both sides are asked to stop before either restores).
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stops and joins every driver (bounded), restores every snapshotted device (dropped
    /// ones included) in parallel within [`RESTORE_DEADLINE_MS`], and deletes the record when
    /// all restored. Unchanged contract: [`Self::deactivate_with`] with a fresh, discarded
    /// memory.
    #[must_use]
    pub fn deactivate(self) -> RestoreReport {
        self.deactivate_with(&mut SavingGuard::default())
    }

    /// `deactivate` that feeds the memory: never consults it (the activation's own restore
    /// always writes, its step of the C11 budget), spends each `SavingUnverified` id and
    /// clears each `Restored` id (Part 6 R6-1).
    #[must_use]
    pub fn deactivate_with(self, guard: &mut SavingGuard) -> RestoreReport {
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
                &[],
            )
        } else {
            vec![Restore::Failed; self.record.devices.len()]
        };
        feed_guard(guard, &self.record.devices, &results, self.log.as_ref());
        let report = settle(&self.options, &self.record, &results, self.log.as_ref());
        let mut refusal = self.copy_refusal;
        forget_restored(
            &self.options,
            &self.copy_managed,
            &results,
            self.log.as_ref(),
            &mut refusal,
        );
        report
    }
}

/// A device found at activation.
struct Found {
    index: u32,
    /// `Controller::device_type` (Part 5: the laptop verdict counts driven devices only).
    device_type: i32,
    /// The full identity hash of the device as read (each driver re-checks it).
    identity: String,
    plan: Plan,
    override_pattern: Option<Pattern>,
}

/// Which devices an activation drives: all of them (the service), or one (`soos-lights
/// probe flash`) with a forced pattern, or else its `lights.toml` pattern resolved on the
/// full listing (Part 3b §3b.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Every device of the server.
    All,
    /// One device index, with this pattern when given (still subject to the auto-save rule,
    /// C11).
    One(u32, Option<Pattern>),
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
    activate_with(options, clock, log, scope, &mut CopyState::default())
}

/// [`activate_scoped`] with the base copy state of the service loop. Order (auditor
/// constraint C3b-1): list, after-state snapshots, carry of the base copy, the kept runtime
/// record, the runtime record written, the base copy written, the base-off, one confirm and
/// the settle, the custom-mode path, the drivers. Once a base-off packet is written nothing
/// returns early: every device is restored by [`Activation::deactivate`].
#[allow(
    clippy::too_many_lines,
    reason = "One ordered activation sequence; the order is the contract (C17, C3b-1)"
)]
fn activate_with(
    options: &Options,
    clock: &Arc<dyn Clock>,
    log: &Arc<dyn Log>,
    scope: Scope,
    copy_state: &mut CopyState,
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
    let listed = read_controllers(options, &mut conn, protocol, count, log.as_ref());
    // Every device of the server: the base copy is matched on it, never on the scope alone.
    let all_listed = listed.clone();

    // Overrides by the location-free hash, unique among every connected device (the full
    // listing, also for `probe flash`, Part 3b §3b.6).
    let stable_ids: Vec<String> = listed.iter().map(|(_, c)| stable_hash(c)).collect();
    let resolution = resolve_overrides(&options.overrides, &stable_ids);
    if resolution.ambiguous {
        log.warn(WARN_OVERRIDE_AMBIGUOUS);
    }

    let mut found: Vec<Found> = Vec::new();
    let mut snapshots: Vec<RecordDevice> = Vec::new();
    let mut afters: Vec<AfterState> = Vec::new();
    let mut usable: Vec<(u32, Controller)> = Vec::new();
    for (k, (index, c)) in listed.into_iter().enumerate() {
        let forced = match scope {
            Scope::One(only, _) if only != index => continue,
            Scope::One(_, forced) => forced,
            Scope::All => None,
        };
        let plan = choose_plan(&c);
        let snap = snapshot_for_restore(&c, protocol);
        match (&plan, snap) {
            (Plan::Skip, _) | (_, Err(_)) => log.info(&with_index(LOG_DEVICE_SKIPPED, index)),
            (_, Ok((snap, after))) => {
                let override_pattern =
                    forced.or_else(|| resolution.patterns.get(k).copied().flatten());
                found.push(Found {
                    index,
                    device_type: c.device_type,
                    identity: identity_hash(&c),
                    plan,
                    override_pattern,
                });
                snapshots.push(snap);
                afters.push(after);
                usable.push((index, c));
            }
        }
    }
    // The real bases as read, before any carry or kept record (the base copy entries).
    let fresh = snapshots.clone();
    let mut replaced = vec![false; found.len()];

    // A stale base copy is carried (§3b.3a): an entry whose device still reads its base-off
    // state replaces that device's fresh entry (it is the real base; the device reads black).
    let copy = read_copy(options, log.as_ref(), &mut copy_state.refusal);
    let mut copy_managed: Vec<(usize, String)> = Vec::new();
    if let CopyRead::Found(c) = &copy {
        if c.port == options.endpoint.port && c.protocol == protocol {
            // Matched on the full listing, then restricted to the driven devices (C3b-12).
            for (pos, index) in match_record(&c.devices, &all_listed) {
                let Some(k) = found.iter().position(|f| f.index == index) else {
                    continue;
                };
                let (Some(entry), Some((_, device))) = (c.devices.get(pos), usable.get(k)) else {
                    continue;
                };
                if !in_base_off_state(entry, device, protocol) {
                    continue;
                }
                if let (Some(slot), Some(flag)) = (snapshots.get_mut(k), replaced.get_mut(k)) {
                    *slot = entry.clone();
                    *flag = true;
                    copy_managed.push((k, entry.id.clone()));
                }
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
                            if let (Some(slot), Some(flag)) =
                                (snapshots.get_mut(k), replaced.get_mut(k))
                            {
                                *slot = old.clone();
                                *flag = true;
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

    // The after-state notes, only for the entries that stay as computed (C3b-13).
    for ((f, after), carried) in found.iter().zip(&afters).zip(&replaced) {
        match after {
            AfterState::White { .. } if !carried => {
                log.info(&with_index(INFO_UNREADABLE_WHITE, f.index));
            }
            AfterState::LeftDark if !carried => {
                log.warn(&with_index(WARN_UNREADABLE_LEFT_DARK, f.index));
            }
            _ => {}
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

    // The base copy, after the runtime record and before any base-off (no copy, no base-off).
    let candidates: Vec<(usize, BaseOff)> = found
        .iter()
        .zip(&usable)
        .enumerate()
        .filter_map(|(k, (f, (_, c)))| base_off(c, &f.plan).map(|b| (k, b)))
        .collect();
    let mut base_offs: Vec<(u32, BaseOff)> = Vec::new();
    if !candidates.is_empty() {
        let entries: Vec<(usize, RecordDevice)> = candidates
            .iter()
            .filter_map(|(k, _)| fresh.get(*k).map(|e| (*k, e.clone())))
            .collect();
        match write_copy(options, protocol, &copy, &all_listed, &usable, &entries) {
            CopyWrite::Written => {
                for (k, e) in &entries {
                    copy_managed.push((*k, e.id.clone()));
                }
                for (k, b) in candidates {
                    if let Some(f) = found.get(k) {
                        base_offs.push((f.index, b));
                    }
                }
            }
            CopyWrite::Failed => log.warn(WARN_BASE_COPY_NOT_WRITTEN),
            CopyWrite::NoStateDir => {}
        }
    }

    // The base-off, then one confirm and the settle (§3b.3). No early return from here on.
    let mut written = false;
    if !base_offs.is_empty() {
        if conn.take_list_updated() {
            log.info(INFO_BASE_OFF_LIST_UPDATED);
        } else {
            for (index, b) in &base_offs {
                let (any, ok) = send_base_off(&mut conn, *index, b, protocol);
                written |= any;
                if !ok {
                    log.info(&with_index(INFO_BASE_OFF_FAILED, *index));
                }
            }
        }
    }
    if written {
        match conn.confirm() {
            Ok(_) => clock.sleep_until_ms(clock.now_ms().saturating_add(BASE_OFF_SETTLE_MS)),
            Err(_) => log.info(INFO_BASE_OFF_CONFIRM_FAILED),
        }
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
    let origin_ms = clock.now_ms().saturating_add(DRIVER_START_LEAD_MS);
    let mut items: Vec<RestoreItem> = hints
        .into_iter()
        .map(|hint| RestoreItem { hint, driver: None })
        .collect();
    let mut drivers = 0usize;
    let mut driven_types: Vec<i32> = Vec::new();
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
        let device_type = f.device_type;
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
            driven_types.push(device_type);
        }
    }
    Ok(Activation {
        drivers,
        laptop_driven: crate::kbd::drives_laptop(&driven_types),
        options: options.clone(),
        protocol,
        log: Arc::clone(log),
        stop,
        record,
        items,
        copy_managed,
        copy_refusal: copy_state.refusal,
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
    /// Kept, and every unresolved entry is `Held` (nothing was written; the next pass may
    /// only read). Only `recover_once_with` returns it, never on a fresh memory.
    Held,
}

/// `recover_once` with the process memory: spent saving entries are only read (R6-1); each
/// `SavingUnverified` spends its id; each `Restored` clears it. Returns `Held` when the
/// pass left entries and every one of them was `Held` (nothing was written).
#[must_use]
pub fn recover_once_with(
    options: &Options,
    now_unix_ms: u64,
    log: &dyn Log,
    guard: &mut SavingGuard,
) -> RecoveryOutcome {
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
    let spent: Vec<bool> = record
        .devices
        .iter()
        .map(|d| guard.is_spent(&d.id))
        .collect();
    let deadline = later(Instant::now(), RESTORE_DEADLINE_MS);
    let mut results = restore_all(
        &options.endpoint,
        protocol,
        &record.devices,
        items,
        deadline,
        log,
        &spent,
    );
    for (r, gone) in results.iter_mut().zip(vanished) {
        if gone {
            *r = Restore::Vanished;
        }
    }
    feed_guard(guard, &record.devices, &results, log);
    let report = settle(options, &record, &results, log);
    let all_held = results
        .iter()
        .all(|r| matches!(r, Restore::Restored | Restore::Vanished | Restore::Held));
    if report.failed == 0 {
        RecoveryOutcome::Restored
    } else if all_held {
        RecoveryOutcome::Held
    } else {
        RecoveryOutcome::Kept
    }
}

/// Replays the record once if it exists and may be replayed. Unchanged contract:
/// [`recover_once_with`] with a fresh, discarded memory (never `Held`).
#[must_use]
pub fn recover_once(options: &Options, now_unix_ms: u64, log: &dyn Log) -> RecoveryOutcome {
    recover_once_with(options, now_unix_ms, log, &mut SavingGuard::default())
}

/// The delays (ms) the pending retry would schedule from a fresh `Pending` after each of
/// `outcomes` in turn (Part 6 §6.2, the read-only back-off): drives the real
/// `after_recovery` from one fixed `Instant` and reports `next - now` per step. A step that
/// leaves no pending retry (`NoRecord`, `Restored`, `Dropped`) reports `0`.
#[doc(hidden)]
#[must_use]
pub fn pending_delays_ms(outcomes: &[RecoveryOutcome]) -> Vec<u64> {
    let now = Instant::now();
    let mut pending: Option<Pending> = None;
    outcomes
        .iter()
        .map(|outcome| {
            after_recovery(*outcome, &mut pending, now);
            pending.as_ref().map_or(0, |p| {
                u64::try_from(p.next.saturating_duration_since(now).as_millis()).unwrap_or(u64::MAX)
            })
        })
        .collect()
}

/// The state of a kept record while idle (auditor constraint C25).
struct Pending {
    /// When the retries of this record started (monotonic bound of `RESTORE_MAX_AGE_S`).
    since: Instant,
    /// The next retry.
    next: Instant,
    /// The read-only back-off of a held pass (Part 6 §6.2): the delay of the next `Held`
    /// schedule, `RESTORE_RETRY_MS` doubling to `COPY_RETRY_MAX_MS`.
    delay_ms: u64,
}

impl Pending {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            next: later(now, RESTORE_RETRY_MS),
            delay_ms: RESTORE_RETRY_MS,
        }
    }
}

/// Updates the pending state after a recovery attempt: `Kept` keeps the 5 s cadence, `Held`
/// (nothing written) backs off up to `COPY_RETRY_MAX_MS`; `since` is kept across both.
fn after_recovery(outcome: RecoveryOutcome, pending: &mut Option<Pending>, now: Instant) {
    match outcome {
        RecoveryOutcome::Kept => {
            let since = pending.as_ref().map_or(now, |p| p.since);
            *pending = Some(Pending {
                since,
                next: later(now, RESTORE_RETRY_MS),
                delay_ms: RESTORE_RETRY_MS,
            });
        }
        RecoveryOutcome::Held => {
            let (since, delay_ms) = pending
                .as_ref()
                .map_or((now, RESTORE_RETRY_MS), |p| (p.since, p.delay_ms));
            *pending = Some(Pending {
                since,
                next: later(now, delay_ms),
                delay_ms: delay_ms.saturating_mul(2).min(COPY_RETRY_MAX_MS),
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

/// The running activations of the service loop, kept outside the loop so the panic path of
/// [`run`] can restore both (Part 5 §5.6).
#[derive(Debug, Default)]
struct Active {
    /// The OpenRGB lights.
    openrgb: Option<Activation>,
    /// The UPower keyboard backlights.
    kbd: Option<KbdActivation>,
}

impl Active {
    /// Ends both activations (auditor constraint 16): both stop flags first, then the
    /// OpenRGB restore, then the keyboard restore. Returns the two reports, when any. The
    /// OpenRGB restore feeds the process memory `guard` (Part 6 R6-1).
    fn end(
        &mut self,
        guard: &mut SavingGuard,
    ) -> (Option<RestoreReport>, Option<KbdRestoreReport>) {
        if let Some(a) = &self.openrgb {
            a.request_stop();
        }
        if let Some(k) = &self.kbd {
            k.request_stop();
        }
        let openrgb = self.openrgb.take().map(|a| a.deactivate_with(guard));
        let kbd = self.kbd.take().map(KbdActivation::deactivate);
        (openrgb, kbd)
    }
}

/// The idle replay schedule of the keyboard record: the next attempt and its back-off
/// (`RESTORE_RETRY_MS` doubling to `COPY_RETRY_MAX_MS`, as the base copy).
struct KbdReplay {
    next: Option<Instant>,
    delay_ms: u64,
    state: KbdReplayState,
}

impl KbdReplay {
    /// Schedules a replay `RESTORE_RETRY_MS` from now, with the back-off reset.
    fn soon(&mut self) {
        self.delay_ms = RESTORE_RETRY_MS;
        self.next = Some(later(Instant::now(), self.delay_ms));
    }

    /// Replays now; reschedules with a doubled delay while entries remain.
    fn run(&mut self, options: &Options, log: &dyn Log) {
        let outcome = recover_kbd_record(options, wall_clock_ms(), log, &mut self.state);
        self.next = (outcome == KbdRecovery::Kept).then(|| later(Instant::now(), self.delay_ms));
        self.delay_ms = self.delay_ms.saturating_mul(2).min(COPY_RETRY_MAX_MS);
    }
}

/// The service loop (spec §3.2) with the activations kept outside, so the panic path of
/// [`run`] can restore them.
#[allow(
    clippy::too_many_lines,
    reason = "One loop tick in order: OpenRGB, then the keyboard, then the idle replays"
)]
fn run_loop(
    options: &Options,
    clock: &Arc<dyn Clock>,
    stop: &AtomicBool,
    log: &Arc<dyn Log>,
    active: &mut Active,
) -> i32 {
    let mut pending: Option<Pending> = None;
    let mut blocked = false;
    let mut next_activation: Option<Instant> = None;
    let mut copy_state = CopyState::default();
    // The one memory of spent saving restores of this process (Part 6 R6-1), shared by the
    // runtime record, the base copy and every activation's restore; never persisted.
    let mut saving_guard = SavingGuard::default();
    // The next replay of the base copy (startup, then the idle tick while entries remain).
    let mut copy_next: Option<Instant> = None;
    let mut copy_delay_ms = RESTORE_RETRY_MS;
    // The keyboard is tried once per live period (Part 5 §5.3); the flag resets when the
    // signal stops being live.
    let mut kbd_tried = false;
    let mut kbd_replay = KbdReplay {
        next: None,
        delay_ms: RESTORE_RETRY_MS,
        state: KbdReplayState::default(),
    };
    if !stop.load(Ordering::SeqCst) {
        let outcome = recover_once_with(
            options,
            now_unix_ms().unwrap_or(0),
            log.as_ref(),
            &mut saving_guard,
        );
        after_recovery(outcome, &mut pending, Instant::now());
        if recover_base_copy(options, log.as_ref(), &mut copy_state, &mut saving_guard) {
            copy_next = Some(later(Instant::now(), copy_delay_ms));
        }
        kbd_replay.run(options, log.as_ref());
    }
    loop {
        if stop.load(Ordering::SeqCst) {
            let _ = active.end(&mut saving_guard);
            return 0;
        }
        let now = Instant::now();
        if signal_live(options) {
            let due = next_activation.is_none_or(|t| now >= t);
            let attempted = active.openrgb.is_none() && !blocked && due;
            if attempted {
                match activate_with(options, clock, log, Scope::All, &mut copy_state) {
                    Ok(a) => {
                        active.openrgb = Some(a);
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
            }
            // The keyboard, after the OpenRGB attempt of the same tick, whatever its outcome
            // (auditor constraint 15).
            let laptop = active
                .openrgb
                .as_ref()
                .is_some_and(Activation::drives_laptop);
            if active.kbd.is_none() && !kbd_tried {
                kbd_tried = true;
                let verdict = if laptop {
                    OpenRgbLaptop::Driven
                } else {
                    OpenRgbLaptop::NotDriven
                };
                active.kbd =
                    KbdActivation::start(options, Arc::clone(clock), Arc::clone(log), verdict);
            } else if laptop && options.kbd.mode == KbdMode::Auto {
                // Hand-over: an OpenRGB laptop controller appeared during the blink.
                if let Some(k) = active.kbd.take() {
                    log.info(INFO_KBD_LEFT_TO_OPENRGB_LAPTOP);
                    if !k.deactivate().record_deleted {
                        kbd_replay.soon();
                    }
                }
            }
            if attempted {
                continue;
            }
        } else {
            blocked = false;
            next_activation = None;
            kbd_tried = false;
            if active.openrgb.is_some() || active.kbd.is_some() {
                let had_openrgb = active.openrgb.is_some();
                let (openrgb, kbd) = active.end(&mut saving_guard);
                if openrgb.is_some_and(|r| !r.record_deleted) {
                    pending = Some(Pending::new(Instant::now()));
                }
                if had_openrgb {
                    copy_delay_ms = RESTORE_RETRY_MS;
                    copy_next = Some(later(Instant::now(), copy_delay_ms));
                }
                if kbd.is_some_and(|r| !r.record_deleted) {
                    kbd_replay.soon();
                }
            }
        }
        if active.openrgb.is_none() {
            let retry = pending.as_ref().map(|p| (p.next, p.since));
            if let Some((next, since)) = retry {
                let max_age = Duration::from_secs(RESTORE_MAX_AGE_S);
                if now.saturating_duration_since(since) > max_age {
                    pending = None;
                } else if now >= next {
                    let outcome = recover_once_with(
                        options,
                        now_unix_ms().unwrap_or(0),
                        log.as_ref(),
                        &mut saving_guard,
                    );
                    after_recovery(outcome, &mut pending, Instant::now());
                }
            }
            // The base copy replay, after the runtime record, never while an activation runs.
            // Bounded back-off: the delay doubles after each replay that leaves entries.
            if copy_next.is_some_and(|t| now >= t) {
                copy_delay_ms = copy_delay_ms.saturating_mul(2).min(COPY_RETRY_MAX_MS);
                copy_next =
                    recover_base_copy(options, log.as_ref(), &mut copy_state, &mut saving_guard)
                        .then(|| later(Instant::now(), copy_delay_ms));
            }
        }
        // The keyboard record replay, never while a keyboard activation exists, and never
        // while an OpenRGB activation drives a laptop device (Part 6 R6-2, K8): evaluated
        // here, after both branches, so it runs in the tick where that activation ended.
        let openrgb_laptop = active
            .openrgb
            .as_ref()
            .is_some_and(Activation::drives_laptop);
        if active.kbd.is_none() && !openrgb_laptop && kbd_replay.next.is_some_and(|t| now >= t) {
            kbd_replay.run(options, log.as_ref());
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
    let mut active = Active::default();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_loop(options, &clock, &stop, &log, &mut active)
    }));
    match outcome {
        Ok(code) => code,
        Err(_) => {
            log.warn(WARN_INTERNAL_ERROR);
            // Both stop flags first, then each restore in its own catch_unwind.
            if let Some(a) = &active.openrgb {
                a.request_stop();
            }
            if let Some(k) = &active.kbd {
                k.request_stop();
            }
            if let Some(a) = active.openrgb.take() {
                let _ = catch_unwind(AssertUnwindSafe(|| a.deactivate()));
            }
            if let Some(k) = active.kbd.take() {
                let _ = catch_unwind(AssertUnwindSafe(|| k.deactivate()));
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
