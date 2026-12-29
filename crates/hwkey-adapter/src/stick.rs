//! Plain-stick I/O (GitHub #817 PR 4; ADR 2026-12-18 "Physical Security Key Plain-Stick I/O").
//!
//! A plain USB stick is a weak, copyable factor that the daemon accepts only together with the
//! face (`key_and_face` with `[hwkey] plain_stick`). Its pad lives in one small file,
//! [`PAD_FILE_NAME`], at the root of a filesystem identified by its UUID:
//!
//! - [`StickLocator::locate`] maps the UUID to the mounted filesystem with read-only lookups:
//!   the `/dev/disk/by-uuid/<uuid>` link (udev) names the block device, `/sys/class/block/<name>/dev`
//!   gives its `major:minor`, and `/proc/self/mountinfo` gives the mounts of that device whose
//!   root is the filesystem root. Nothing is ever mounted here: the desktop's automounter
//!   (or the owner) mounts the stick; an unplugged or unmounted stick is
//!   [`StickIoError::NotPresent`]. Every read is bounded before it is allocated.
//! - The production locator ([`StickLocator::system`]) also checks, on the opened mount point,
//!   that it is the root of a mount found in the table (its `..` leaves the device, and
//!   `/proc/self/fdinfo/<fd>` names that mount), so a directory inside the stick or another
//!   mount swapped in after the lookup is [`StickIoError::NotMountRoot`] (GitHub #817 PR 5).
//!   A stick can be listed more than once, and the first line can be a mount hidden under
//!   another one (the self-bind of `ReadWritePaths=`): every listed mount is tried, up to
//!   [`MAX_STICK_MOUNTS`], and the table is read again while the accepted one is held open
//!   (GitHub #930).
//! - [`StickMount`] reads and writes the pad file with `O_NOFOLLOW`: a symbolic link is refused,
//!   never followed, and the opened file must live on the device of the volume (`st_dev` equal
//!   to its `major:minor`), so a path trick can never make the daemon read or write anything
//!   but the enrolled filesystem. A write goes through a `create_new` temporary file, `sync_all`,
//!   `rename` and a directory sync, and is read back before it counts.
//! - [`unlock_with_stick`] locates the stick first, lets the caller claim it (the daemon's
//!   per-stick guard), then runs the rotation under that stick's rotation lock: the verification (a clone detection
//!   included) and the pending pad are persisted to the store before the stick is written, and
//!   the rotation is committed only after the new pad is read back from the stick. Only that
//!   commit yields the [`CommittedStick`] the mode decision accepts.
//! - [`enroll_stick`] writes the first pad, then the record; nothing is stored on any failure.
//!
//! Pad bytes are zeroized after use; nothing is logged here and errors carry no path, UUID,
//! key id or pad.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use soos_hwkey::{
    decode_stick_pad, encode_stick_pad, CommittedStick, CredentialRecord, KeyId, Label, PadError,
    PadSecret, StickPad, UserName, VolumeId, MAX_PAD_FILE_LEN,
};
use zeroize::Zeroizing;

use crate::store_file::{CredentialStoreFile, StoreFileError};

/// udev's filesystem UUID links.
pub const SYSTEM_BY_UUID: &str = "/dev/disk/by-uuid";
/// The sysfs block class (each entry has a `dev` file `major:minor`).
pub const SYSTEM_SYS_BLOCK: &str = "/sys/class/block";
/// The mount table of the daemon's own mount namespace.
pub const SYSTEM_MOUNTINFO: &str = "/proc/self/mountinfo";
/// Where the mount id of an open descriptor is read (`<dir>/<fd>`, line `mnt_id:`).
const PROC_FDINFO: &str = "/proc/self/fdinfo";
/// Largest `fdinfo` file read.
const MAX_FDINFO_BYTES: usize = 4096;
/// The pad file at the root of the stick's filesystem.
pub const PAD_FILE_NAME: &str = ".soos-hwkey-pad";
/// The temporary file of an in-flight pad write.
pub const PAD_TEMP_NAME: &str = ".soos-hwkey-pad.tmp";
/// Mode of a pad file created by soos (a FAT stick ignores it).
pub const PAD_FILE_MODE: u32 = 0o600;
/// Largest mount table read.
pub const MAX_MOUNTINFO_BYTES: usize = 1024 * 1024;
/// Most mount table lines read.
pub const MAX_MOUNTINFO_LINES: usize = 8192;
/// Most mounts of one stick kept from the table and tried.
pub const MAX_STICK_MOUNTS: usize = 16;
/// Largest sysfs `dev` file read.
const MAX_SYSFS_DEV_BYTES: usize = 32;
/// Longest block device name accepted from a by-uuid link.
const MAX_DEVICE_NAME_LEN: usize = 64;

