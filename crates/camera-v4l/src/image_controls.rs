//! Pinned image controls of the capture node (security review 2026-11-10 G301-01, GitHub #537;
//! batch 14, GitHub #491).
//!
//! V4L2/UVC controls are device-global and persist across the daemon's close and reopen, so
//! another account with access to the node (udev `uaccess`, group `video`) could darken the
//! stream or retune the exposure behind the daemon. The capture supervisor records the
//! exposure-related controls listed in [`PINNED_IMAGE_CONTROLS`] at its first accepted open and,
//! at every later open, restores any control whose value changed before the stream starts; a
//! control that cannot be restored refuses the stream (camera not ready, password fallback).
//!
//! Only readable, writable, active, non-volatile integer, boolean and menu controls take part
//! (an inactive control, such as the absolute exposure while auto exposure runs, changes on its
//! own). Everything here is bounded: 9 ids, at most 18 ioctls per read.

use std::os::raw::c_void;

/// `V4L2_CID_BRIGHTNESS`.
pub const V4L2_CID_BRIGHTNESS: u32 = 0x0098_0900;
/// `V4L2_CID_CONTRAST`.
pub const V4L2_CID_CONTRAST: u32 = 0x0098_0901;
/// `V4L2_CID_SATURATION`.
pub const V4L2_CID_SATURATION: u32 = 0x0098_0902;
/// `V4L2_CID_AUTOGAIN`.
pub const V4L2_CID_AUTOGAIN: u32 = 0x0098_0912;
/// `V4L2_CID_GAIN`.
pub const V4L2_CID_GAIN: u32 = 0x0098_0913;
/// `V4L2_CID_BACKLIGHT_COMPENSATION`.
pub const V4L2_CID_BACKLIGHT_COMPENSATION: u32 = 0x0098_091c;
/// `V4L2_CID_EXPOSURE_AUTO`.
pub const V4L2_CID_EXPOSURE_AUTO: u32 = 0x009a_0901;
/// `V4L2_CID_EXPOSURE_ABSOLUTE`.
pub const V4L2_CID_EXPOSURE_ABSOLUTE: u32 = 0x009a_0902;
/// `V4L2_CID_EXPOSURE_AUTO_PRIORITY`.
pub const V4L2_CID_EXPOSURE_AUTO_PRIORITY: u32 = 0x009a_0903;

/// Controls pinned by the supervisor, in restore order: the automatic modes first, so a
/// restored auto mode makes its manual control inactive before that control is compared.
pub const PINNED_IMAGE_CONTROLS: [u32; 9] = [
    V4L2_CID_EXPOSURE_AUTO,
    V4L2_CID_AUTOGAIN,
    V4L2_CID_EXPOSURE_AUTO_PRIORITY,
    V4L2_CID_EXPOSURE_ABSOLUTE,
    V4L2_CID_GAIN,
    V4L2_CID_BRIGHTNESS,
    V4L2_CID_CONTRAST,
    V4L2_CID_SATURATION,
    V4L2_CID_BACKLIGHT_COMPENSATION,
];

/// `V4L2_CTRL_FLAG_*` bits that exclude a control from the pin.
const EXCLUDED_FLAGS: u32 = 0x0001 // DISABLED
    | 0x0004 // READ_ONLY
    | 0x0010 // INACTIVE
    | 0x0040 // WRITE_ONLY
    | 0x0080; // VOLATILE

/// `V4L2_CTRL_TYPE_*` values whose current value is one `__s32`.
const SCALAR_TYPES: [u32; 4] = [
    1, // INTEGER
    2, // BOOLEAN
    3, // MENU
    9, // INTEGER_MENU
];

/// One control value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageControlValue {
    /// `V4L2_CID_*` id, one of [`PINNED_IMAGE_CONTROLS`] in a snapshot.
    pub id: u32,
    /// Current value.
    pub value: i32,
}

/// Values of the pinned controls a node exposes: ids from [`PINNED_IMAGE_CONTROLS`] only, once
/// each, in that order (at most 9 values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageControlSnapshot {
    values: Vec<ImageControlValue>,
}

