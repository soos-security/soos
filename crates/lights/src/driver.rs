//! Device drivers and the strobe (spec §3.4): the per-device mode choice, the step schedule
//! (the lights table [`LIGHTS_STROBE_STEPS`], Part 3b; the reduced and pulse tables from
//! `soos_intruder::strobe::steps(true)`), absolute deadlines from a shared origin, one frame
//! per step boundary and never a resend (transitions only), and the server guard (one
//! reconnect and retry, then the device is dropped).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use soos_intruder::strobe::steps;

use crate::sdk::codec::{
    encode_update_leds, encode_update_mode, Controller, Mode, BLACK, MAX_COLORS,
    MODE_COLORS_PER_LED, MODE_FLAG_AUTOMATIC_SAVE, MODE_FLAG_HAS_BRIGHTNESS,
    MODE_FLAG_HAS_MODE_SPECIFIC_COLOR, MODE_FLAG_HAS_PER_LED_COLOR, RED,
};
use crate::sdk::transport::{Connection, Endpoint, SdkError, Unsolicited};

/// Granularity of the stop check while a driver holds a steady colour.
pub const STOP_POLL_MS: u64 = 100;

/// Lights strobe: one flash is on this long (owner host tuning, 2026-12-12).
pub const LIGHTS_FLASH_ON_MS: u64 = 150;
/// Lights strobe: then off this long.
pub const LIGHTS_FLASH_OFF_MS: u64 = 150;
/// Lights strobe: the last off step of a burst (the off time plus a 600 ms pause).
pub const LIGHTS_LAST_OFF_MS: u64 = 750;
/// Lights strobe period: `3 * (150 + 150) + 600` ms.
pub const LIGHTS_STROBE_PERIOD_MS: u64 = 1500;
/// The lights strobe table: three flashes, then the pause (even steps on).
pub const LIGHTS_STROBE_STEPS: [(bool, u64); 6] = [
    (true, LIGHTS_FLASH_ON_MS),
    (false, LIGHTS_FLASH_OFF_MS),
    (true, LIGHTS_FLASH_ON_MS),
    (false, LIGHTS_FLASH_OFF_MS),
    (true, LIGHTS_FLASH_ON_MS),
    (false, LIGHTS_LAST_OFF_MS),
];
const _: () = assert!(
    LIGHTS_FLASH_ON_MS * 3 + LIGHTS_FLASH_OFF_MS * 2 + LIGHTS_LAST_OFF_MS
        == LIGHTS_STROBE_PERIOD_MS
);

/// A per-device light pattern (the `lights.toml` values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// The lights strobe table [`LIGHTS_STROBE_STEPS`] (`steps(true)` when reduced).
    Strobe,
    /// The 1 Hz table `steps(true)`.
    Pulse,
    /// Red until the end: one frame.
    Steady,
}

/// What a device offers, and how it is driven (spec §3.4 table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// A per-LED mode (Direct preferred), brightness at its maximum when the mode has one.
    PerLed {
        /// The mode index sent with `UPDATEMODE`.
        mode_index: usize,
        /// The mode record sent with `UPDATEMODE`.
        mode: Mode,
        /// The number of colours of each `UPDATELEDS` frame.
        led_count: usize,
    },
    /// A mode-specific colour mode (Static preferred): each step is an `UPDATEMODE`.
    ModeColor {
        /// The mode index.
        mode_index: usize,
        /// The mode record whose colours are set red or black.
        mode: Mode,
    },
    /// No mode qualifies by flags but LEDs exist: `SETCUSTOMMODE`, then one re-read.
    CustomMode,
    /// Neither, or 0 LEDs.
    Skip,
}

/// A per-LED mode: the per-LED flag **and** the per-LED colour mode.
#[must_use]
pub fn is_per_led(m: &Mode) -> bool {
    m.flags & MODE_FLAG_HAS_PER_LED_COLOR != 0 && m.color_mode == MODE_COLORS_PER_LED
}

/// A mode-colour mode: the mode-specific colour flag.
fn is_mode_color(m: &Mode) -> bool {
    m.flags & MODE_FLAG_HAS_MODE_SPECIFIC_COLOR != 0
}

/// Whether the device firmware saves this mode on every write (flash-memory wear, L5).
#[must_use]
pub fn auto_saves(m: &Mode) -> bool {
    m.flags & MODE_FLAG_AUTOMATIC_SAVE != 0
}