/// A refused plain-stick operation; fixed English reason classes, no path or value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StickIoError {
    /// The filesystem is not plugged in, or not mounted at its root.
    #[error("plain stick is not plugged in or not mounted")]
    NotPresent,
    /// The filesystem holds no pad file.
    #[error("plain stick holds no soos pad")]
    NoPad,
    /// An entry is a symbolic link.
    #[error("plain stick entry is a symbolic link")]
    Symlink,
    /// An entry has the wrong file type.
    #[error("plain stick entry has the wrong type")]
    WrongType,
    /// The file is not on the device of the enrolled filesystem.
    #[error("plain stick file is not on the enrolled filesystem")]
    WrongDevice,
    /// An input is larger than its bound.
    #[error("plain stick input is too large")]
    TooLarge,
    /// An input is not in its expected form.
    #[error("plain stick input is malformed")]
    Malformed,
    /// The mount point is not the root of a mount listed for the volume (a directory inside
    /// the filesystem, or a mount swapped in after the lookup).
    #[error("plain stick mount point is not the root of its filesystem")]
    NotMountRoot,
    /// Another I/O failure.
    #[error("plain stick I/O failed: {0:?}")]
    Io(ErrorKind),
}

impl From<std::io::Error> for StickIoError {
    fn from(error: std::io::Error) -> Self {
        if error.raw_os_error() == Some(libc::ELOOP) {
            Self::Symlink
        } else {
            Self::Io(error.kind())
        }
    }
}

/// A block device number.
type Device = (u64, u64);

/// Finds the mounted filesystem of a [`VolumeId`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickLocator {
    by_uuid: PathBuf,
    sys_block: PathBuf,
    mountinfo: PathBuf,
    mount_root_check: bool,
}

impl StickLocator {
    /// A locator over the given roots (temporary directories in tests). Performs no I/O. It
    /// does not check that the mount point is the root of its mount (a fake mount table
    /// names ordinary directories); [`Self::with_mount_root_check`] turns the check on, and
    /// [`Self::system`] always has it.
    #[must_use]
    pub fn new(
        by_uuid: impl Into<PathBuf>,
        sys_block: impl Into<PathBuf>,
        mountinfo: impl Into<PathBuf>,
    ) -> Self {
        Self {
            by_uuid: by_uuid.into(),
            sys_block: sys_block.into(),
            mountinfo: mountinfo.into(),
            mount_root_check: false,
        }
    }

    /// Checks, on every opened mount point, that it is the root of the mount the table named:
    /// its `..` is on another device (or is itself: the namespace root), the mount id of the
    /// open descriptor (`/proc/self/fdinfo`) is the id of that table line, and the table read
    /// again still lists that id with the stick's device and the filesystem root. Otherwise
    /// [`StickIoError::NotMountRoot`].
    #[must_use]
    pub fn with_mount_root_check(mut self) -> Self {
        self.mount_root_check = true;
        self
    }

    /// The production locator ([`SYSTEM_BY_UUID`], [`SYSTEM_SYS_BLOCK`], [`SYSTEM_MOUNTINFO`]),
    /// with the mount root check.
    #[must_use]
    pub fn system() -> Self {
        Self::new(SYSTEM_BY_UUID, SYSTEM_SYS_BLOCK, SYSTEM_MOUNTINFO).with_mount_root_check()
    }

