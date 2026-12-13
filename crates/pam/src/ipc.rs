//! Synchronous IPC client for communication between PAM and the soos daemon.
//!
//! # Latency and Concurrency Invariants
//!
//! - Strictly uses synchronous `std::os::unix::net::UnixStream`. Zero async runtime.
//! - One cumulative deadline per exchange: `SO_RCVTIMEO` / `SO_SNDTIMEO` are re-armed with
//!   the remaining budget before EVERY `read()` / `write()` syscall, and a verdict that
//!   completes after the deadline is discarded (review PAM-02, GitHub #173).
//! - Total authentication budget governed by the clamped [`PamConfig::timeout_ms`].
//! - Telemetry event budget: strict 20ms maximum.
//! - Sockets are closed immediately upon receiving the verdict.

use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use soos_protocol::codec::decode;
use soos_protocol::key_relay::{
    decode_daemon_reply, sec1_point, split_sec1_point, DaemonReply, KeyPinHash, KeyPinParam,
    KEY_RELAY_PIN_PROTOCOL, MESSAGE_TAG_KEY_PIN_CHALLENGE,
};
use soos_protocol::message::{encode_event, encode_request};
use soos_protocol::types::{
    Event, EventKind, ReasonClass, Request, RequestKind, Response, ResponseFreshnessError, Verdict,
    CURRENT_VERSION, MAX_MESSAGE_SIZE, REQUEST_ID_LEN,
};
use zeroize::Zeroizing;

use crate::config::PamConfig;

/// Maximum timeout budget dedicated to telemetry event notification (milliseconds).
pub const EVENT_TIMEOUT_MS: u64 = 20;

/// Future-skew bound of the response staleness guard (10 ms, GitHub #287), owned by the
/// protocol crate so `soos-admin test-pam` applies exactly the same rule. A response
/// issued later than that after the client's clock reading is
/// `IpcError::StaleResponse(FutureDated)`.
pub use soos_protocol::types::MAX_RESPONSE_FUTURE_SKEW_NS;

/// IPC communication error types. All variants fail closed into `PAM_IGNORE`.
#[derive(Debug)]
pub enum IpcError {
    /// Socket connection failure.
    Connect(std::io::Error),
    /// Socket read, write, or timeout failure.
    Io(std::io::Error),
    /// Protocol serialization or deserialization failure.
    Codec(soos_protocol::codec::CodecError),
    /// The kernel random source failed or is not initialized yet (`EAGAIN` from
    /// `getrandom(2)` with `GRND_NONBLOCK`, GitHub #311).
    Random(std::io::Error),
    /// Communication deadline expired.
    Timeout,
    /// Response declared length is zero.
    EmptyResponse,
    /// Response declared length exceeds maximum permitted buffer size.
    OversizedMessage { size: usize, max: usize },
    /// Response stream was truncated before complete frame was received.
    TruncatedResponse { expected: usize, received: usize },
    /// Response request ID did not match the original nonce.
    RequestIdMismatch,
    /// Received response version does not match supported protocol version.
    UnsupportedVersion { version: u8 },
    /// Response stamps are unset, inconsistent, future-dated or expired (GitHub #287).
    StaleResponse(ResponseFreshnessError),
    /// A security key PIN relay message was malformed, out of sequence or for another
    /// request, or no PIN could be asked (GitHub #817).
    KeyRelay,
    /// The server end of the socket is not the daemon (GitHub #731): its `SO_PEERCRED`
    /// UID differs from `expected_uid`, or the credentials could not be read
    /// (`peer_uid: None`). Nothing was sent to it.
    UntrustedDaemon {
        /// UID the kernel reported for the server end, `None` when unreadable.
        peer_uid: Option<u32>,
        /// UID the daemon must run as ([`PamConfig::daemon_uid`]).
        expected_uid: u32,
    },
}

impl core::fmt::Display for IpcError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "failed to connect to daemon socket: {e}"),
            Self::Io(e) => write!(f, "socket I/O error: {e}"),
            Self::Codec(e) => write!(f, "protocol codec error: {e}"),
            Self::Random(e) => write!(f, "failed to generate random request ID: {e}"),
            Self::Timeout => write!(f, "daemon communication deadline exceeded"),
            Self::EmptyResponse => write!(f, "daemon returned empty zero-length response"),
            Self::OversizedMessage { size, max } => {
                write!(f, "response size {size} exceeds maximum {max}")
            }
            Self::TruncatedResponse { expected, received } => {
                write!(
                    f,
                    "truncated response: expected {expected} bytes, received {received}"
                )
            }
            Self::RequestIdMismatch => {
                write!(f, "response request_id does not match initial request")
            }
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported response version {version}")
            }
            Self::StaleResponse(reason) => write!(f, "stale daemon response: {reason}"),
            Self::KeyRelay => write!(f, "security key PIN relay refused"),
            Self::UntrustedDaemon {
                peer_uid: Some(peer),
                expected_uid,
            } => write!(
                f,
                "daemon socket server end runs as uid {peer}, expected uid {expected_uid}"
            ),
            Self::UntrustedDaemon {
                peer_uid: None,
                expected_uid,
            } => write!(
                f,
                "daemon socket server end credentials are unreadable, expected uid {expected_uid}"
            ),
        }
    }
}