/// The preferred mode among the qualifying ones: the one named `preferred` (ASCII
/// case-insensitive) without auto-save, then the first without auto-save, then the same two
/// among the auto-saving ones (auditor constraint C11).
fn pick(modes: &[Mode], qualifies: fn(&Mode) -> bool, preferred: &[u8]) -> Option<usize> {
    pick_among(modes, qualifies, preferred, &[false, true])
}

/// [`pick`] over the auto-save classes `saves`, in order: `&[false]` never returns an
/// auto-saving mode (the white after-state, Part 3b §3b.4). The index is always below
/// `modes.len()`.
#[must_use]
pub fn pick_among(
    modes: &[Mode],
    qualifies: fn(&Mode) -> bool,
    preferred: &[u8],
    saves: &[bool],
) -> Option<usize> {
    let named = |m: &Mode| m.name.eq_ignore_ascii_case(preferred);
    let candidates = |save: bool| {
        modes
            .iter()
            .enumerate()
            .filter(move |(_, m)| qualifies(m) && auto_saves(m) == save)
    };
    for &save in saves {
        if let Some((i, _)) = candidates(save).find(|(_, m)| named(m)) {
            return Some(i);
        }
        if let Some((i, _)) = candidates(save).next() {
            return Some(i);
        }
    }
    None
}

/// The per-LED plan of a mode: brightness at its maximum when the mode has one.
fn per_led_plan(mode_index: usize, mode: &Mode, led_count: usize) -> Plan {
    let mut mode = mode.clone();
    if mode.flags & MODE_FLAG_HAS_BRIGHTNESS != 0 {
        mode.brightness = mode.brightness_max;
    }
    Plan::PerLed {
        mode_index,
        mode,
        led_count,
    }
}

/// The mode-colour plan of a mode. A mode that declares `colors_max == 0` is still driven
/// (the contract test of the custom-mode path pins it); its frame then carries one colour.
fn mode_color_plan(mode_index: usize, mode: &Mode) -> Plan {
    Plan::ModeColor {
        mode_index,
        mode: mode.clone(),
    }
}

/// Chooses the plan of a device.
#[must_use]
pub fn choose_plan(controller: &Controller) -> Plan {
    if controller.leds.is_empty() {
        return Plan::Skip;
    }
    let modes = &controller.modes;
    if let Some(i) = pick(modes, is_per_led, b"Direct") {
        if let Some(m) = modes.get(i) {
            return per_led_plan(i, m, controller.leds.len());
        }
    }
    if let Some(i) = pick(modes, is_mode_color, b"Static") {
        if let Some(m) = modes.get(i) {
            return mode_color_plan(i, m);
        }
    }
    Plan::CustomMode
}

/// The plan after `SETCUSTOMMODE` and the re-read: the active mode if it qualifies, else
/// [`Plan::Skip`].
#[must_use]
pub fn plan_after_custom_mode(controller: &Controller) -> Plan {
    if controller.leds.is_empty() {
        return Plan::Skip;
    }
    let i = controller.active_mode;
    match controller.modes.get(i) {
        Some(m) if is_per_led(m) => per_led_plan(i, m, controller.leds.len()),
        Some(m) if is_mode_color(m) => mode_color_plan(i, m),
        _ => Plan::Skip,
    }
}

/// Whether a plan writes an auto-saving mode (auditor constraint C11: such a device is held
/// steady, one write at the start and one at the restore).
#[must_use]
pub fn plan_auto_saves(plan: &Plan) -> bool {
    match plan {
        Plan::PerLed { mode, .. } | Plan::ModeColor { mode, .. } => auto_saves(mode),
        Plan::CustomMode | Plan::Skip => false,
    }
}

/// The pattern a device runs: an override if any (a `strobe` override on a mode-colour
/// device is a `pulse`), else `strobe` for per-LED and `pulse` for mode-colour devices;
/// `None` for a skipped device. A plan whose mode auto-saves is always `steady` (C11).
#[must_use]
pub fn effective_pattern(plan: &Plan, override_pattern: Option<Pattern>) -> Option<Pattern> {
    if plan_auto_saves(plan) {
        return Some(Pattern::Steady);
    }
    match plan {
        Plan::PerLed { .. } => Some(override_pattern.unwrap_or(Pattern::Strobe)),
        Plan::ModeColor { .. } => Some(match override_pattern {
            None | Some(Pattern::Strobe | Pattern::Pulse) => Pattern::Pulse,
            Some(Pattern::Steady) => Pattern::Steady,
        }),
        Plan::CustomMode | Plan::Skip => None,
    }
}