    /// The mounted filesystem of `volume`.
    ///
    /// # Errors
    /// [`StickIoError::NotPresent`] when it is not plugged in or not mounted at its root;
    /// [`StickIoError::WrongType`], [`StickIoError::Malformed`], [`StickIoError::TooLarge`] or
    /// [`StickIoError::Io`] for an unexpected system view.
    pub fn locate(&self, volume: &VolumeId) -> Result<StickMount, StickIoError> {
        let link = self.by_uuid.join(volume.as_str());
        let metadata = match fs::symlink_metadata(&link) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(StickIoError::NotPresent)
            }
            Err(error) => return Err(error.into()),
        };
        if !metadata.file_type().is_symlink() {
            return Err(StickIoError::WrongType);
        }
        let target = fs::read_link(&link)?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| valid_device_name(n))
            .ok_or(StickIoError::Malformed)?;
        let dev_file = self.sys_block.join(name).join("dev");
        let dev_text = match read_bounded(&dev_file, MAX_SYSFS_DEV_BYTES) {
            Err(StickIoError::Io(ErrorKind::NotFound)) => return Err(StickIoError::NotPresent),
            other => other?,
        };
        let device = parse_sysfs_dev(&dev_text).ok_or(StickIoError::Malformed)?;
        let table = read_bounded(&self.mountinfo, MAX_MOUNTINFO_BYTES)?;
        let mut mounts = stick_mounts(&table, device)?.into_iter();
        Ok(StickMount {
            first: mounts.next().ok_or(StickIoError::NotPresent)?,
            others: mounts.collect(),
            device,
            root_check: self.mount_root_check.then(|| self.mountinfo.clone()),
        })
    }
}

/// A block device name of a by-uuid link target (`sdb1`, `mmcblk0p1`, `nvme0n1p2`, `dm-3`).
fn valid_device_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_DEVICE_NAME_LEN
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

/// Reads at most `limit` bytes of `path` (opened with `O_NOFOLLOW`).
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, StickIoError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)?;
    let mut bytes = Vec::new();
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    file.take(cap).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(StickIoError::TooLarge);
    }
    Ok(bytes)
}

/// A canonical decimal number without sign or leading zero.
fn canonical_u64(text: &str) -> Option<u64> {
    let value: u64 = text.parse().ok()?;
    (value.to_string() == text).then_some(value)
}

/// `major:minor\n` of a sysfs `dev` file.
fn parse_sysfs_dev(bytes: &[u8]) -> Option<Device> {
    let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    parse_device(text)
}

fn parse_device(text: &str) -> Option<Device> {
    let (major, minor) = text.split_once(':')?;
    Some((canonical_u64(major)?, canonical_u64(minor)?))
}

/// One mount table line of the stick.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TableMount {
    mount_id: u64,
    dir: PathBuf,
}

/// The mounts of `device` whose root is the filesystem root, in table order, at most
/// [`MAX_STICK_MOUNTS`].
fn stick_mounts(table: &[u8], device: Device) -> Result<Vec<TableMount>, StickIoError> {
    let text = std::str::from_utf8(table).map_err(|_| StickIoError::Malformed)?;
    let mut mounts = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_MOUNTINFO_LINES {
            if mounts.is_empty() {
                return Err(StickIoError::TooLarge);
            }
            break;
        }
        // id parent major:minor root mount-point options ...
        let mut fields = line.split(' ');
        let (Some(id), Some(_), Some(dev), Some(root), Some(point)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        if parse_device(dev) != Some(device) || root != "/" {
            continue;
        }
        let dir = PathBuf::from(unescape(point).ok_or(StickIoError::Malformed)?);
        if !dir.is_absolute() {
            return Err(StickIoError::Malformed);
        }
        let mount_id = canonical_u64(id).ok_or(StickIoError::Malformed)?;
        mounts.push(TableMount { mount_id, dir });
        if mounts.len() >= MAX_STICK_MOUNTS {
            break;
        }
    }
    Ok(mounts)
}

/// Decodes the `\NNN` octal escapes of a mountinfo path (space, tab, newline, backslash).
fn unescape(field: &str) -> Option<OsString> {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'\\' {
            let digits = tail.get(..3)?;
            let mut value: u32 = 0;
            for &digit in digits {
                let octal = char::from(digit).to_digit(8)?;
                value = value.checked_mul(8)?.checked_add(octal)?;
            }
            out.push(u8::try_from(value).ok()?);
            rest = tail.get(3..)?;
        } else {
            out.push(first);
            rest = tail;
        }
    }
    Some(OsString::from_vec(out))
}

/// The mounted filesystem of an enrolled stick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickMount {
    /// Its first mount table line.
    first: TableMount,
    /// Its other lines, tried in order when an earlier one cannot be used.
    others: Vec<TableMount>,
    device: Device,
    /// The mount table [`PinnedDir::open`] checks the opened mount against (`None`: no check).
    root_check: Option<PathBuf>,
}

