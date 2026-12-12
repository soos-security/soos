//! Base-off for saving modes (Part 3b §3b.3, ITA50): a device whose active mode auto-saves
//! falls back to that saved base between updates, so its base is set to black once at the
//! alarm start and restored at the end. Pure: no I/O.

use crate::driver::Plan;
use crate::sdk::codec::{Controller, Mode};

/// The settle after the base-off, before the drivers start (OpenRGB merges updates
/// asynchronously).
pub const BASE_OFF_SETTLE_MS: u64 = 300;

/// The durable base copy file name in `Options.state_dir` (§3b.3a).
pub const BASE_COPY_FILE_NAME: &str = "lights-base.json";

/// The one base-off write of a device at the alarm start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseOff {
    /// The active (saving) mode index, written back with `UPDATEMODE`.
    pub mode_index: usize,
    /// The active mode as read; for a mode-specific colour mode its `colors` are all 0.
    pub mode: Mode,
    /// `Some(n)`: send `UPDATELEDS` with `n` black colours first (per-LED active mode).
    pub black_leds: Option<usize>,
}

/// `Some` iff: the plan is `PerLed` or `ModeColor`; the active mode exists and has
/// `MODE_FLAG_AUTOMATIC_SAVE`; the plan's mode index differs from the active mode index; the
/// active mode's `color_mode` is PER_LED (`black_leds = Some(leds.len())`, `<= MAX_LEDS`) or
/// MODE_SPECIFIC (`colors` set to 0, `black_leds = None`); and its colours are not already all
/// black. Any other `color_mode` (NONE, RANDOM): `None`.
///
/// Phase 2 stub: always `None`.
#[must_use]
pub fn base_off(c: &Controller, plan: &Plan) -> Option<BaseOff> {
    let _ = (c, plan);
    None
}