/// The step table of a pattern: `Strobe` → [`LIGHTS_STROBE_STEPS`] (`steps(true)` when
/// reduced), `Pulse` → `steps(true)`, `Steady` → empty (one red frame, nothing else).
#[must_use]
pub fn pattern_steps(pattern: Pattern, reduced: bool) -> &'static [(bool, u64)] {
    match pattern {
        Pattern::Strobe if reduced => steps(true),
        Pattern::Strobe => &LIGHTS_STROBE_STEPS,
        Pattern::Pulse => steps(true),
        Pattern::Steady => &[],
    }
}

/// A step of the schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepPosition {
    /// Absolute step number since the origin (period × steps + step).
    pub index: u64,
    /// Red (`true`) or black.
    pub on: bool,
    /// When the step ends, on the clock's scale.
    pub ends_at_ms: u64,
}

/// Pure: the step that contains `now_ms` for a table starting at `origin_ms`. A time before
/// the origin is step 0.
#[must_use]
pub fn step_position(steps: &[(bool, u64)], origin_ms: u64, now_ms: u64) -> StepPosition {
    let period = steps
        .iter()
        .fold(0u64, |sum, (_, len)| sum.saturating_add(*len));
    let Some(len) = u64::try_from(steps.len()).ok().filter(|n| *n > 0) else {
        return StepPosition {
            index: 0,
            on: true,
            ends_at_ms: u64::MAX,
        };
    };
    if period == 0 {
        return StepPosition {
            index: 0,
            on: steps.first().is_some_and(|s| s.0),
            ends_at_ms: u64::MAX,
        };
    }
    let elapsed = now_ms.saturating_sub(origin_ms);
    let cycles = elapsed.checked_div(period).unwrap_or(0);
    let within = elapsed.checked_rem(period).unwrap_or(0);
    let cycle_start = origin_ms.saturating_add(cycles.saturating_mul(period));
    let mut step_end = 0u64;
    let mut found = (0u64, true, period);
    for (k, (on, step_len)) in (0u64..).zip(steps.iter()) {
        step_end = step_end.saturating_add(*step_len);
        if within < step_end {
            found = (k, *on, step_end);
            break;
        }
    }
    let (k, on, end) = found;
    StepPosition {
        index: cycles.saturating_mul(len).saturating_add(k),
        on,
        ends_at_ms: cycle_start.saturating_add(end),
    }
}

/// The monotonic clock of the drivers (injected in tests).
pub trait Clock: Send + Sync {
    /// Milliseconds on a monotonic scale.
    fn now_ms(&self) -> u64;
    /// Sleeps until `deadline_ms` on the same scale (returns at once when it has passed).
    fn sleep_until_ms(&self, deadline_ms: u64);
}

/// The production clock: milliseconds since its creation.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// A clock whose zero is now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        loop {
            let now = self.now_ms();
            if now >= deadline_ms {
                return;
            }
            std::thread::sleep(Duration::from_millis(deadline_ms.saturating_sub(now)));
        }
    }
}

/// One driver's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverSpec {
    /// The server.
    pub endpoint: Endpoint,
    /// The device index on the server.
    pub device_index: u32,
    /// The negotiated protocol version of the activation.
    pub protocol: u32,
    /// The plan of the device ([`Plan::PerLed`] or [`Plan::ModeColor`]).
    pub plan: Plan,
    /// The pattern ([`effective_pattern`]).
    pub pattern: Pattern,
    /// Reduced motion (`steps(true)` for the strobe).
    pub reduced: bool,
    /// The shared burst origin, on the clock's scale.
    pub origin_ms: u64,
}

/// How a driver ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverOutcome {
    /// The stop flag was raised.
    Stopped,
    /// A second server error after one reconnect: dropped for this activation.
    Dropped,
}

/// Why a driver session failed.
enum SessionError {
    /// The stop flag was seen: nothing more may be written.
    Stopped,
    /// A server error (the server guard: one reconnect and retry, then dropped).
    Server,
    /// `DEVICE_LIST_UPDATED` was seen: the device index may now be another device.
    ListUpdated,
}