impl std::error::Error for IpcError {}

/// Upper bound on `getrandom(2)` calls for one nonce: `EINTR` and short reads are retried
/// at most this many times in total, so filling a nonce is never an unbounded loop.
pub const MAX_RANDOM_ATTEMPTS: usize = 8;

/// Fills `buf` from `source`, a `getrandom(2)`-like call returning the number of bytes
/// written (GitHub #311 PAM-NEW-6).
///
/// `EINTR` and short reads are retried, bounded by [`MAX_RANDOM_ATTEMPTS`]; any other
/// error, including `EAGAIN` (kernel CRNG not initialized yet), and a zero-byte read fail
/// at once with [`IpcError::Random`], so the module falls back to `PAM_IGNORE` instead of
/// blocking the PAM host.
///
/// # Errors
///
/// Returns [`IpcError::Random`] when `buf` could not be filled.
pub fn fill_random_with<F>(buf: &mut [u8], mut source: F) -> Result<(), IpcError>
where
    F: FnMut(&mut [u8]) -> std::io::Result<usize>,
{
    let mut filled = 0usize;
    for _ in 0..MAX_RANDOM_ATTEMPTS {
        let Some(pending) = buf.get_mut(filled..) else {
            break;
        };
        if pending.is_empty() {
            return Ok(());
        }
        match source(pending) {
            Ok(0) => {
                return Err(IpcError::Random(std::io::Error::from(
                    std::io::ErrorKind::UnexpectedEof,
                )))
            }
            Ok(n) => filled = filled.saturating_add(n.min(pending.len())),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(IpcError::Random(e)),
        }
    }
    if filled >= buf.len() {
        Ok(())
    } else {
        Err(IpcError::Random(std::io::Error::from(
            std::io::ErrorKind::Interrupted,
        )))
    }
}

/// Fills `buf` with `getrandom(2)` and `GRND_NONBLOCK`: before the kernel CRNG is
/// initialized (early boot) the call fails with `EAGAIN` instead of blocking, and the
/// module returns `PAM_IGNORE` (GitHub #311 PAM-NEW-6).
///
/// # Errors
///
/// Returns [`IpcError::Random`] (see [`fill_random_with`]).
pub fn fill_random_nonblocking(buf: &mut [u8]) -> Result<(), IpcError> {
    fill_random_with(buf, |chunk| {
        // SAFETY: `chunk` is a valid, writable buffer of `chunk.len()` bytes for the whole
        // call; getrandom(2) writes at most that many bytes and does not retain the pointer.
        let ret = unsafe {
            libc::getrandom(
                chunk.as_mut_ptr().cast::<libc::c_void>(),
                chunk.len(),
                libc::GRND_NONBLOCK,
            )
        };
        usize::try_from(ret).map_err(|_| std::io::Error::last_os_error())
    })
}

impl IpcError {
    /// Value-free syslog line for the security-relevant rejections (GitHub #311
    /// PAM-NEW-7): a response bound to another request (replay), a stale or future-dated
    /// response, or a foreign protocol version. Never renders a nonce, a stamp or the
    /// received version number. Other errors (daemon absent, timeout, I/O) are ordinary
    /// unavailability and return `None`.
    #[must_use]
    pub fn security_log_message(&self) -> Option<String> {
        match self {
            Self::RequestIdMismatch => {
                Some("daemon response rejected: request_id does not match the request".to_owned())
            }
            Self::StaleResponse(reason) => Some(format!("daemon response rejected: {reason}")),
            Self::UnsupportedVersion { .. } => {
                Some("daemon response rejected: unsupported protocol version".to_owned())
            }
            Self::KeyRelay => Some(
                "security key PIN relay refused: malformed or out-of-sequence message".to_owned(),
            ),
            // GitHub #731: UIDs are not secret and tell the administrator which account
            // listens on the daemon socket path.
            Self::UntrustedDaemon {
                peer_uid: Some(peer),
                expected_uid,
            } => Some(format!(
                "daemon socket refused: SO_PEERCRED reports server uid {peer}, expected uid \
                 {expected_uid}; nothing was sent"
            )),
            Self::UntrustedDaemon {
                peer_uid: None,
                expected_uid,
            } => Some(format!(
                "daemon socket refused: SO_PEERCRED of the server end is unreadable, expected \
                 uid {expected_uid}; nothing was sent"
            )),
            _ => None,
        }
    }
}

/// Computes remaining time before deadline or returns `IpcError::Timeout`.
///
/// Filters out zero-duration timeouts since `set_read_timeout` / `set_write_timeout`
/// reject `Duration::ZERO` with `EINVAL` in Rust standard library.
fn remaining_budget(start: Instant, total: Duration) -> Result<Duration, IpcError> {
    let elapsed = start.elapsed();
    total
        .checked_sub(elapsed)
        .filter(|d| !d.is_zero())
        .ok_or(IpcError::Timeout)
}