/// The mount point opened once (`O_DIRECTORY | O_NOFOLLOW`) and checked to be on the volume's
/// device; every entry operation of one read or write goes through this descriptor
/// (`fstatat`, `unlinkat`, `renameat`, and opens through `/proc/self/fd/<fd>/<name>`), so the
/// mount point path is never resolved again after the check (review MINOR-1 of #817 PR 4). The
/// open goes through procfs because turning the raw descriptor of `openat(2)` into a `File`
/// would need `unsafe`, which this crate forbids.
struct PinnedDir {
    dir: File,
}

/// The `mnt_id:` line of a `/proc/<pid>/fdinfo/<fd>` file.
fn parse_fdinfo_mount_id(bytes: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))?
        .trim();
    canonical_u64(value)
}

/// What `fstatat` saw of an entry.
struct EntryStat {
    regular: bool,
    symlink: bool,
    device: Device,
    inode: u64,
    size: i64,
}

fn device_of(dev: u64) -> Device {
    (nix::sys::stat::major(dev), nix::sys::stat::minor(dev))
}

fn errno_error(errno: nix::errno::Errno) -> StickIoError {
    StickIoError::from(std::io::Error::from(errno))
}

impl PinnedDir {
    /// The first listed mount of `stick` that opens and passes every check; the error of the
    /// first line when none does.
    fn open(stick: &StickMount) -> Result<Self, StickIoError> {
        Self::open_mount(stick, &stick.first).or_else(|error| {
            stick
                .others
                .iter()
                .find_map(|mount| Self::open_mount(stick, mount).ok())
                .ok_or(error)
        })
    }

    fn open_mount(stick: &StickMount, mount: &TableMount) -> Result<Self, StickIoError> {
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&mount.dir)?;
        let metadata = dir.metadata()?;
        if !metadata.is_dir() {
            return Err(StickIoError::WrongType);
        }
        if device_of(metadata.dev()) != stick.device {
            return Err(StickIoError::WrongDevice);
        }
        let pinned = Self { dir };
        if let Some(mountinfo) = &stick.root_check {
            pinned.check_mount_root(&metadata, mount.mount_id)?;
            // The open descriptor keeps the mount, so its id, from being reused: only a table
            // read from here on proves what that id is.
            let table = read_bounded(mountinfo, MAX_MOUNTINFO_BYTES)?;
            let listed = stick_mounts(&table, stick.device)?;
            if !listed.iter().any(|m| m.mount_id == mount.mount_id) {
                return Err(StickIoError::NotMountRoot);
            }
        }
        Ok(pinned)
    }

    /// The opened directory is the root of the mount `mount_id` (GitHub #817 PR 5): its `..`
    /// leaves the device or is itself (the namespace root), so it is the top of its mount, and
    /// the kernel's mount id of this descriptor is the one of the table line found by
    /// [`StickLocator::locate`], whose root is the filesystem root.
    fn check_mount_root(&self, own: &fs::Metadata, mount_id: u64) -> Result<(), StickIoError> {
        let parent = self.stat("..")?.ok_or(StickIoError::NotMountRoot)?;
        let top = parent.device != device_of(own.dev()) || parent.inode == own.ino();
        if !top {
            return Err(StickIoError::NotMountRoot);
        }
        let info = read_bounded(
            &Path::new(PROC_FDINFO).join(self.fd().to_string()),
            MAX_FDINFO_BYTES,
        )?;
        if parse_fdinfo_mount_id(&info) != Some(mount_id) {
            return Err(StickIoError::NotMountRoot);
        }
        Ok(())
    }

    fn fd(&self) -> std::os::fd::RawFd {
        std::os::fd::AsRawFd::as_raw_fd(&self.dir)
    }

    /// The path of `name` inside this very directory.
    fn child(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}/{name}", self.fd()))
    }

    /// `lstat` of `name` relative to the directory; `None` when it does not exist.
    fn stat(&self, name: &str) -> Result<Option<EntryStat>, StickIoError> {
        use nix::sys::stat::SFlag;
        match nix::sys::stat::fstatat(
            Some(self.fd()),
            name,
            nix::fcntl::AtFlags::AT_SYMLINK_NOFOLLOW,
        ) {
            Ok(stat) => {
                let kind = SFlag::from_bits_truncate(stat.st_mode & SFlag::S_IFMT.bits());
                #[allow(
                    clippy::useless_conversion,
                    reason = "`st_ino` and `st_size` are 32-bit on i686 and 64-bit on x86_64"
                )]
                let (inode, size) = (u64::from(stat.st_ino), i64::from(stat.st_size));
                Ok(Some(EntryStat {
                    regular: kind == SFlag::S_IFREG,
                    symlink: kind == SFlag::S_IFLNK,
                    device: device_of(stat.st_dev),
                    inode,
                    size,
                }))
            }
            Err(nix::errno::Errno::ENOENT) => Ok(None),
            Err(errno) => Err(errno_error(errno)),
        }
    }

    /// Unlinks `name` (a file or a link, never followed); a missing entry is fine.
    fn unlink(&self, name: &str) -> Result<(), StickIoError> {
        match nix::unistd::unlinkat(
            Some(self.fd()),
            name,
            nix::unistd::UnlinkatFlags::NoRemoveDir,
        ) {
            Ok(()) | Err(nix::errno::Errno::ENOENT) => Ok(()),
            Err(errno) => Err(errno_error(errno)),
        }
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), StickIoError> {
        nix::fcntl::renameat(Some(self.fd()), from, Some(self.fd()), to).map_err(errno_error)
    }

    /// Syncs the directory; a filesystem that cannot sync directories is not an error.
    fn sync(&self) -> Result<(), StickIoError> {
        match self.dir.sync_all() {
            Ok(()) => Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::InvalidInput | ErrorKind::Unsupported
                ) =>
            {
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }
}

