//! The UPower keyboard backlight fallback (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.3–§5.7): the decision (`auto` blinks unless a
//! running OpenRGB activation drives a laptop-type device, owner ruling QK1), one driver per
//! backlight (the lights table, transitions only, at least `KBD_MIN_WRITE_GAP_MS` between
//! write starts, slow-EC switch to the 1 Hz pulse), the capture before the first write in the
//! durable record `lights-kbd.json`, the verified restore, the replay, and the `probe
//! kbd-list` / `probe kbd-flash` logic over the [`KbdBus`] seam.
//!
//! TDD Red phase: every item is a stub with the specified signature; the behaviour is the
//! developer's (Phase 4).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use soos_kbd_backlight::{BacklightPath, KbdBus};

use crate::driver::{Clock, Pattern};
use crate::lifecycle::{Log, Options};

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
    // TDD Red stub.
    let _ = driven_types;
    false
}

/// `Auto` → `NotDriven`; `On` → always; `Off` → never.
#[must_use]
pub fn kbd_wanted(mode: KbdMode, openrgb: OpenRgbLaptop) -> bool {
    // TDD Red stub.
    let _ = (mode, openrgb);
    false
}

/// The resolved mode: the CLI flag wins over `lights.toml`, else `Auto`.
#[must_use]
pub fn resolve_mode(cli: Option<KbdMode>, file: Option<KbdMode>) -> KbdMode {
    // TDD Red stub.
    let _ = (cli, file);
    KbdMode::Auto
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
    /// `Denied` on the first write (WARN `keyboard backlight not allowed`; nothing changed).
    Denied,
}

/// Runs one backlight until `stop`: at each step boundary of `steps` (or, when `None`, of
/// `driver::pattern_steps(spec.pattern, spec.reduced)`), the level of the current step
/// (max or 0) only when it differs from the last level written; never two write starts
/// closer than [`KBD_MIN_WRITE_GAP_MS`]; [`KBD_SLOW_STREAK`] round trips over
/// [`KBD_SLOW_CALL_MS`] (measured with `Instant`) switch a strobe to the pulse; one
/// reconnect and retry on an error, then dropped. `steps` is a test seam.
#[must_use]
pub fn run_kbd_driver(
    spec: &KbdDriverSpec,
    steps: Option<&[(bool, u64)]>,
    clock: &dyn Clock,
    stop: &AtomicBool,
    log: &dyn Log,
) -> KbdDriverOutcome {
    // TDD Red stub.
    let _ = (spec, steps, clock, stop, log);
    KbdDriverOutcome::Stopped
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

/// A running keyboard blink.
#[derive(Debug)]
pub struct KbdActivation {
    _private: (),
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
        // TDD Red stub.
        let _ = (options, clock, log, openrgb);
        None
    }

    /// The number of driver threads started.
    #[must_use]
    pub fn backlight_count(&self) -> usize {
        0
    }

    /// Raises the stop flag of every driver (the restore is [`Self::deactivate`]).
    pub fn request_stop(&self) {}

    /// Stops and joins every driver (bounded), restores every captured backlight in
    /// parallel within [`KBD_RESTORE_DEADLINE_MS`], and updates or deletes the record.
    #[must_use]
    pub fn deactivate(self) -> KbdRestoreReport {
        KbdRestoreReport::default()
    }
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

/// Replays the record once under [`KBD_START_DEADLINE_MS`] (§5.5 "Replay" table).
#[must_use]
pub fn recover_kbd_record(
    options: &Options,
    now_unix_ms: u64,
    log: &dyn Log,
    state: &mut KbdReplayState,
) -> KbdRecovery {
    // TDD Red stub.
    let _ = (options, now_unix_ms, log, state.denied_warned);
    KbdRecovery::NoRecord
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
    // TDD Red stub.
    let _ = (bus, mode, openrgb);
    (Vec::new(), 0)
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
    // TDD Red stub.
    let _ = (bus, options, clock, log, index, pattern, duration_ms, stop);
    Err(FlashError::Unavailable)
}