/// Maps std::io::Error to IpcError, converting socket timeout errors to `IpcError::Timeout`.
fn map_io_err(err: std::io::Error) -> IpcError {
    match err.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => IpcError::Timeout,
        _ => IpcError::Io(err),
    }
}

/// Absolute deadline shared by every blocking operation of one exchange.
///
/// `SO_RCVTIMEO` / `SO_SNDTIMEO` bound a single syscall, not an exchange: a peer that
/// sends or accepts one byte at a time would otherwise get the full timeout again on
/// every `read()` / `write()` (review PAM-02, GitHub #173). Every syscall below therefore
/// re-arms the socket timeout with the budget that is left.
///
/// The CLOCK_MONOTONIC deadline sent to the daemon is captured once, together with the
/// `Instant` the client measures its own budget from (review PAM-10, GitHub #222): time
/// spent before the request is written (connect, NSS lookup) shrinks the daemon's budget
/// instead of pushing its deadline past the instant the client gives up.
#[derive(Clone, Copy, Debug)]
pub struct ExchangeDeadline {
    start: Instant,
    total: Duration,
    deadline_monotonic_ns: u64,
    /// `CLOCK_BOOTTIME` when the budget started (0 when unreadable): unlike `Instant` and
    /// `CLOCK_MONOTONIC` it keeps counting during suspend (GitHub #561).
    start_boot_ns: u64,
}

impl ExchangeDeadline {
    /// Starts a budget of `timeout_ms` milliseconds now.
    pub fn start(timeout_ms: u64) -> Self {
        Self::start_with_boottime(timeout_ms, boottime_nanos())
    }

    /// Starts a budget of `timeout_ms` milliseconds now, with `start_boot_ns` as the
    /// `CLOCK_BOOTTIME` reading of the start (injectable for tests).
    pub fn start_with_boottime(timeout_ms: u64, start_boot_ns: u64) -> Self {
        let start = Instant::now();
        let now_ns = monotonic_nanos();
        Self {
            start,
            total: Duration::from_millis(timeout_ms),
            deadline_monotonic_ns: now_ns.saturating_add(timeout_ms.saturating_mul(1_000_000)),
            start_boot_ns,
        }
    }

    /// Refuses a verdict when the system may have been suspended during the exchange
    /// (GitHub #561): more `CLOCK_BOOTTIME` than the budget elapsed since the start, or the
    /// boot clock was unreadable (0) or went backwards. `IpcError::Timeout` → `PAM_IGNORE`.
    pub fn verify_not_suspended_at(&self, now_boot_ns: u64) -> Result<(), IpcError> {
        if self.start_boot_ns == 0 || now_boot_ns == 0 {
            return Err(IpcError::Timeout);
        }
        let elapsed = now_boot_ns
            .checked_sub(self.start_boot_ns)
            .ok_or(IpcError::Timeout)?;
        let budget_ns = u64::try_from(self.total.as_nanos()).unwrap_or(u64::MAX);
        if elapsed > budget_ns {
            return Err(IpcError::Timeout);
        }
        Ok(())
    }

    /// Budget left, or `IpcError::Timeout` once it is spent (never `Duration::ZERO`).
    pub fn remaining(&self) -> Result<Duration, IpcError> {
        remaining_budget(self.start, self.total)
    }

    /// Absolute CLOCK_MONOTONIC deadline (nanoseconds) fixed when the budget started.
    pub fn monotonic_deadline_ns(&self) -> u64 {
        self.deadline_monotonic_ns
    }
}

/// Converts a remaining budget into a `poll()` timeout in milliseconds, rounding UP.
///
/// Truncation turned a sub-millisecond budget into `poll(.., 0)`, which returns at once and
/// produced a spurious `IpcError::Timeout` (review PAM-10, GitHub #222). `Duration::ZERO`
/// maps to 0 and values above `c_int::MAX` milliseconds saturate.
pub fn poll_timeout_ms(remaining: Duration) -> libc::c_int {
    let millis = remaining.as_nanos().div_ceil(1_000_000);
    libc::c_int::try_from(millis).unwrap_or(libc::c_int::MAX)
}

/// Reads exactly `buf.len()` bytes before `deadline`, returning `IpcError::Timeout` once
/// the cumulative budget is spent and `IpcError::TruncatedResponse` on early EOF.
fn read_exact_before_deadline(
    stream: &mut UnixStream,
    buf: &mut [u8],
    expected_total: usize,
    already_received: usize,
    deadline: ExchangeDeadline,
) -> Result<(), IpcError> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let remaining = deadline.remaining()?;
        stream
            .set_read_timeout(Some(remaining))
            .map_err(map_io_err)?;
        let remaining_slice = buf.get_mut(offset..).ok_or(IpcError::EmptyResponse)?;
        match stream.read(remaining_slice) {
            Ok(0) => {
                let received = already_received.saturating_add(offset);
                return Err(IpcError::TruncatedResponse {
                    expected: expected_total,
                    received,
                });
            }
            Ok(n) => {
                offset = offset.saturating_add(n);
            }
            // Retrying is bounded: the next iteration re-checks the deadline.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io_err(e)),
        }
    }
    Ok(())
}