impl StickMount {
    /// The mount point of its first mount table line.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.first.dir
    }

    /// The pad on the stick.
    ///
    /// # Errors
    /// [`StickIoError::NoPad`], [`StickIoError::Symlink`], [`StickIoError::WrongType`],
    /// [`StickIoError::WrongDevice`], [`StickIoError::TooLarge`], [`StickIoError::Malformed`]
    /// or [`StickIoError::Io`].
    pub fn read_pad(&self) -> Result<StickPad, StickIoError> {
        let pinned = PinnedDir::open(self)?;
        self.read_pad_in(&pinned)
    }

    fn read_pad_in(&self, pinned: &PinnedDir) -> Result<StickPad, StickIoError> {
        let bytes = self.read_pad_bytes(pinned)?.ok_or(StickIoError::NoPad)?;
        decode_stick_pad(&bytes).map_err(|_| StickIoError::Malformed)
    }

    /// The raw pad file, `None` when there is none. The entry is checked with `fstatat`
    /// before it is opened (a link, a device node or a FIFO is never opened) and again on
    /// the opened descriptor (same inode, regular, on the volume's device).
    fn read_pad_bytes(
        &self,
        pinned: &PinnedDir,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, StickIoError> {
        let limit = u64::try_from(MAX_PAD_FILE_LEN).unwrap_or(u64::MAX);
        let Some(entry) = pinned.stat(PAD_FILE_NAME)? else {
            return Ok(None);
        };
        if entry.symlink {
            return Err(StickIoError::Symlink);
        }
        if !entry.regular {
            return Err(StickIoError::WrongType);
        }
        if entry.device != self.device {
            return Err(StickIoError::WrongDevice);
        }
        if u64::try_from(entry.size).unwrap_or(u64::MAX) > limit {
            return Err(StickIoError::TooLarge);
        }
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(pinned.child(PAD_FILE_NAME))
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() || metadata.ino() != entry.inode {
            return Err(StickIoError::WrongType);
        }
        if device_of(metadata.dev()) != self.device {
            return Err(StickIoError::WrongDevice);
        }
        if metadata.len() > limit {
            return Err(StickIoError::TooLarge);
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_PAD_FILE_LEN.saturating_add(1)));
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_PAD_FILE_LEN {
            return Err(StickIoError::TooLarge);
        }
        Ok(Some(bytes))
    }

    /// Writes `pad` atomically and reads it back, all through one pinned descriptor of the
    /// mount point.
    ///
    /// # Errors
    /// [`StickIoError::WrongDevice`] (the mount point is no longer the enrolled filesystem),
    /// [`StickIoError::Malformed`] (the read back differs) or any read or write error.
    pub fn write_pad(&self, pad: &StickPad) -> Result<(), StickIoError> {
        let pinned = PinnedDir::open(self)?;
        let text = Zeroizing::new(encode_stick_pad(pad));
        self.write_bytes(&pinned, text.as_bytes())?;
        if self.read_pad_in(&pinned)? != *pad {
            return Err(StickIoError::Malformed);
        }
        Ok(())
    }

    /// Puts back the pad file that was there before an enrolment (`None`: removes it).
    fn restore(&self, previous: Option<&[u8]>) {
        let Ok(pinned) = PinnedDir::open(self) else {
            return;
        };
        let _ = match previous {
            Some(bytes) => self.write_bytes(&pinned, bytes),
            None => pinned.unlink(PAD_FILE_NAME),
        };
    }

    fn write_bytes(&self, pinned: &PinnedDir, bytes: &[u8]) -> Result<(), StickIoError> {
        // A stale temporary file (or anything planted there) is unlinked, never opened. The
        // plain-stick rotation lock (`CredentialStoreFile::stick_lock`) keeps a second soos
        // writer away from it.
        pinned.unlink(PAD_TEMP_NAME)?;
        let result = self.write_temp(pinned, bytes).and_then(|()| {
            pinned.rename(PAD_TEMP_NAME, PAD_FILE_NAME)?;
            pinned.sync()
        });
        if result.is_err() {
            let _ = pinned.unlink(PAD_TEMP_NAME);
        }
        result
    }

    fn write_temp(&self, pinned: &PinnedDir, bytes: &[u8]) -> Result<(), StickIoError> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(PAD_FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NOCTTY)
            .open(pinned.child(PAD_TEMP_NAME))?;
        if device_of(file.metadata()?.dev()) != self.device {
            return Err(StickIoError::WrongDevice);
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }
}