impl From<SdkError> for SessionError {
    fn from(_: SdkError) -> Self {
        Self::Server
    }
}

/// One driver connection.
struct Session {
    conn: Connection,
    /// The per-LED mode switch was sent on this connection.
    mode_sent: bool,
}

/// Whether the device read at the spec's index is still the planned one: the full identity
/// when known, the plan's mode index below the mode count with the same mode name, and the
/// same LED count for a per-LED plan.
fn still_the_planned_device(spec: &DriverSpec, identity: Option<&str>, c: &Controller) -> bool {
    if identity.is_some_and(|id| crate::record::identity_hash(c) != id) {
        return false;
    }
    match &spec.plan {
        Plan::PerLed {
            mode_index,
            mode,
            led_count,
        } => {
            c.modes
                .get(*mode_index)
                .is_some_and(|m| m.name == mode.name)
                && c.leds.len() == *led_count
        }
        Plan::ModeColor { mode_index, mode } => c
            .modes
            .get(*mode_index)
            .is_some_and(|m| m.name == mode.name),
        Plan::CustomMode | Plan::Skip => false,
    }
}

fn stopped(stop: &AtomicBool) -> bool {
    stop.load(Ordering::SeqCst)
}

impl Session {
    /// Connects and negotiates; a version other than the activation's is a failure (C12).
    fn open(
        spec: &DriverSpec,
        identity: Option<&str>,
        stop: &AtomicBool,
    ) -> Result<Self, SessionError> {
        let mut conn = Connection::connect(&spec.endpoint)?;
        if stopped(stop) {
            return Err(SessionError::Stopped);
        }
        let version = conn.negotiate()?;
        if stopped(stop) {
            return Err(SessionError::Stopped);
        }
        if version != spec.protocol {
            return Err(SessionError::Server);
        }
        // Re-read the device before the first change on this connection: the index must
        // still name the planned device (identity, mode index in range, same mode name, same
        // LED count), so a stale index never reaches the server's mode table. A list update
        // seen during the negotiation or the re-read triggers one more re-read.
        conn.take_list_updated();
        let mut current = conn.controller(spec.device_index, spec.protocol)?;
        if conn.take_list_updated() {
            current = conn.controller(spec.device_index, spec.protocol)?;
            if conn.take_list_updated() {
                return Err(SessionError::ListUpdated);
            }
        }
        if !still_the_planned_device(spec, identity, &current) {
            return Err(SessionError::ListUpdated);
        }
        Ok(Self {
            conn,
            mode_sent: false,
        })
    }

    /// Writes one packet, after a stop check.
    fn write(&mut self, packet: &[u8], stop: &AtomicBool) -> Result<(), SessionError> {
        if stopped(stop) {
            return Err(SessionError::Stopped);
        }
        self.conn.send(packet)?;
        Ok(())
    }

    /// Sends the frame of one step: red (`on`) or black.
    fn frame(
        &mut self,
        spec: &DriverSpec,
        on: bool,
        stop: &AtomicBool,
    ) -> Result<(), SessionError> {
        let color = if on { RED } else { BLACK };
        match &spec.plan {
            Plan::PerLed {
                mode_index,
                mode,
                led_count,
            } => {
                if !self.mode_sent {
                    let index = i32::try_from(*mode_index).map_err(|_| SessionError::Server)?;
                    let packet = encode_update_mode(spec.device_index, index, mode, spec.protocol)
                        .map_err(|_| SessionError::Server)?;
                    self.write(&packet, stop)?;
                    self.mode_sent = true;
                }
                let colors = vec![color; *led_count];
                let packet = encode_update_leds(spec.device_index, &colors)
                    .map_err(|_| SessionError::Server)?;
                self.write(&packet, stop)
            }
            Plan::ModeColor { mode_index, mode } => {
                let frame = mode_color_frame(mode, color);
                let index = i32::try_from(*mode_index).map_err(|_| SessionError::Server)?;
                let packet = encode_update_mode(spec.device_index, index, &frame, spec.protocol)
                    .map_err(|_| SessionError::Server)?;
                self.write(&packet, stop)
            }
            Plan::CustomMode | Plan::Skip => Ok(()),
        }
    }

