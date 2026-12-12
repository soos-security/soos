//! FIDO device discovery through sysfs, bounded and read-only.
//!
//! A FIDO authenticator's HID report descriptor declares the usage page `0xF1D0` with usage
//! `0x01` (CTAP 2.1 §11.2.8.1). The kernel exposes each descriptor at
//! `/sys/class/hidraw/hidrawN/device/report_descriptor`, so discovery needs no ioctl, no udev
//! library and no `unsafe`. The lock on removal polls this list: the armed key's device
//! disappearing is the removal.
//!
//! A device is bound by its stable identity (review MINOR-3 of #817), not by its reused
//! `hidrawN` name: the canonical sysfs path of `hidrawN/device`, which ends with the HID
//! device name `BBBB:VVVV:PPPP.NNNN` whose instance number the kernel never reuses while it
//! runs. Another key (or the same key plugged in again) on the same `hidrawN` is a different
//! identity, so it never stands in for the armed one.

use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use soos_hwkey::DeviceState;

/// The sysfs class directory.
pub const SYSFS_HIDRAW: &str = "/sys/class/hidraw";
/// Most hidraw entries examined.
pub const MAX_HIDRAW_ENTRIES: usize = 256;
/// Largest report descriptor read (the HID maximum is 4096 bytes).
pub const MAX_REPORT_DESCRIPTOR_LEN: usize = 4096;
/// The FIDO Alliance usage page.
pub const FIDO_USAGE_PAGE: u32 = 0xf1d0;
/// The CTAPHID usage.
pub const FIDO_USAGE_CTAPHID: u32 = 0x01;
/// Longest canonical device path kept as an identity.
pub const MAX_DEVICE_PATH_LEN: usize = 1024;

/// A discovery failure; never carries a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DiscoveryError {
    /// More than [`MAX_HIDRAW_ENTRIES`] entries.
    #[error("too many hidraw devices")]
    TooManyEntries,
    /// The class directory could not be read.
    #[error("hidraw class directory unreadable: {0:?}")]
    Io(ErrorKind),
}

/// The stable identity of one plugged-in HID device: the canonical sysfs path of its
/// `device` link. Never logged (it names the USB port and the vendor).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceIdentity(PathBuf);

impl DeviceIdentity {
    /// The identity of a canonical device path (tests build fake sysfs trees).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }
}

impl fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceIdentity(<redacted>)")
    }
}

/// One FIDO hidraw device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FidoDevice {
    node: String,
    identity: DeviceIdentity,
}

impl FidoDevice {
    /// The node name, `hidrawN`.
    #[must_use]
    pub fn node(&self) -> &str {
        &self.node
    }

    /// The stable identity of the device behind the node.
    #[must_use]
    pub fn identity(&self) -> &DeviceIdentity {
        &self.identity
    }

    /// `/dev/hidrawN`.
    #[must_use]
    pub fn dev_path(&self) -> PathBuf {
        Path::new("/dev").join(&self.node)
    }
}

/// `hidraw` followed by 1 to 5 digits.
fn is_hidraw_node(name: &str) -> bool {
    name.strip_prefix("hidraw")
        .is_some_and(|n| (1..=5).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a HID report descriptor declares the FIDO usage page and CTAPHID usage before its
/// first collection. Short items only; a long item or a truncated item ends the scan (`false`).
#[must_use]
pub fn is_fido_report_descriptor(descriptor: &[u8]) -> bool {
    let mut usage_page: Option<u32> = None;
    let mut rest = descriptor;
    while let Some((&prefix, tail)) = rest.split_first() {
        if prefix == 0xfe {
            return false;
        }
        let size = match prefix & 0x03 {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if tail.len() < size {
            return false;
        }
        let (data, next) = tail.split_at(size);
        let value = data
            .iter()
            .rev()
            .fold(0u32, |acc, b| (acc << 8) | u32::from(*b));
        match prefix & 0xfc {
            // Global Usage Page.
            0x04 => usage_page = Some(value),
            // Local Usage (a 4-byte usage carries its own page in the high half).
            0x08 => {
                let (page, usage) = if size == 4 {
                    (Some(value >> 16), value & 0xffff)
                } else {
                    (usage_page, value)
                };
                return page == Some(FIDO_USAGE_PAGE) && usage == FIDO_USAGE_CTAPHID;
            }
            // Main Collection before any usage.
            0xa0 => return false,
            _ => {}
        }
        rest = next;
    }
    false
}

/// Reads at most [`MAX_REPORT_DESCRIPTOR_LEN`] bytes of one descriptor. `Err(true)` when the
/// entry vanished (`NotFound`), `Err(false)` for any other failure.
fn read_descriptor(path: &Path) -> Result<Vec<u8>, bool> {
    let file = File::open(path).map_err(|e| e.kind() == ErrorKind::NotFound)?;
    let limit = u64::try_from(MAX_REPORT_DESCRIPTOR_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.kind() == ErrorKind::NotFound)?;
    if bytes.len() > MAX_REPORT_DESCRIPTOR_LEN {
        // Not a usable key, and not a read failure either.
        return Ok(Vec::new());
    }
    Ok(bytes)
}

/// The canonical path of `entry/device`, bounded. `Err(true)` when it vanished.
fn read_identity(entry: &Path) -> Result<DeviceIdentity, bool> {
    let path =
        fs::canonicalize(entry.join("device")).map_err(|e| e.kind() == ErrorKind::NotFound)?;
    if path.as_os_str().len() > MAX_DEVICE_PATH_LEN {
        return Err(false);
    }
    Ok(DeviceIdentity(path))
}

/// The result of one bounded scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// The FIDO devices, sorted by node name.
    pub devices: Vec<FidoDevice>,
    /// Some `hidrawN` entry could not be read (other than vanishing): a device missing from
    /// [`Self::devices`] may still be there.
    pub incomplete: bool,
}

/// Scans `class_dir` (normally [`SYSFS_HIDRAW`]).
///
/// # Errors
/// [`DiscoveryError`]. A missing class directory is an empty, complete scan (no HID support
/// loaded).
pub fn scan(class_dir: &Path) -> Result<Scan, DiscoveryError> {
    let entries = match fs::read_dir(class_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Scan {
                devices: Vec::new(),
                incomplete: false,
            })
        }
        Err(error) => return Err(DiscoveryError::Io(error.kind())),
    };
    let mut devices = Vec::new();
    let mut incomplete = false;
    for (index, entry) in entries.enumerate() {
        if index >= MAX_HIDRAW_ENTRIES {
            return Err(DiscoveryError::TooManyEntries);
        }
        let Ok(entry) = entry else {
            incomplete = true;
            continue;
        };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_hidraw_node(&name) {
            continue;
        }
        let path = entry.path();
        let descriptor = match read_descriptor(&path.join("device").join("report_descriptor")) {
            Ok(descriptor) => descriptor,
            Err(vanished) => {
                incomplete |= !vanished;
                continue;
            }
        };
        if !is_fido_report_descriptor(&descriptor) {
            continue;
        }
        match read_identity(&path) {
            Ok(identity) => devices.push(FidoDevice {
                node: name,
                identity,
            }),
            Err(vanished) => incomplete |= !vanished,
        }
    }
    devices.sort();
    Ok(Scan {
        devices,
        incomplete,
    })
}