/// Writes all of `bytes` before `deadline` (same per-syscall re-arming as reads).
fn write_all_before_deadline(
    stream: &mut UnixStream,
    bytes: &[u8],
    deadline: ExchangeDeadline,
) -> Result<(), IpcError> {
    let mut offset = 0usize;
    while offset < bytes.len() {
        let remaining = deadline.remaining()?;
        stream
            .set_write_timeout(Some(remaining))
            .map_err(map_io_err)?;
        let pending = bytes.get(offset..).ok_or(IpcError::EmptyResponse)?;
        match stream.write(pending) {
            Ok(0) => {
                return Err(IpcError::Io(std::io::Error::from(
                    std::io::ErrorKind::WriteZero,
                )))
            }
            Ok(n) => {
                offset = offset.saturating_add(n);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io_err(e)),
        }
    }
    Ok(())
}

/// RAII guard ensuring a raw file descriptor is closed on drop unless disarmed via `into_raw()`.
struct FdGuard(RawFd);

impl FdGuard {
    fn into_raw(mut self) -> RawFd {
        let fd = self.0;
        self.0 = -1;
        fd
    }
}

impl Drop for FdGuard {
    fn drop(&mut self) {
        if self.0 >= 0 {
            // SAFETY: self.0 is an owned, open file descriptor.
            unsafe { libc::close(self.0) };
        }
    }
}

/// Connects to a Unix domain socket at `path` within a non-blocking timeout budget.
///
/// Implements non-blocking `connect()` with POSIX `poll` to ensure frozen or
/// saturated daemon listening sockets do not block indefinitely. Upon successful
/// connection, the socket is switched back to blocking mode for subsequent timed I/O.
pub fn connect_with_timeout(path: &Path, timeout: Duration) -> Result<UnixStream, IpcError> {
    let path_bytes = path.as_os_str().as_bytes();
    if path_bytes.len() >= 108 {
        return Err(IpcError::Connect(std::io::Error::from_raw_os_error(
            libc::ENAMETOOLONG,
        )));
    }

    // SAFETY: Creating a non-blocking, close-on-exec UNIX domain stream socket.
    let fd = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            0,
        )
    };
    if fd < 0 {
        return Err(IpcError::Connect(std::io::Error::last_os_error()));
    }
    let guard = FdGuard(fd);

    let mut sun = libc::sockaddr_un {
        sun_family: libc::sa_family_t::try_from(libc::AF_UNIX).unwrap_or(0),
        sun_path: [0; 108],
    };

    for (dest, src) in sun.sun_path.iter_mut().zip(path_bytes.iter()) {
        *dest = i8::from_ne_bytes([*src]);
    }

    let sun_len = std::mem::size_of::<libc::sa_family_t>()
        .saturating_add(path_bytes.len())
        .saturating_add(1);

    // SAFETY: guard.0 is a valid non-blocking socket descriptor; sun is an initialized sockaddr_un struct.
    let ret = unsafe {
        libc::connect(
            guard.0,
            &sun as *const libc::sockaddr_un as *const libc::sockaddr,
            libc::socklen_t::try_from(sun_len).unwrap_or(0),
        )
    };

    if ret < 0 {
        let err = std::io::Error::last_os_error();
        let raw_err = err.raw_os_error().unwrap_or(0);
        if raw_err == libc::EINPROGRESS {
            let start = Instant::now();
            loop {
                let remaining = remaining_budget(start, timeout)?;
                let timeout_ms = poll_timeout_ms(remaining);

                let mut pfd = libc::pollfd {
                    fd: guard.0,
                    events: libc::POLLOUT,
                    revents: 0,
                };

                // SAFETY: pfd points to 1 valid stack-allocated pollfd.
                let poll_ret = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
                if poll_ret == 0 {
                    return Err(IpcError::Timeout);
                }
                if poll_ret < 0 {
                    let poll_err = std::io::Error::last_os_error();
                    if poll_err.raw_os_error() == Some(libc::EINTR) {
                        continue;
                    }
                    return Err(IpcError::Io(poll_err));
                }

                // Poll returned > 0: inspect SO_ERROR via getsockopt
                let mut so_err: libc::c_int = 0;
                let mut so_err_len =
                    libc::socklen_t::try_from(std::mem::size_of::<libc::c_int>()).unwrap_or(0);
                // SAFETY: guard.0 is valid; so_err points to a stack-allocated c_int.
                let opt_ret = unsafe {
                    libc::getsockopt(
                        guard.0,
                        libc::SOL_SOCKET,
                        libc::SO_ERROR,
                        &mut so_err as *mut _ as *mut libc::c_void,
                        &mut so_err_len,
                    )
                };
                if opt_ret < 0 {
                    return Err(IpcError::Io(std::io::Error::last_os_error()));
                }
                if so_err != 0 {
                    return Err(IpcError::Connect(std::io::Error::from_raw_os_error(so_err)));
                }

                if (pfd.revents & (libc::POLLERR | libc::POLLHUP)) != 0
                    && (pfd.revents & libc::POLLOUT) == 0
                {
                    return Err(IpcError::Connect(std::io::Error::from_raw_os_error(
                        libc::ECONNREFUSED,
                    )));
                }

                break;
            }
        } else {
            return Err(IpcError::Connect(err));
        }
    }

    let raw_fd = guard.into_raw();
    // SAFETY: raw_fd is an owned, valid, connected UNIX domain socket file descriptor.
    let stream = unsafe { UnixStream::from_raw_fd(raw_fd) };

    // Restore blocking mode so that subsequent read/write calls adhere to set_read_timeout/set_write_timeout
    stream.set_nonblocking(false).map_err(map_io_err)?;

    Ok(stream)
}