    /// The write confirmation after a frame: the server processed it; a
    /// `DEVICE_LIST_UPDATED` stops the driver (C15).
    fn confirm(&mut self) -> Result<(), SessionError> {
        match self.conn.confirm()? {
            Unsolicited::Nothing => Ok(()),
            Unsolicited::DeviceListUpdated => Err(SessionError::ListUpdated),
        }
    }
}

/// The mode record of one mode-colour frame: every colour red or black; an empty vector gets
/// `max(colors_min, 1)` entries, capped at `colors_max` (when not 0) and `MAX_COLORS` (C16).
/// Only the colours change.
fn mode_color_frame(mode: &Mode, color: u32) -> Mode {
    let mut frame = mode.clone();
    let count = if frame.colors.is_empty() {
        let wanted = usize::try_from(mode.colors_min.max(1)).unwrap_or(MAX_COLORS);
        let cap = match usize::try_from(mode.colors_max) {
            Ok(0) | Err(_) => MAX_COLORS,
            Ok(cap) => cap,
        };
        wanted.min(cap).min(MAX_COLORS)
    } else {
        frame.colors.len()
    };
    frame.colors = vec![color; count];
    frame
}

/// Runs one device until `stop`: its own connection (connect, negotiate), `UPDATEMODE` to the
/// plan's mode, then one frame per step at absolute deadlines from `origin_ms`; a late wake
/// skips to the current step (no catch-up burst). A server error gives one reconnect and
/// retry; a second one drops the device. `DEVICE_LIST_UPDATED` drops it at once: the index
/// may now name another device (the restore re-identifies it).
#[must_use]
pub fn run_driver(spec: &DriverSpec, clock: &dyn Clock, stop: &AtomicBool) -> DriverOutcome {
    run_driver_checked(spec, None, clock, stop)
}

/// [`run_driver`] that also requires the device at the index to carry the full identity hash
/// `identity` before each connection's first change (the activation passes it).
#[must_use]
pub fn run_driver_checked(
    spec: &DriverSpec,
    identity: Option<&str>,
    clock: &dyn Clock,
    stop: &AtomicBool,
) -> DriverOutcome {
    let table = pattern_steps(spec.pattern, spec.reduced);
    let mut retry_left = true;
    let mut session: Option<Session> = None;
    let mut last_step: Option<u64> = None;
    let mut steady_sent = false;
    loop {
        if stopped(stop) {
            return DriverOutcome::Stopped;
        }
        let result = drive_once(
            spec,
            identity,
            clock,
            stop,
            table,
            &mut session,
            &mut last_step,
            &mut steady_sent,
        );
        match result {
            Ok(()) => {}
            Err(SessionError::Stopped) => return DriverOutcome::Stopped,
            Err(SessionError::ListUpdated) => return DriverOutcome::Dropped,
            Err(SessionError::Server) => {
                session = None;
                if !retry_left {
                    return DriverOutcome::Dropped;
                }
                retry_left = false;
            }
        }
    }
}

/// One turn of the driver loop: (re)connect if needed, send and confirm the current step's
/// frame once, then sleep to the end of the step.
#[allow(
    clippy::too_many_arguments,
    reason = "The loop state of one driver, kept as plain locals of run_driver_checked"
)]
fn drive_once(
    spec: &DriverSpec,
    identity: Option<&str>,
    clock: &dyn Clock,
    stop: &AtomicBool,
    table: &[(bool, u64)],
    session: &mut Option<Session>,
    last_step: &mut Option<u64>,
    steady_sent: &mut bool,
) -> Result<(), SessionError> {
    let s = match session {
        Some(s) => s,
        None => session.insert(Session::open(spec, identity, stop)?),
    };
    if table.is_empty() {
        // Steady: one red frame, then nothing until the end.
        if !*steady_sent {
            s.frame(spec, true, stop)?;
            s.confirm()?;
            *steady_sent = true;
        }
        clock.sleep_until_ms(clock.now_ms().saturating_add(STOP_POLL_MS));
        return Ok(());
    }
    let pos = step_position(table, spec.origin_ms, clock.now_ms());
    if *last_step != Some(pos.index) {
        // A step counts as sent once the server confirmed it; a failed one is retried on the
        // new connection if it is still the current step.
        s.frame(spec, pos.on, stop)?;
        s.confirm()?;
        *last_step = Some(pos.index);
    }
    clock.sleep_until_ms(pos.ends_at_ms);
    if stopped(stop) {
        return Err(SessionError::Stopped);
    }
    Ok(())
}