/// The FIDO devices under `class_dir` (normally [`SYSFS_HIDRAW`]), sorted by node name. An
/// entry whose descriptor cannot be read is skipped (it is not a usable key).
///
/// # Errors
/// [`DiscoveryError`]. A missing class directory is an empty list (no HID support loaded).
pub fn discover(class_dir: &Path) -> Result<Vec<FidoDevice>, DiscoveryError> {
    scan(class_dir).map(|scan| scan.devices)
}

/// Whether the device of `identity` is still a FIDO device under `class_dir` (the removal
/// poll; review MINOR-2 of #817). [`DeviceState::Unknown`] when sysfs cannot be read or an
/// entry could not be examined while the device was not found: an unreadable sysfs is not a
/// removal (owner decision of 2026-12-12), the caller keeps the key as present and shows
/// `unknown`. A node now held by another device is [`DeviceState::Absent`].
#[must_use]
pub fn still_present(class_dir: &Path, identity: &DeviceIdentity) -> DeviceState {
    match scan(class_dir) {
        Err(_) => DeviceState::Unknown,
        Ok(scan) if scan.devices.iter().any(|d| d.identity() == identity) => DeviceState::Present,
        Ok(scan) if scan.incomplete => DeviceState::Unknown,
        Ok(_) => DeviceState::Absent,
    }
}

/// Longest `hidrawN/dev` file read (`"MAJ:MIN\n"`).
const MAX_DEV_FILE_LEN: u64 = 32;

/// Parses a sysfs `dev` file `"MAJ:MIN"` (a trailing newline allowed).
fn parse_dev_numbers(text: &str) -> Option<(u64, u64)> {
    let (major, minor) = text.trim_end_matches('\n').split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(major) || !digits(minor) {
        return None;
    }
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// Checks that the node `device` was opened as is still the device the scan found (review
/// MINOR-4 of #817): the opened descriptor's device number `rdev` must equal the one sysfs gives
/// for `hidrawN`, and `hidrawN/device` must still resolve to the scanned identity. While the
/// descriptor is held open, the kernel cannot hand that device number to another device, so a
/// key plugged in between the scan and the open is refused instead of being used.
///
/// # Errors
/// [`AuthenticatorError::DeviceRemoved`] for a mismatch or an unreadable entry.
pub fn check_opened_identity(
    class_dir: &Path,
    device: &FidoDevice,
    rdev_major: u64,
    rdev_minor: u64,
) -> Result<(), crate::authenticator::AuthenticatorError> {
    use crate::authenticator::AuthenticatorError;
    let entry = class_dir.join(&device.node);
    let mut text = String::new();
    File::open(entry.join("dev"))
        .and_then(|f| f.take(MAX_DEV_FILE_LEN).read_to_string(&mut text))
        .map_err(|_| AuthenticatorError::DeviceRemoved)?;
    if parse_dev_numbers(&text) != Some((rdev_major, rdev_minor)) {
        return Err(AuthenticatorError::DeviceRemoved);
    }
    match read_identity(&entry) {
        Ok(identity) if identity == device.identity => Ok(()),
        _ => Err(AuthenticatorError::DeviceRemoved),
    }
}

/// Opens `/dev/hidrawN` of `device` and verifies its identity on the opened descriptor
/// ([`check_opened_identity`]); the production way to open a scanned key.
///
/// # Errors
/// The errors of [`crate::transport::HidrawDevice::open`] and [`check_opened_identity`].
pub fn open_verified(
    class_dir: &Path,
    device: &FidoDevice,
) -> Result<crate::transport::HidrawDevice, crate::authenticator::AuthenticatorError> {
    let opened = crate::transport::HidrawDevice::open(&device.dev_path())?;
    let (major, minor) = opened.device_numbers()?;
    check_opened_identity(class_dir, device, major, minor)?;
    Ok(opened)
}
