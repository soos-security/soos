//! Devices OpenRGB cannot read (Part 3b §3b.4, ITA51): OpenRGB 1.0rc3 reports an unwritten
//! controller as its active mode with every colour black; such a device is put back to white
//! in a non-saving per-LED mode after the alarm instead of the black snapshot. Pure: no I/O.

use crate::record::{snapshot, RecordDevice};
use crate::sdk::codec::{CodecError, Controller};

/// The colour written to an unreadable device after the alarm (`0x00BBGGRR`, white).
pub const AFTER_WHITE: u32 = 0x00FF_FFFF;

/// `probe list` line of a readable device.
pub const AFTER_LINE_CURRENT: &str = "  after the alarm: restored to its current state";
/// `probe list` line of an unreadable device with a non-saving per-LED mode.
pub const AFTER_LINE_WHITE: &str = "  after the alarm: lighting not readable by OpenRGB: set to white after the alarm (replug or power-cycle the device for its onboard profile)";
/// `probe list` line of an unreadable device without a non-saving per-LED mode.
pub const AFTER_LINE_LEFT_DARK: &str = "  after the alarm: lighting not readable by OpenRGB and no non-saving per-LED mode: left dark after the alarm (replug or power-cycle the device for its onboard profile)";
/// `probe list` second line of a device that gets a base-off.
pub const AFTER_LINE_SAVING_BASE: &str =
    "  saving base: set to black at the alarm start and restored at the end";

/// The active mode exists and is per-LED (`driver::is_per_led`), the device has at least one
/// LED, and every colour is black (`c & 0x00FF_FFFF == 0`; an empty list counts as black).
///
/// Phase 2 stub: always `false`.
#[must_use]
pub fn is_unreadable(c: &Controller) -> bool {
    let _ = c;
    false
}

/// What a device is restored to after the alarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterState {
    /// Readable: the snapshot as read (Part 3).
    Current,
    /// Unreadable: this non-saving per-LED mode, every LED white.
    White {
        /// The white mode index.
        mode_index: usize,
    },
    /// Unreadable, no non-saving per-LED mode: ends on its strobe-off frame (WARN).
    LeftDark,
}

/// The after-state of a device as read.
///
/// Phase 2 stub: always [`AfterState::Current`].
#[must_use]
pub fn after_state(c: &Controller) -> AfterState {
    let _ = c;
    AfterState::Current
}

/// `snapshot(c, protocol)` for `Current` and `LeftDark`; for `White`: same `id`/`id_stable`,
/// `mode_index` = the white mode, `mode` = its record as reported with `brightness =
/// brightness_max` when `MODE_FLAG_HAS_BRIGHTNESS`, `colors = vec![AFTER_WHITE; leds.len()]`
/// (`<= MAX_LEDS`, else `CodecError::Bound`).
///
/// Phase 2 stub: the plain snapshot with [`AfterState::Current`].
///
/// # Errors
/// A [`CodecError`] when the entry cannot be encoded or is above its bounds.
pub fn snapshot_for_restore(
    c: &Controller,
    protocol: u32,
) -> Result<(RecordDevice, AfterState), CodecError> {
    Ok((snapshot(c, protocol)?, AfterState::Current))
}