impl ImageControlSnapshot {
    /// Keeps the first value of each pinned id, in [`PINNED_IMAGE_CONTROLS`] order; other ids
    /// are dropped.
    pub fn from_values(values: impl IntoIterator<Item = ImageControlValue>) -> Self {
        let mut found: [Option<i32>; PINNED_IMAGE_CONTROLS.len()] =
            [None; PINNED_IMAGE_CONTROLS.len()];
        for value in values {
            let slot = PINNED_IMAGE_CONTROLS
                .iter()
                .position(|&id| id == value.id)
                .and_then(|index| found.get_mut(index));
            if let Some(slot @ None) = slot {
                *slot = Some(value.value);
            }
        }
        Self {
            values: PINNED_IMAGE_CONTROLS
                .iter()
                .zip(found)
                .filter_map(|(&id, value)| value.map(|value| ImageControlValue { id, value }))
                .collect(),
        }
    }

    /// The values, in pinned order.
    pub fn values(&self) -> &[ImageControlValue] {
        &self.values
    }

    /// Whether no pinned control was readable.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn get(&self, id: u32) -> Option<i32> {
        self.values
            .iter()
            .find(|value| value.id == id)
            .map(|value| value.value)
    }
}

/// Baseline values (in pinned order) of every control present in both snapshots whose current
/// value differs. A control missing from either side never counts: it is unsupported, inactive
/// (driven by an automatic mode) or unreadable now.
pub fn changed_controls(
    baseline: &ImageControlSnapshot,
    current: &ImageControlSnapshot,
) -> Vec<ImageControlValue> {
    baseline
        .values()
        .iter()
        .filter(|pinned| {
            current
                .get(pinned.id)
                .is_some_and(|value| value != pinned.value)
        })
        .copied()
        .collect()
}

/// Stable name of a pinned control for logs; `"unknown"` for any other id.
pub const fn control_name(id: u32) -> &'static str {
    match id {
        V4L2_CID_BRIGHTNESS => "brightness",
        V4L2_CID_CONTRAST => "contrast",
        V4L2_CID_SATURATION => "saturation",
        V4L2_CID_AUTOGAIN => "autogain",
        V4L2_CID_GAIN => "gain",
        V4L2_CID_BACKLIGHT_COMPENSATION => "backlight_compensation",
        V4L2_CID_EXPOSURE_AUTO => "exposure_auto",
        V4L2_CID_EXPOSURE_ABSOLUTE => "exposure_absolute",
        V4L2_CID_EXPOSURE_AUTO_PRIORITY => "exposure_auto_priority",
        _ => "unknown",
    }
}

/// Kernel ABI of `struct v4l2_queryctrl` (`include/uapi/linux/videodev2.h`).
#[repr(C)]
struct V4l2QueryCtrl {
    id: u32,
    kind: u32,
    name: [u8; 32],
    minimum: i32,
    maximum: i32,
    step: i32,
    default_value: i32,
    flags: u32,
    reserved: [u32; 2],
}

/// Kernel ABI of `struct v4l2_control`.
#[repr(C)]
struct V4l2Control {
    id: u32,
    value: i32,
}

/// Whether the pinned control `id` takes part on this node (`VIDIOC_QUERYCTRL`).
fn control_is_pinnable(fd: i32, id: u32) -> bool {
    let mut query = V4l2QueryCtrl {
        id,
        kind: 0,
        name: [0; 32],
        minimum: 0,
        maximum: 0,
        step: 0,
        default_value: 0,
        flags: 0,
        reserved: [0; 2],
    };
    // SAFETY: `fd` is the descriptor of an open V4L2 node owned by the caller for the whole
    // call. `query` is a `#[repr(C)]` mirror of `struct v4l2_queryctrl` (layout asserted by the
    // unit test below), exclusively borrowed for the call; the kernel reads and writes exactly
    // that struct and keeps no pointer after returning.
    let result = unsafe {
        v4l::v4l2::ioctl(
            fd,
            v4l::v4l2::vidioc::VIDIOC_QUERYCTRL,
            std::ptr::from_mut(&mut query).cast::<c_void>(),
        )
    };
    result.is_ok()
        && query.id == id
        && query.flags & EXCLUDED_FLAGS == 0
        && SCALAR_TYPES.contains(&query.kind)
}