/// Why a plugged stick did not unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickRefusal {
    /// The pad was refused (a clone detection is persisted: the stick is now compromised).
    Pad(PadError),
    /// The stick could not be read or written.
    Io(StickIoError),
    /// The credential store refused.
    Store(StoreFileError),
    /// The caller's claim on the stick was refused: an earlier rotation of this very stick is
    /// still running (nothing was read or written).
    Busy,
}

/// The result of [`unlock_with_stick`].
#[derive(Debug, PartialEq, Eq)]
pub enum StickOutcome {
    /// No bound, active stick of the user is mounted.
    NotPlugged,
    /// The genuine stick was presented and its pad rotated and confirmed.
    Unlocked(CommittedStick),
    /// A stick of the user is mounted and was refused.
    Refused(StickRefusal),
}

/// Checks the mounted stick of `user` and rotates its pad to `next` (three phases): the
/// verification is persisted to `store` (a clone detection included), the next pad is written
/// to the stick and read back, then the rotation is committed. Only the first mounted stick of
/// the user is used.
///
/// The stick is located first (read-only lookups); none mounted is [`StickOutcome::NotPlugged`]
/// whatever any other stick is doing. Then `claim` is asked for that stick's key id: the
/// daemon's per-stick guard, held (as the returned value) until this function returns, so a
/// caller that gave up waiting cannot start a second rotation of the same stick while this one
/// still runs; `None` is [`StickRefusal::Busy`] (GitHub #817 PR 5). Then the rotation lock of
/// the stick's volume ([`CredentialStoreFile::stick_lock`], shared with an enrolment of that
/// volume) is held from the pad read to the commit,
/// by the calling thread itself: a retry is refused ([`StoreFileError::Busy`]) instead of
/// interleaving a second rotation, and the commit confirms only the rotation this call started
/// ([`PadError::Superseded`] otherwise; review MAJOR-1 of #817 PR 4). A hung stick holds only
/// its own claim and lock: another stick, and the FIDO2 path, never wait for it.
#[must_use]
pub fn unlock_with_stick<G>(
    store: &CredentialStoreFile,
    locator: &StickLocator,
    user: &UserName,
    next: PadSecret,
    claim: impl FnOnce(&KeyId) -> Option<G>,
) -> StickOutcome {
    let loaded = match store.load() {
        Ok(loaded) => loaded,
        Err(error) => return StickOutcome::Refused(StickRefusal::Store(error)),
    };
    let found = loaded
        .sticks(user)
        .into_iter()
        .find_map(|(key_id, volume)| match locator.locate(&volume) {
            Ok(mount) => Some(Ok((key_id, volume, mount))),
            Err(StickIoError::NotPresent) => None,
            Err(error) => Some(Err(error)),
        });
    let (key_id, volume, mount) = match found {
        None => return StickOutcome::NotPlugged,
        Some(Err(error)) => return StickOutcome::Refused(StickRefusal::Io(error)),
        Some(Ok(found)) => found,
    };
    let Some(_claimed) = claim(&key_id) else {
        return StickOutcome::Refused(StickRefusal::Busy);
    };
    let _rotation = match store.stick_lock(&volume) {
        Ok(lock) => lock,
        Err(error) => return StickOutcome::Refused(StickRefusal::Store(error)),
    };
    let presented = match mount.read_pad() {
        Ok(pad) => pad,
        Err(error) => return StickOutcome::Refused(StickRefusal::Io(error)),
    };
    if presented.key_id() != key_id {
        return StickOutcome::Refused(StickRefusal::Pad(PadError::Mismatch));
    }
    // Phase 1: the verdict and the pending pad reach the store before the stick is touched;
    // a refused pad is persisted too, so a detected copy stays detected.
    let (proof, written) = match store.update(|s| Ok(s.verify_stick(user, &presented, next))) {
        Ok(Ok(verified)) => verified,
        Ok(Err(error)) => return StickOutcome::Refused(StickRefusal::Pad(error)),
        Err(error) => return StickOutcome::Refused(StickRefusal::Store(error)),
    };
    // Phase 2: the next pad on the stick, read back.
    if let Err(error) = mount.write_pad(&written) {
        return StickOutcome::Refused(StickRefusal::Io(error));
    }
    // Phase 3: the rotation is confirmed; only now is the stick a factor.
    match store.update(|s| Ok(s.commit_stick(&proof))) {
        Ok(Ok(committed)) => StickOutcome::Unlocked(committed),
        Ok(Err(error)) => StickOutcome::Refused(StickRefusal::Pad(error)),
        Err(error) => StickOutcome::Refused(StickRefusal::Store(error)),
    }
}