/// UID of the server end of a connected Unix socket, read with `SO_PEERCRED` (GitHub #731).
///
/// The kernel records the credentials of the process that called `listen()`, so they
/// cannot be forged by the listener. One non-blocking `getsockopt`, no allocation.
///
/// # Errors
///
/// The `getsockopt` error, or `InvalidData` when the kernel returned a short structure.
pub fn daemon_peer_uid(stream: &UnixStream) -> std::io::Result<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let expected_len = std::mem::size_of::<libc::ucred>();
    let mut len = libc::socklen_t::try_from(expected_len)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    // SAFETY: the descriptor is owned by `stream` and open for the whole call; `cred` is a
    // writable stack `ucred` and `len` holds its exact size, so the kernel writes at most
    // that many bytes and keeps no pointer.
    let ret = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::from_mut(&mut cred).cast::<libc::c_void>(),
            &mut len,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if usize::try_from(len).ok() != Some(expected_len) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    Ok(cred.uid)
}

/// Refuses a server end that does not run as `expected_uid` (GitHub #731, follow-up of
/// #513): whatever the provisioning of the socket directory (mode, ownership, POSIX ACLs),
/// only a listener owned by the daemon's UID is sent a request or trusted for a verdict.
///
/// # Errors
///
/// [`IpcError::UntrustedDaemon`] on a different UID or unreadable credentials.
pub fn verify_daemon_peer(stream: &UnixStream, expected_uid: u32) -> Result<(), IpcError> {
    match daemon_peer_uid(stream) {
        Ok(uid) if uid == expected_uid => Ok(()),
        Ok(uid) => Err(IpcError::UntrustedDaemon {
            peer_uid: Some(uid),
            expected_uid,
        }),
        Err(_) => Err(IpcError::UntrustedDaemon {
            peer_uid: None,
            expected_uid,
        }),
    }
}

/// Sends an authentication request to the daemon and awaits the verification verdict and reason.
///
/// The budget is the clamped `timeout_ms`, starting now; see [`authenticate_before`].
pub fn authenticate(config: &PamConfig, uid: u32) -> Result<(Verdict, ReasonClass), IpcError> {
    authenticate_before(config, uid, ExchangeDeadline::start(config.timeout_ms))
}

/// [`authenticate`], calling `on_connected` once the daemon socket is connected and the
/// complete request has been written (GitHub #221; order since GitHub #558).
///
/// `on_connected` is never called when the connection or the write fails (daemon not
/// installed or not running), so the caller only announces a face lookup that can actually
/// happen. The request is written first so that an application conversation that blocks
/// inside the callback (a setuid host writing to a terminal its invoker controls) can never
/// hold an admitted daemon connection that carries no request. The callback runs inside the
/// cumulative deadline: time it spends is deducted from the budget left for reading the
/// response, which therefore stays bounded by the clamped `timeout_ms`.
pub fn authenticate_with_progress<F: FnOnce()>(
    config: &PamConfig,
    uid: u32,
    on_connected: F,
) -> Result<(Verdict, ReasonClass), IpcError> {
    authenticate_before_with_progress(
        config,
        uid,
        ExchangeDeadline::start(config.timeout_ms),
        on_connected,
    )
}

/// Runs one authentication exchange bounded by an already started `deadline`.
///
/// Connect, write and read all consume the same budget, and the request carries exactly
/// [`ExchangeDeadline::monotonic_deadline_ns`], so the daemon never works past the instant
/// the client gives up (GitHub #222).
pub fn authenticate_before(
    config: &PamConfig,
    uid: u32,
    deadline: ExchangeDeadline,
) -> Result<(Verdict, ReasonClass), IpcError> {
    authenticate_before_with_progress(config, uid, deadline, || {})
}

/// [`authenticate_before`], calling `on_connected` once the daemon socket is connected and the
/// request written (see [`authenticate_with_progress`]; GitHub #221 / #222 / #558). A daemon
/// asking for the security key PIN (GitHub #817) is refused: no PIN prompt is available here.
pub fn authenticate_before_with_progress<F: FnOnce()>(
    config: &PamConfig,
    uid: u32,
    deadline: ExchangeDeadline,
    on_connected: F,
) -> Result<(Verdict, ReasonClass), IpcError> {
    let mut conversation = ProgressOnly(Some(on_connected));
    authenticate_before_with_conversation(config, uid, deadline, &mut conversation)
}

