//! Base-off for saving modes (Part 3b §3b.3, ITA50): a device whose active mode auto-saves
//! falls back to that saved base between updates, so its base is set to black once at the
//! alarm start and restored at the end. Pure: no I/O.

use crate::driver::{auto_saves, Plan};
use crate::sdk::codec::{
    Controller, Mode, MAX_LEDS, MODE_COLORS_MODE_SPECIFIC, MODE_COLORS_PER_LED,
};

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

/// Whether every colour is black (the low 24 bits; an empty list counts as black).
fn all_black(colors: &[u32]) -> bool {
    colors.iter().all(|c| c & 0x00FF_FFFF == 0)
}

/// `Some` iff: the plan is `PerLed` or `ModeColor`; the active mode exists and has
/// `MODE_FLAG_AUTOMATIC_SAVE`; the plan's mode index differs from the active mode index; the
/// active mode's `color_mode` is PER_LED (`black_leds = Some(leds.len())`, `<= MAX_LEDS`) or
/// MODE_SPECIFIC (`colors` set to 0, `black_leds = None`); and its colours are not already all
/// black. Any other `color_mode` (NONE, RANDOM): `None`.
#[must_use]
pub fn base_off(c: &Controller, plan: &Plan) -> Option<BaseOff> {
    let plan_index = match plan {
        Plan::PerLed { mode_index, .. } | Plan::ModeColor { mode_index, .. } => *mode_index,
        Plan::CustomMode | Plan::Skip => return None,
    };
    let active = c.modes.get(c.active_mode)?;
    if !auto_saves(active) || plan_index == c.active_mode {
        return None;
    }
    match active.color_mode {
        MODE_COLORS_PER_LED => {
            if all_black(&c.colors) || c.leds.is_empty() || c.leds.len() > MAX_LEDS {
                return None;
            }
            Some(BaseOff {
                mode_index: c.active_mode,
                mode: active.clone(),
                black_leds: Some(c.leds.len()),
            })
        }
        MODE_COLORS_MODE_SPECIFIC => {
            if all_black(&active.colors) {
                return None;
            }
            let mut mode = active.clone();
            mode.colors = vec![0; mode.colors.len()];
            Some(BaseOff {
                mode_index: c.active_mode,
                mode,
                black_leds: None,
            })
        }
        _ => None,
    }
}
