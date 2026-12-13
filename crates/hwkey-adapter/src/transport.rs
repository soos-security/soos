//! The CTAPHID transport over `/dev/hidrawN` (CTAP 2.1 §11.2), pure Rust and without
//! `unsafe` or ioctl: a hidraw node is read and written with plain file I/O, one 64-byte
//! report per `read`, one report id byte plus 64 bytes per `write`.
//!
//! - [`HidDevice`]: one report in or out, bounded by a deadline. [`HidrawDevice`] implements
//!   it with a non-blocking file descriptor and `poll(2)` (`nix`, safe wrapper): no read or
//!   write ever waits past its deadline.
//! - [`CtapHidChannel`]: `CTAPHID_INIT` on the broadcast channel with a random 8-byte nonce
//!   (answers for another nonce are ignored), then `CTAPHID_CBOR` requests on the allocated
//!   channel. `CTAPHID_KEEPALIVE` packets (the key waits for a touch) are counted and never
//!   extend the deadline; when the deadline passes, `CTAPHID_CANCEL` is sent (bounded) and the
//!   call fails with [`AuthenticatorError::Timeout`].
//! - Every answer is reassembled by [`crate::ctaphid::Reassembler`], so its size is bounded by
//!   [`crate::ctaphid::MAX_MESSAGE_LEN`] before anything is buffered.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};

use crate::authenticator::AuthenticatorError;
use crate::ctaphid::{
    encode_message, Frame, FrameError, Reassembler, BROADCAST_CID, CMD_CANCEL, CMD_CBOR, CMD_INIT,
    KEEPALIVE_UP_NEEDED, REPORT_LEN,
};

/// Bytes of the `CTAPHID_INIT` nonce.
pub const INIT_NONCE_LEN: usize = 8;
/// Bytes of a `CTAPHID_INIT` answer: nonce, channel id, protocol version, 3 version bytes,
/// capabilities.
pub const INIT_RESPONSE_LEN: usize = 17;
/// Bound of the `CTAPHID_CANCEL` write after a missed deadline.
pub const CANCEL_TIMEOUT: Duration = Duration::from_millis(100);
/// Most reports read for one message (keepalives and foreign channels included): a key that
/// floods the channel cannot keep the loop busy for ever even before the deadline.
pub const MAX_REPORTS_PER_MESSAGE: usize = 4096;

/// One HID report in or out, bounded by a deadline.
pub trait HidDevice {
    /// Writes one report (the implementation adds the report id).
    ///
    /// # Errors
    /// [`AuthenticatorError::Timeout`] past `deadline`, [`AuthenticatorError::DeviceRemoved`]
    /// when the device is gone, [`AuthenticatorError::Protocol`] for a short write.
    fn write_report(
        &mut self,
        report: &[u8; REPORT_LEN],
        deadline: Instant,
    ) -> Result<(), AuthenticatorError>;

    /// Reads one report; `Ok(None)` only once `deadline` has passed.
    ///
    /// # Errors
    /// [`AuthenticatorError::DeviceRemoved`] or [`AuthenticatorError::Protocol`] for a report
    /// of the wrong size.
    fn read_report(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<[u8; REPORT_LEN]>, AuthenticatorError>;
}

/// Milliseconds left until `deadline`, rounded up (0 once it passed).
fn remaining_ms(deadline: Instant) -> u16 {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return 0;
    }
    let ms = left.as_millis().saturating_add(1);
    u16::try_from(ms).unwrap_or(u16::MAX)
}

fn io_error(error: &std::io::Error) -> AuthenticatorError {
    match error.raw_os_error() {
        Some(libc::ENODEV | libc::ENXIO | libc::EIO | libc::EPIPE | libc::ECONNRESET) => {
            AuthenticatorError::DeviceRemoved
        }
        _ => match error.kind() {
            ErrorKind::NotFound | ErrorKind::BrokenPipe => AuthenticatorError::DeviceRemoved,
            _ => AuthenticatorError::Protocol,
        },
    }
}

/// A hidraw node (or, in tests, any non-blocking descriptor that keeps report boundaries).
pub struct HidrawDevice {
    file: File,
}

impl std::fmt::Debug for HidrawDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HidrawDevice")
    }
}