/// `VIDIOC_G_CTRL` of `id`.
fn get_control(fd: i32, id: u32) -> std::io::Result<i32> {
    let mut control = V4l2Control { id, value: 0 };
    // SAFETY: `fd` is the descriptor of an open V4L2 node owned by the caller for the whole
    // call. `control` is a `#[repr(C)]` mirror of `struct v4l2_control` (layout asserted below),
    // exclusively borrowed for the call; the kernel keeps no pointer after returning.
    unsafe {
        v4l::v4l2::ioctl(
            fd,
            v4l::v4l2::vidioc::VIDIOC_G_CTRL,
            std::ptr::from_mut(&mut control).cast::<c_void>(),
        )
    }?;
    Ok(control.value)
}

/// Reads the pinned controls of the node open on `fd`: each id that is supported, readable,
/// writable, active, non-volatile and scalar, and whose value reads back. Never fails: a control
/// that cannot be queried or read is left out.
pub(crate) fn read_pinned_controls(fd: i32) -> ImageControlSnapshot {
    ImageControlSnapshot::from_values(PINNED_IMAGE_CONTROLS.iter().filter_map(|&id| {
        if !control_is_pinnable(fd, id) {
            return None;
        }
        get_control(fd, id)
            .ok()
            .map(|value| ImageControlValue { id, value })
    }))
}

/// `VIDIOC_S_CTRL` of `id` to `value` on the node open on `fd`.
pub(crate) fn write_control(fd: i32, id: u32, value: i32) -> std::io::Result<()> {
    let mut control = V4l2Control { id, value };
    // SAFETY: `fd` is the descriptor of an open V4L2 node owned by the caller for the whole
    // call. `control` is a `#[repr(C)]` mirror of `struct v4l2_control` (layout asserted below),
    // exclusively borrowed for the call; the kernel keeps no pointer after returning.
    unsafe {
        v4l::v4l2::ioctl(
            fd,
            v4l::v4l2::vidioc::VIDIOC_S_CTRL,
            std::ptr::from_mut(&mut control).cast::<c_void>(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CRR6: the mirror structs and request codes match the kernel ABI.
    #[test]
    #[allow(
        clippy::useless_conversion,
        reason = "the request type is `c_ulong`, which is `u64` on 64-bit targets only"
    )]
    fn test_crr6_control_structs_match_the_kernel_abi() {
        assert_eq!(size_of::<V4l2QueryCtrl>(), 68);
        assert_eq!(std::mem::offset_of!(V4l2QueryCtrl, kind), 4);
        assert_eq!(std::mem::offset_of!(V4l2QueryCtrl, minimum), 40);
        assert_eq!(std::mem::offset_of!(V4l2QueryCtrl, flags), 56);
        assert_eq!(size_of::<V4l2Control>(), 8);
        let code = |request: v4l::v4l2::vidioc::_IOC_TYPE| u64::try_from(request).unwrap_or(0);
        assert_eq!(code(v4l::v4l2::vidioc::VIDIOC_QUERYCTRL), 0xC044_5624);
        assert_eq!(code(v4l::v4l2::vidioc::VIDIOC_G_CTRL), 0xC008_561B);
        assert_eq!(code(v4l::v4l2::vidioc::VIDIOC_S_CTRL), 0xC008_561C);
    }

    /// CRR6: a descriptor that is not a V4L2 node yields an empty snapshot, never a panic.
    #[test]
    fn test_crr6_invalid_descriptor_reads_nothing() {
        assert!(read_pinned_controls(-1).is_empty());
        assert!(write_control(-1, V4L2_CID_GAIN, 0).is_err());
    }
}