/// The application conversation of one authentication exchange.
pub trait AuthConversation {
    /// The daemon socket is connected and the complete request written (GitHub #221, #558).
    fn connected(&mut self);
    /// Asks the security key PIN (no echo); `None` when it cannot be asked or is invalid
    /// (GitHub #817). The PIN stays in this process.
    fn key_pin(&mut self) -> Option<soos_ctap_pin::Pin> {
        None
    }
    /// The PIN step is relayed; the key now waits for a touch.
    fn key_touch(&mut self) {}
}

/// An [`AuthConversation`] that only reports the connection.
struct ProgressOnly<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> AuthConversation for ProgressOnly<F> {
    fn connected(&mut self) {
        if let Some(on_connected) = self.0.take() {
            on_connected();
        }
    }
}

/// [`authenticate_before`] with an application conversation (GitHub #817): the request is
/// written before [`AuthConversation::connected`] runs, and a security key PIN asked by the
/// daemon goes through the blind relay ([`run_key_relay`]).
pub fn authenticate_before_with_conversation<C: AuthConversation>(
    config: &PamConfig,
    uid: u32,
    deadline: ExchangeDeadline,
    conversation: &mut C,
) -> Result<(Verdict, ReasonClass), IpcError> {
    let connect_timeout = deadline.remaining()?;
    let mut stream = connect_with_timeout(&config.socket_path, connect_timeout)?;
    // GitHub #731: authenticate the server end before anything is sent or trusted.
    verify_daemon_peer(&stream, config.daemon_uid)?;

    // Generate single-use cryptographic 256-bit nonce (never blocks, GitHub #311)
    let mut request_id = Zeroizing::new([0u8; REQUEST_ID_LEN]);
    fill_random_nonblocking(&mut *request_id)?;

    // Captured before connect together with the client's own budget (GitHub #222).
    let deadline_monotonic_ns = deadline.monotonic_deadline_ns();

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: *request_id,
        uid_hint: uid,
        service: config.service.clone(),
        deadline_monotonic_ns,
    };

    let encoded = Zeroizing::new(encode_request(&req).map_err(IpcError::Codec)?);
    write_all_before_deadline(&mut stream, &encoded, deadline)?;
    drop(encoded);

    // GitHub #558: the daemon already holds the whole request when the application
    // conversation runs, whatever that conversation does.
    conversation.connected();

    let mut full_buf = read_daemon_frame(&mut stream, deadline)?;

    // GitHub #817: a reply carrying the challenge tag starts the security key PIN blind relay
    // (`[hwkey] mode` on the daemon); it ends with the same untagged `Response`, checked
    // exactly as below. Every other reply is decoded strictly as before.
    let mut deadline = deadline;
    if full_buf.last() == Some(&MESSAGE_TAG_KEY_PIN_CHALLENGE) {
        let (relayed, relay_deadline) = run_key_relay(
            &mut stream,
            config,
            &req.request_id,
            &full_buf,
            conversation,
        )?;
        full_buf = relayed;
        deadline = relay_deadline;
    }

    let resp: Response = decode(&full_buf).map_err(IpcError::Codec)?;

    if resp.version != CURRENT_VERSION {
        return Err(IpcError::UnsupportedVersion {
            version: resp.version,
        });
    }

    // Replay protection: the fresh single-use 256-bit nonce must match bit-for-bit. The
    // predicate is owned by the protocol crate (`Response::matches_request`, GitHub #264).
    if !resp.matches_request(&req.request_id) {
        return Err(IpcError::RequestIdMismatch);
    }

    // Explicit drop: socket is closed immediately after response receipt
    drop(stream);

    // A verdict that completed after the deadline is never honored (fail closed).
    deadline.remaining()?;
    // `Instant` and CLOCK_MONOTONIC stop during suspend: an `Allow` written before the lid
    // closed must not be honoured on resume (GitHub #561).
    deadline.verify_not_suspended_at(boottime_nanos())?;

    // Staleness guard (GitHub #287, ADR 2026-10-01 "PAM Client Enforces Response
    // Expiry"): the daemon stamps from CLOCK_MONOTONIC, the clock read here after the
    // last byte arrived. Unset, inverted, future-dated or expired stamps fail closed;
    // a clock read failure yields 0 and is rejected as well.
    resp.check_freshness(monotonic_nanos(), MAX_RESPONSE_FUTURE_SKEW_NS)
        .map_err(IpcError::StaleResponse)?;

    Ok((resp.verdict, resp.reason_class))
}