impl HidrawDevice {
    /// Opens `path` read-write, non-blocking, close-on-exec, without following a symbolic
    /// link, and refuses anything but a character device.
    ///
    /// # Errors
    /// [`AuthenticatorError::DeviceRemoved`] when the node is gone,
    /// [`AuthenticatorError::Protocol`] for any other failure or a non-device file.
    pub fn open(path: &Path) -> Result<Self, AuthenticatorError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NOCTTY)
            .open(path)
            .map_err(|e| io_error(&e))?;
        let kind = file.metadata().map_err(|e| io_error(&e))?.file_type();
        if !kind.is_char_device() {
            return Err(AuthenticatorError::Protocol);
        }
        Ok(Self { file })
    }

    /// The `(major, minor)` device numbers of the opened node (review MINOR-4 of #817: the
    /// identity check of [`crate::hidraw::open_verified`] runs on the opened descriptor).
    ///
    /// # Errors
    /// [`AuthenticatorError::Protocol`] when the descriptor cannot be examined.
    pub fn device_numbers(&self) -> Result<(u64, u64), AuthenticatorError> {
        use std::os::unix::fs::MetadataExt;
        let rdev = self.file.metadata().map_err(|e| io_error(&e))?.rdev();
        Ok((nix::sys::stat::major(rdev), nix::sys::stat::minor(rdev)))
    }

    /// Wraps an already non-blocking descriptor (a `SOCK_SEQPACKET` pair in tests).
    #[must_use]
    pub fn from_file(file: File) -> Self {
        Self { file }
    }

    /// Waits until the descriptor is ready for `events` or the deadline passes.
    fn wait(&self, events: PollFlags, deadline: Instant) -> Result<bool, AuthenticatorError> {
        loop {
            let ms = remaining_ms(deadline);
            if ms == 0 {
                return Ok(false);
            }
            let mut fds = [PollFd::new(self.file.as_fd(), events)];
            match poll(&mut fds, PollTimeout::from(ms)) {
                Ok(0) => continue,
                Ok(_) => {
                    let revents = fds
                        .first()
                        .and_then(|fd| fd.revents())
                        .unwrap_or_else(PollFlags::empty);
                    if revents.intersects(PollFlags::POLLERR | PollFlags::POLLNVAL) {
                        return Err(AuthenticatorError::DeviceRemoved);
                    }
                    if revents.intersects(events) {
                        return Ok(true);
                    }
                    if revents.contains(PollFlags::POLLHUP) {
                        return Err(AuthenticatorError::DeviceRemoved);
                    }
                }
                Err(nix::errno::Errno::EINTR) => continue,
                Err(_) => return Err(AuthenticatorError::Protocol),
            }
        }
    }
}

impl HidDevice for HidrawDevice {
    fn write_report(
        &mut self,
        report: &[u8; REPORT_LEN],
        deadline: Instant,
    ) -> Result<(), AuthenticatorError> {
        let mut out = [0u8; REPORT_LEN + 1];
        if let Some(slot) = out.get_mut(1..) {
            slot.copy_from_slice(report);
        }
        loop {
            if !self.wait(PollFlags::POLLOUT, deadline)? {
                return Err(AuthenticatorError::Timeout);
            }
            match self.file.write(&out) {
                Ok(n) if n == out.len() => return Ok(()),
                Ok(_) => return Err(AuthenticatorError::Protocol),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(io_error(&e)),
            }
        }
    }

    fn read_report(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<[u8; REPORT_LEN]>, AuthenticatorError> {
        let mut buffer = [0u8; REPORT_LEN + 1];
        loop {
            if !self.wait(PollFlags::POLLIN, deadline)? {
                return Ok(None);
            }
            match self.file.read(&mut buffer) {
                Ok(0) => return Err(AuthenticatorError::DeviceRemoved),
                Ok(REPORT_LEN) => {
                    let mut report = [0u8; REPORT_LEN];
                    report.copy_from_slice(buffer.get(..REPORT_LEN).unwrap_or(&[0; REPORT_LEN]));
                    return Ok(Some(report));
                }
                Ok(_) => return Err(AuthenticatorError::Protocol),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(io_error(&e)),
            }
        }
    }
}

fn frame_error(error: FrameError) -> AuthenticatorError {
    match error {
        FrameError::TooLarge
        | FrameError::InvalidCommand
        | FrameError::Sequence
        | FrameError::Interrupted
        | FrameError::Device(_) => AuthenticatorError::Protocol,
    }
}

/// An allocated CTAPHID channel on one device.
pub struct CtapHidChannel<D> {
    device: D,
    cid: u32,
    keepalives: usize,
    touch_requested: bool,
}

impl<D> std::fmt::Debug for CtapHidChannel<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CtapHidChannel")
            .field("keepalives", &self.keepalives)
            .finish_non_exhaustive()
    }
}