/// What `soos-admin key enroll-stick` enrols.
#[derive(Debug, Clone, Copy)]
pub struct StickEnrollRequest<'a> {
    /// The account the stick unlocks (with the face).
    pub user: &'a UserName,
    /// The owner's label.
    pub label: &'a Label,
    /// The stick's filesystem UUID.
    pub volume: &'a VolumeId,
}

/// A refused stick enrolment; nothing was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StickEnrollError {
    /// The store refused (limits, duplicate label or volume, file checks).
    #[error("{0}")]
    Store(StoreFileError),
    /// The stick could not be found, read or written.
    #[error("{0}")]
    Io(StickIoError),
}

/// Enrols the mounted stick `request.volume` for `request.user` as `key_id` with the first pad
/// `first`: the store rules are checked first, the pad (generation 0) is written to the stick
/// and read back, and only then is the record stored. If the store refuses at that point, the
/// stick's previous pad file is put back (or the new one removed).
///
/// # Errors
/// [`StickEnrollError`]; nothing is stored.
pub fn enroll_stick(
    store: &CredentialStoreFile,
    locator: &StickLocator,
    request: &StickEnrollRequest<'_>,
    key_id: KeyId,
    first: PadSecret,
) -> Result<KeyId, StickEnrollError> {
    let _rotation = match store.stick_lock(request.volume) {
        Ok(lock) => lock,
        Err(error) => return Err(StickEnrollError::Store(error)),
    };
    store
        .load()
        .map_err(StickEnrollError::Store)?
        .can_enroll_stick(request.user, request.label, request.volume)
        .map_err(|e| StickEnrollError::Store(StoreFileError::Store(e)))?;
    let mount = locator
        .locate(request.volume)
        .map_err(StickEnrollError::Io)?;
    let previous = PinnedDir::open(&mount)
        .and_then(|pinned| mount.read_pad_bytes(&pinned))
        .map_err(StickEnrollError::Io)?;
    let (record, pad) = CredentialRecord::plain_stick_on(
        key_id,
        request.user.clone(),
        request.label.clone(),
        request.volume.clone(),
        &first,
    );
    mount.write_pad(&pad).map_err(StickEnrollError::Io)?;
    if let Err(error) = store.update(|s| s.enroll(record)) {
        mount.restore(previous.as_deref().map(Vec::as_slice));
        return Err(StickEnrollError::Store(error));
    }
    Ok(key_id)
}