/// Reads one length-prefixed daemon frame (prefix included) before `deadline`; zero-length and
/// oversized frames are refused, and an early EOF is `TruncatedResponse` (GitHub #264).
fn read_daemon_frame(
    stream: &mut UnixStream,
    deadline: ExchangeDeadline,
) -> Result<Zeroizing<Vec<u8>>, IpcError> {
    // Read 4-byte big-endian length prefix with byte-counted completeness validation;
    // every read() re-arms SO_RCVTIMEO with the cumulative budget left.
    let mut len_buf = Zeroizing::new([0u8; 4]);
    read_exact_before_deadline(stream, &mut *len_buf, 4, 0, deadline)?;

    let declared_size =
        usize::try_from(u32::from_be_bytes(*len_buf)).map_err(|_| IpcError::OversizedMessage {
            size: usize::MAX,
            max: MAX_MESSAGE_SIZE,
        })?;

    if declared_size == 0 {
        return Err(IpcError::EmptyResponse);
    }

    if declared_size > MAX_MESSAGE_SIZE {
        return Err(IpcError::OversizedMessage {
            size: declared_size,
            max: MAX_MESSAGE_SIZE,
        });
    }

    let total_capacity = declared_size
        .checked_add(4)
        .ok_or(IpcError::OversizedMessage {
            size: usize::MAX,
            max: MAX_MESSAGE_SIZE,
        })?;

    // Single-allocation framed response buffer avoiding redundant secondary Vec and memcpy
    let mut full_buf = Zeroizing::new(vec![0u8; total_capacity]);
    let prefix_slice = full_buf.get_mut(..4).ok_or(IpcError::EmptyResponse)?;
    prefix_slice.copy_from_slice(&*len_buf);

    let body_slice = full_buf.get_mut(4..).ok_or(IpcError::EmptyResponse)?;
    // Completeness: the counted read returns `TruncatedResponse` on any early EOF, so a
    // successful read always holds the whole declared frame (GitHub #264).
    read_exact_before_deadline(stream, body_slice, total_capacity, 4, deadline)?;
    Ok(full_buf)
}

/// The UID the daemon end must have before a PIN hash is sent (review MINOR-6 of #817): root
/// ([`crate::config::DAEMON_UID`]) whatever `daemon_uid` says, except with the never-shipped test feature
/// `test-daemon-uid`.
#[must_use]
pub fn relay_peer_uid(config: &PamConfig) -> u32 {
    #[cfg(feature = "test-daemon-uid")]
    {
        config.daemon_uid
    }
    #[cfg(not(feature = "test-daemon-uid"))]
    {
        let _ = config;
        crate::config::DAEMON_UID
    }
}

/// Sends the encrypted PIN hash of the relay, only to a daemon end running as
/// `expected_peer_uid` (`SO_PEERCRED`, re-checked on this very socket right before the write;
/// review MINOR-6 of #817).
///
/// # Errors
/// [`IpcError::UntrustedDaemon`] (nothing sent), or the write errors.
pub fn send_key_pin_hash(
    stream: &mut UnixStream,
    expected_peer_uid: u32,
    message: &KeyPinHash,
    deadline: ExchangeDeadline,
) -> Result<(), IpcError> {
    verify_daemon_peer(stream, expected_peer_uid)?;
    let encoded = Zeroizing::new(message.encode().map_err(IpcError::Codec)?);
    write_all_before_deadline(stream, &encoded, deadline)
}

/// The decoded payload of a relay frame; anything but `T` is a protocol error.
fn relay_reply(frame: &[u8]) -> Result<DaemonReply, IpcError> {
    let payload = frame.get(4..).ok_or(IpcError::EmptyResponse)?;
    decode_daemon_reply(payload).map_err(|_| IpcError::KeyRelay)
}