impl<D: HidDevice> CtapHidChannel<D> {
    /// Runs `CTAPHID_INIT` with `nonce` and allocates a channel.
    ///
    /// # Errors
    /// [`AuthenticatorError::Timeout`], [`AuthenticatorError::DeviceRemoved`] or
    /// [`AuthenticatorError::Protocol`] (a short answer, or a broadcast/zero channel id).
    pub fn init(
        mut device: D,
        nonce: [u8; INIT_NONCE_LEN],
        deadline: Instant,
    ) -> Result<Self, AuthenticatorError> {
        send(&mut device, BROADCAST_CID, CMD_INIT, &nonce, deadline)?;
        let mut reassembler = Reassembler::new(BROADCAST_CID);
        for _ in 0..MAX_REPORTS_PER_MESSAGE {
            let Some(report) = device.read_report(deadline)? else {
                return Err(AuthenticatorError::Timeout);
            };
            match reassembler.push(&report).map_err(frame_error)? {
                Frame::Complete { cmd, payload } if cmd == CMD_INIT => {
                    if payload.get(..INIT_NONCE_LEN) != Some(nonce.as_slice()) {
                        // An answer to another platform's INIT.
                        continue;
                    }
                    if payload.len() < INIT_RESPONSE_LEN {
                        return Err(AuthenticatorError::Protocol);
                    }
                    let cid_bytes: [u8; 4] = payload
                        .get(INIT_NONCE_LEN..INIT_NONCE_LEN.saturating_add(4))
                        .and_then(|b| b.try_into().ok())
                        .ok_or(AuthenticatorError::Protocol)?;
                    let cid = u32::from_be_bytes(cid_bytes);
                    if cid == 0 || cid == BROADCAST_CID {
                        return Err(AuthenticatorError::Protocol);
                    }
                    return Ok(Self {
                        device,
                        cid,
                        keepalives: 0,
                        touch_requested: false,
                    });
                }
                Frame::Complete { .. } => return Err(AuthenticatorError::Protocol),
                Frame::Incomplete | Frame::OtherChannel | Frame::Keepalive(_) => {}
            }
        }
        Err(AuthenticatorError::Protocol)
    }

    /// The allocated channel id.
    #[must_use]
    pub fn cid(&self) -> u32 {
        self.cid
    }

    /// Keepalive packets received so far.
    #[must_use]
    pub fn keepalives(&self) -> usize {
        self.keepalives
    }

    /// Whether the key asked for a touch (`KEEPALIVE` with status `UPNEEDED`).
    #[must_use]
    pub fn touch_requested(&self) -> bool {
        self.touch_requested
    }

    /// Sends one CTAP2 command (`CTAPHID_CBOR`) and returns the raw answer (status byte
    /// first). Keepalives never extend `deadline`; past it the request is cancelled.
    ///
    /// # Errors
    /// [`AuthenticatorError::Timeout`] (after a bounded `CTAPHID_CANCEL`),
    /// [`AuthenticatorError::DeviceRemoved`] or [`AuthenticatorError::Protocol`].
    pub fn cbor(
        &mut self,
        request: &[u8],
        deadline: Instant,
    ) -> Result<Vec<u8>, AuthenticatorError> {
        send(&mut self.device, self.cid, CMD_CBOR, request, deadline)?;
        let mut reassembler = Reassembler::new(self.cid);
        for _ in 0..MAX_REPORTS_PER_MESSAGE {
            let Some(report) = self.device.read_report(deadline)? else {
                self.cancel();
                return Err(AuthenticatorError::Timeout);
            };
            match reassembler.push(&report).map_err(frame_error)? {
                Frame::Complete { cmd, payload } if cmd == CMD_CBOR => return Ok(payload),
                Frame::Complete { .. } => return Err(AuthenticatorError::Protocol),
                Frame::Keepalive(status) => {
                    self.keepalives = self.keepalives.saturating_add(1);
                    self.touch_requested |= status == KEEPALIVE_UP_NEEDED;
                }
                Frame::Incomplete | Frame::OtherChannel => {}
            }
        }
        self.cancel();
        Err(AuthenticatorError::Protocol)
    }

    /// Best-effort `CTAPHID_CANCEL`, bounded by [`CANCEL_TIMEOUT`].
    fn cancel(&mut self) {
        let deadline = Instant::now()
            .checked_add(CANCEL_TIMEOUT)
            .unwrap_or_else(Instant::now);
        let _ = send(&mut self.device, self.cid, CMD_CANCEL, &[], deadline);
    }
}

fn send<D: HidDevice>(
    device: &mut D,
    cid: u32,
    cmd: u8,
    payload: &[u8],
    deadline: Instant,
) -> Result<(), AuthenticatorError> {
    for report in encode_message(cid, cmd, payload).map_err(frame_error)? {
        device.write_report(&report, deadline)?;
    }
    Ok(())
}
