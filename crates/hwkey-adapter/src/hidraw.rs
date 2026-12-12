//! FIDO device discovery through sysfs, bounded and read-only.
//!
//! A FIDO authenticator's HID report descriptor declares the usage page `0xF1D0` with usage
//! `0x01` (CTAP 2.1 §11.2.8.1). The kernel exposes each descriptor at
//! `/sys/class/hidraw/hidrawN/device/report_descriptor`, so discovery needs no ioctl, no udev
//! library and no `unsafe`. The lock on removal polls this list: the armed key's node
//! disappearing is the removal.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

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

/// One FIDO hidraw device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FidoDevice {
    node: String,
}

impl FidoDevice {
    /// The node name, `hidrawN`.
    #[must_use]
    pub fn node(&self) -> &str {
        &self.node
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

/// Reads at most [`MAX_REPORT_DESCRIPTOR_LEN`] bytes of one descriptor.
fn read_descriptor(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let limit = u64::try_from(MAX_REPORT_DESCRIPTOR_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_REPORT_DESCRIPTOR_LEN).then_some(bytes)
}

/// The FIDO devices under `class_dir` (normally [`SYSFS_HIDRAW`]), sorted by node name. An
/// entry whose descriptor cannot be read is skipped (it is not a usable key).
///
/// # Errors
/// [`DiscoveryError`]. A missing class directory is an empty list (no HID support loaded).
pub fn discover(class_dir: &Path) -> Result<Vec<FidoDevice>, DiscoveryError> {
    let entries = match fs::read_dir(class_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(DiscoveryError::Io(error.kind())),
    };
    let mut devices = Vec::new();
    for (index, entry) in entries.enumerate() {
        if index >= MAX_HIDRAW_ENTRIES {
            return Err(DiscoveryError::TooManyEntries);
        }
        let Ok(entry) = entry else { continue };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_hidraw_node(&name) {
            continue;
        }
        let descriptor = entry.path().join("device").join("report_descriptor");
        if read_descriptor(&descriptor).is_some_and(|d| is_fido_report_descriptor(&d)) {
            devices.push(FidoDevice { node: name });
        }
    }
    devices.sort();
    Ok(devices)
}

/// Whether `node` is still a FIDO device under `class_dir` (the removal poll). A discovery
/// failure reads as present: an unreadable sysfs is not a removal, and the lock only ever
/// removes rights, so a missed lock is the behaviour without the feature.
#[must_use]
pub fn still_present(class_dir: &Path, node: &str) -> bool {
    discover(class_dir).map_or(true, |devices| devices.iter().any(|d| d.node() == node))
}