/// The PAM side of the security key PIN blind relay (GitHub #817; ADR 2026-12-12 "Physical
/// Security Key PIN Blind Relay and Unlock Modes"). `first` is the daemon's
/// [`KeyPinChallenge`] frame. The PIN is asked through `conversation` (human time, outside the
/// budget); every socket step after it runs under a fresh clamped budget of `timeout_ms`, the
/// touch included. Returns the final `Response` frame and that budget.
///
/// The PIN, its hash, the shared secret, the PIN token and the platform key never leave this
/// function except as `pinHashEnc` (encrypted under a key the daemon cannot derive) and
/// `pinUvAuthParam`; all are zeroized.
///
/// # Errors
/// [`IpcError::KeyRelay`] for any malformed, out-of-sequence or foreign relay message or a
/// missing PIN, and every socket error; all fail closed into `PAM_IGNORE`.
fn run_key_relay<C: AuthConversation>(
    stream: &mut UnixStream,
    config: &PamConfig,
    request_id: &[u8; REQUEST_ID_LEN],
    first: &[u8],
    conversation: &mut C,
) -> Result<(Zeroizing<Vec<u8>>, ExchangeDeadline), IpcError> {
    let DaemonReply::KeyPinChallenge(challenge) = relay_reply(first)? else {
        return Err(IpcError::KeyRelay);
    };
    if !challenge.continues(request_id) || challenge.pin_protocol != KEY_RELAY_PIN_PROTOCOL {
        return Err(IpcError::KeyRelay);
    }
    // Review MAJOR-2: only a stack that opted in (`key_pin`) is ever asked a PIN; elsewhere
    // the relay ends here, before any prompt or key retry (`PAM_IGNORE`).
    if !config.key_pin {
        return Err(IpcError::KeyRelay);
    }
    let key_agreement = sec1_point(&challenge.key_agreement_x, &challenge.key_agreement_y);
    drop(challenge);

    // Human time: the PIN prompt is not charged to the socket budget.
    let pin = conversation.key_pin().ok_or(IpcError::KeyRelay)?;
    let deadline = ExchangeDeadline::start(config.timeout_ms);

    let mut platform_secret = Zeroizing::new([0u8; 32]);
    let mut iv = Zeroizing::new([0u8; 16]);
    let mut drawn = None;
    // An out-of-range scalar is drawn again (probability about 2^-32), at most 4 times.
    for _ in 0..4 {
        fill_random_nonblocking(&mut *platform_secret)?;
        fill_random_nonblocking(&mut *iv)?;
        if let Ok(done) = soos_ctap_pin::relay_pin_hash(&platform_secret, &iv, &key_agreement, &pin)
        {
            drawn = Some(done);
            break;
        }
    }
    drop(pin);
    drop(platform_secret);
    let (platform, shared, pin_hash_enc) = drawn.ok_or(IpcError::KeyRelay)?;
    let (platform_x, platform_y) = split_sec1_point(&platform).ok_or(IpcError::KeyRelay)?;
    let hash = KeyPinHash {
        version: CURRENT_VERSION,
        request_id: *request_id,
        platform_x,
        platform_y,
        pin_hash_enc,
    };
    send_key_pin_hash(stream, relay_peer_uid(config), &hash, deadline)?;
    drop(hash);

    let frame = read_daemon_frame(stream, deadline)?;
    let token = match relay_reply(&frame)? {
        DaemonReply::KeyPinToken(token) if token.continues(request_id) => token,
        // The daemon refused (wrong PIN, blocked key): the final answer, checked by the caller.
        DaemonReply::Response(_) => return Ok((frame, deadline)),
        _ => return Err(IpcError::KeyRelay),
    };
    let mut token_enc = Zeroizing::new([0u8; soos_ctap_pin::TOKEN_ENC_LEN]);
    for (dst, src) in token_enc
        .iter_mut()
        .zip(token.token_iv.iter().chain(token.token_ciphertext.iter()))
    {
        *dst = *src;
    }
    let param =
        soos_ctap_pin::relay_pin_uv_auth_param(&shared, &token_enc, &token.client_data_hash)
            .map_err(|_| IpcError::KeyRelay)?;
    drop(token);
    drop(shared);
    let message = KeyPinParam {
        version: CURRENT_VERSION,
        request_id: *request_id,
        pin_uv_auth_param: *param,
    };
    drop(param);
    let encoded = Zeroizing::new(message.encode().map_err(IpcError::Codec)?);
    drop(message);
    write_all_before_deadline(stream, &encoded, deadline)?;
    conversation.key_touch();

    let last = read_daemon_frame(stream, deadline)?;
    match relay_reply(&last)? {
        DaemonReply::Response(_) => Ok((last, deadline)),
        _ => Err(IpcError::KeyRelay),
    }
}

/// Transmits a best-effort telemetry event notification to the daemon within 20ms.
pub fn notify_event(config: &PamConfig, uid: u32, event_kind: EventKind) -> Result<(), IpcError> {
    let deadline = ExchangeDeadline::start(EVENT_TIMEOUT_MS);

    let connect_timeout = deadline.remaining()?;
    let mut stream = connect_with_timeout(&config.socket_path, connect_timeout)?;
    // GitHub #731: an event (UID, service, password outcome) goes to the daemon only.
    verify_daemon_peer(&stream, config.daemon_uid)?;

    let event = Event {
        version: CURRENT_VERSION,
        kind: event_kind,
        request_id: None,
        uid: Some(uid),
        service: config.service.clone(),
        timestamp_monotonic_ns: monotonic_nanos(),
    };

    let encoded = Zeroizing::new(encode_event(&event).map_err(IpcError::Codec)?);
    write_all_before_deadline(&mut stream, &encoded, deadline)?;

    // Fire-and-forget: socket closed immediately
    drop(stream);

    Ok(())
}

/// Returns the current `CLOCK_BOOTTIME` timestamp in nanoseconds (it counts suspend time),
/// or 0 when the clock cannot be read (callers fail closed on 0; GitHub #561).
fn boottime_nanos() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` points to a valid stack-allocated timespec struct passed to clock_gettime.
    let ret = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
    if ret != 0 {
        return 0;
    }
    match (u64::try_from(ts.tv_sec), u64::try_from(ts.tv_nsec)) {
        (Ok(sec), Ok(nsec)) => sec.saturating_mul(1_000_000_000).saturating_add(nsec),
        _ => 0,
    }
}

/// Returns the current monotonic clock timestamp in nanoseconds.
fn monotonic_nanos() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` points to a valid stack-allocated timespec struct passed to clock_gettime.
    let ret = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    if ret != 0 {
        return 0;
    }
    // `try_from` instead of `cast_unsigned`: `time_t` and `c_long` are 32-bit on i686 and
    // armv7, where the unsigned cast is a `u32` (GitHub #291).
    match (u64::try_from(ts.tv_sec), u64::try_from(ts.tv_nsec)) {
        (Ok(sec), Ok(nsec)) => sec.saturating_mul(1_000_000_000).saturating_add(nsec),
        _ => 0,
    }
}
